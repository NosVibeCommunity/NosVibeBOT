//! The packets the macros of a client have the DLL drop before the game sees them, so that
//! they can answer them in the game's place (see `dialogs.rs`, `timespace.rs`). Several of
//! them may want the same rule; it is dropped while at least one does.

use std::sync::Arc;

use nosvibebot_game::packets::PacketRule;

use super::{ClientShared, host::Host};

/// The rules held on a client, each with how many [`PacketHold`]s want it.
#[derive(Default)]
pub(super) struct Held {
    rules: Vec<(PacketRule, usize)>,
}

impl Held {
    fn rules(&self) -> Vec<PacketRule> {
        self.rules.iter().map(|(rule, _)| rule.clone()).collect()
    }
}

/// Packets of one rule are dropped for as long as one of these lives.
pub struct PacketHold {
    client: Arc<ClientShared>,
    host: Arc<dyn Host>,
    rule: PacketRule,
}

impl ClientShared {
    /// Has the DLL drop the packets of `rule` until the answer is dropped (and every other
    /// hold of the same rule). Fails if the DLL does not take the rule.
    pub async fn hold(self: &Arc<Self>, host: Arc<dyn Host>, rule: PacketRule) -> anyhow::Result<PacketHold> {
        let added = {
            let mut held = self.held.lock().unwrap();
            match held.rules.iter_mut().find(|(held, _)| *held == rule) {
                Some((_, count)) => {
                    *count += 1;
                    false
                }
                None => {
                    held.rules.push((rule.clone(), 1));
                    true
                }
            }
        };
        // Made before anything can fail, so that a failure gives its place back.
        let hold = PacketHold { client: self.clone(), host: host.clone(), rule };
        if added {
            self.publish_holds(&*host).await?;
        }
        Ok(hold)
    }

    /// Tells the DLL the rules held now. One at a time, so that the last word is the latest.
    async fn publish_holds(&self, host: &dyn Host) -> anyhow::Result<()> {
        let _turn = self.holds_sync.lock().await;
        let rules = self.held.lock().unwrap().rules();
        host.block_packets(&self.client_id, rules).await
    }
}

impl Drop for PacketHold {
    fn drop(&mut self) {
        let removed = {
            let mut held = self.client.held.lock().unwrap();
            let Some(at) = held.rules.iter().position(|(held, _)| *held == self.rule) else { return };
            held.rules[at].1 -= 1;
            let removed = held.rules[at].1 == 0;
            if removed {
                held.rules.remove(at);
            }
            removed
        };
        // Dropped on a task of the runtime (where runs end), or not at all.
        if removed && let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let (client, host, header) = (self.client.clone(), self.host.clone(), self.rule.header.clone());
            runtime.spawn(async move {
                if let Err(e) = client.publish_holds(&*host).await {
                    tracing::warn!("game client {}: cannot stop dropping '{header}' packets: {e:#}", client.client_id);
                }
            });
        }
    }
}
