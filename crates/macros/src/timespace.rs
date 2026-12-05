//! Starting a time-space whenever it offers to (`timespace.start()`, and `timespace.enter()`
//! with `start`).
//!
//! The server offers it with `dlgi <yes> <no> …`, the yes packet being `#rstart^…`, and
//! not always on entering: in some time-spaces it comes when the character first steps onto
//! the portal out of the first room. So a run that is to start the time-space keeps a
//! starter until then: the DLL drops `dlgi` meanwhile, the offer to start is answered with
//! its yes packet in the game's place (so no box is left on the screen), and any other
//! `dlgi` is handed to the game after all.

use std::sync::{Arc, Mutex};

use nosvibebot_configs::macros::LogLevel;
use nosvibebot_game::packets::{PacketDirection, PacketRule};
use tokio::{
    sync::{broadcast::error::RecvError, watch},
    task::AbortHandle,
};

use super::{ClientShared, PacketListener, hold::PacketHold};
use nosvibebot_link::{GameLink, api, call};

const DLGI: &str = "dlgi";

/// The yes packet of a `dlgi` that offers to start a time-space.
pub fn start_offer(text: &str) -> Option<&str> {
    let mut words = text.split(' ');
    (words.next() == Some(DLGI)).then_some(())?;
    words.next().filter(|yes| yes.starts_with("#rstart"))
}

/// Answers the next offer to start a time-space, for as long as it lives.
pub struct Starter {
    task: AbortHandle,
    started: watch::Receiver<bool>,
}

impl Drop for Starter {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Starter {
    /// Starts watching for the offer among the packets of `client`, writing in `log`, the
    /// log of the run `run_id` (`name`). The offer is dropped before the game sees it from
    /// as soon as the DLL took the rule; until then, an offer the game shows is answered too.
    pub async fn arm(
        client: &Arc<ClientShared>,
        host: Arc<dyn super::Host>,
        link: Arc<dyn GameLink>,
        log: Arc<ClientShared>,
        run_id: String,
        name: String,
    ) -> anyhow::Result<Self> {
        let listener = client.listen(host.clone());
        let hold = client.hold(host, PacketRule { direction: PacketDirection::Received, header: DLGI.into() }).await?;
        let (report, started) = watch::channel(false);
        let task = tokio::spawn(answer(listener, hold, link, log, report, run_id, name));
        Ok(Self { task: task.abort_handle(), started })
    }

    /// Turns true once the time-space was started; waited on without holding the starter.
    pub fn started(&self) -> watch::Receiver<bool> {
        self.started.clone()
    }
}

async fn answer(
    mut listener: PacketListener,
    hold: PacketHold,
    link: Arc<dyn GameLink>,
    log: Arc<ClientShared>,
    report: watch::Sender<bool>,
    run_id: String,
    name: String,
) {
    let inject = |direction, text: String| call::<api::packets::Inject>(&*link, api::packets::InjectParams { direction, text });
    loop {
        let packet = match listener.recv().await {
            Ok(packet) => packet,
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => return,
        };
        if packet.direction != PacketDirection::Received || packet.injected || packet.text.split(' ').next() != Some(DLGI) {
            continue;
        }
        match start_offer(&packet.text) {
            Some(yes) => {
                match inject(PacketDirection::Sent, yes.to_owned()).await {
                    Ok(()) => {
                        log.log(LogLevel::Info, run_id, name, format!("Started the time-space: sent '{yes}'"));
                        report.send_replace(true);
                    }
                    Err(e) => log.log(LogLevel::Warn, run_id, name, format!("Could not start the time-space: {e}")),
                }
                // Other `dlgi`s show as they would have from here on.
                drop(hold);
                return;
            }
            // Dropped by the rule, but not ours to answer: the game shows it after all.
            None if packet.blocked => {
                let _ = inject(PacketDirection::Received, packet.text.clone()).await;
            }
            None => {}
        }
    }
}

/// Keeps a run's [`Starter`] once one was armed; it stays (started) after it answered,
/// until the next time-space is entered.
pub type StarterSlot = Mutex<Option<Starter>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_offer_to_start() {
        assert_eq!(start_offer("dlgi #rstart^1 rstart 92 0 0"), Some("#rstart^1"));
        assert_eq!(start_offer("dlgi #rstart^1^5 rstart 92"), Some("#rstart^1^5"));
        assert_eq!(start_offer("dlgi #guri^4 #guri^5 1"), None);
        assert_eq!(start_offer("dlg #rstart^1 rstart"), None);
    }
}
