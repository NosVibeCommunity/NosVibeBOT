//! The bots of the characters: what they play, and starting and stopping them.

use std::sync::Arc;

use anyhow::{Result, ensure};
use nosvibebot_bot::{Hooks, MacroStarter, PacketBlocker};
use nosvibebot_configs::{bot::BotStatus, config::Loadout};
use nosvibebot_link::{Owner, Session, api};

use super::{LOADOUT, LoadoutRules, Runtime, block_packets, character_of};
use crate::views::{BotView, Update};

/// The bot, as the one that has the client drop packets: what it answers in the game's
/// place (the question of an Amulet of Return). Not shown to the player.
const BOT: Owner = Owner::new("bot");

impl Runtime {
    /// The bot of the character a client is logged in with: the configs it plays and what
    /// it is doing.
    pub fn bot(&self, client_id: &str) -> Result<BotView> {
        let session = self.session(client_id)?;
        let described = self.bots.describe(client_id, character_of(&session)?);
        Ok(BotView { loadout: described.loadout, status: described.status })
    }

    /// Has a client drop the packets the loadout of its character says to drop. The player
    /// looking at a character is when its loadout comes into force.
    pub async fn follow_loadout(&self, client_id: &str) -> Result<()> {
        let session = self.session(client_id)?;
        self.bots.ensure(client_id, character_of(&session)?);
        self.follow_packets(client_id, session).await
    }

    /// Makes sure the bot of a client is about the character that is in the game there
    /// now: what the bot of the one before it did is not what this one does.
    pub(super) fn look_at_bot(&self, client_id: &str) {
        if let Ok(session) = self.session(client_id)
            && let Ok(character) = character_of(&session)
        {
            self.bots.ensure(client_id, character);
        }
    }

    /// Says which configs a character plays, by their ids. It is remembered for that
    /// character, and a running bot follows it from its next step on. Fails if the
    /// character is not the one in the game on that client any more; and if the loadout
    /// could not be kept on disk, though the character plays it all the same.
    pub async fn equip(&self, client_id: &str, character_id: u32, loadout: Loadout) -> Result<BotView> {
        let session = self.session(client_id)?;
        // Whoever asked was looking at this character: its loadout is not for the next one.
        self.expect_character(client_id, character_id)?;
        let (described, kept) = self.bots.equip(client_id, character_id, loadout);
        // The player said what the character plays: that is told, whatever was told before.
        self.packet_sync.lock().await.remove(client_id);
        self.follow_packets(client_id, session).await?;
        kept.map(|()| BotView { loadout: described.loadout, status: described.status })
    }

    /// Fails unless this character is the one in the game on a client: for what was asked
    /// by somebody who was looking at it, and may arrive after it left.
    pub fn expect_character(&self, client_id: &str, character_id: u32) -> Result<()> {
        ensure!(character_of(&*self.session(client_id)?)? == character_id, "another character is in the game on this client now");
        Ok(())
    }

    /// Has a client drop the packets the loadout of its character says to drop, as the
    /// loadout and the library are when the client is told. They are the loadout's own,
    /// next to what a tool and the plugins have dropped: a loadout that says nothing
    /// about packets drops none, and takes nothing from the others.
    ///
    /// The client is told when what the loadout says changed (another character, loadout
    /// or packets config, or a new session), not every time somebody looks: rules a tool
    /// put in their place meanwhile (`Runtime::block_packets`) stay until then.
    ///
    /// Everything that changes what a loadout says about packets ends here, one at a time:
    /// whichever comes last tells the client what is current, so that a change that was
    /// made earlier and told later cannot leave older rules in force.
    pub(super) async fn follow_packets(&self, client_id: &str, session: Arc<Session>) -> Result<()> {
        let mut last_told = self.packet_sync.lock().await;
        // The loadout of the character that is in the game now, not of one that left.
        self.look_at_bot(client_id);
        // The character whose loadout this is: the one in the game, or while nobody is,
        // the one that was last. Its rules are told then too (a config changed while the
        // character was away is in force when it is back), but only if they changed: a
        // tool's rules are not undone by an edit that says nothing new about packets.
        let (character, packets) = self.bots.character_packets(client_id).map_or((None, None), |(id, packets)| (Some(id), packets));
        let rules = packets.map(|packets| packets.blocked).unwrap_or_default();
        // What was told to sessions that are gone is of no use any more.
        last_told.retain(|_, told| told.session.strong_count() > 0);
        let same = last_told.get(client_id).is_some_and(|told| {
            told.session.upgrade().is_some_and(|known| Arc::ptr_eq(&known, &session))
                && told.character_id == character
                && told.rules == rules
        });
        if same {
            return Ok(());
        }
        let told = block_packets(session.clone(), &LOADOUT, rules.clone()).await;
        if told.is_ok() {
            last_told.insert(client_id.to_owned(), LoadoutRules { session: Arc::downgrade(&session), character_id: character, rules });
        }
        // The client list says which packets are dropped.
        self.publish(&mut self.state.lock().unwrap());
        told
    }

    /// Starts the bot of a connected client. It runs until it is stopped, until it gives up
    /// (see `BotStatus::error`) or until the client goes away, with or without a window.
    pub fn start_bot(self: &Arc<Self>, client_id: &str) -> Result<()> {
        let session = self.session(client_id)?;
        let (runtime, id) = (self.clone(), client_id.to_owned());
        let report = move |status: BotStatus| {
            let stopped = !status.running;
            runtime.report_bot(&id, status);
            if stopped {
                // What the bot had the client drop, it no longer answers.
                if let Ok(session) = runtime.session(&id) {
                    tokio::spawn(async move { session.block_packets(&BOT, Vec::new()).await });
                }
                // The client list says whether a bot runs.
                runtime.publish(&mut runtime.state.lock().unwrap());
            }
        };
        // The cell grids of the maps come from the files of the installation the client runs from.
        let files = self.game_dir(client_id).ok().map(|data_dir| self.images.files(data_dir));
        let macros: MacroStarter = {
            let (runtime, id) = (self.clone(), client_id.to_owned());
            Arc::new(move |macro_id: &str| {
                let host = runtime.host();
                runtime.macros.start_by_id(&host, &id, macro_id, "route point").map(|(_, done)| done)
            })
        };
        let blocker: PacketBlocker = {
            let session = session.clone();
            Arc::new(move |rules| {
                let session = session.clone();
                Box::pin(async move { block_packets(session, &BOT, rules).await })
            })
        };
        self.bots.start(client_id, character_of(&session)?, session, files, Hooks { macros, blocker }, report)?;
        self.publish(&mut self.state.lock().unwrap());
        Ok(())
    }

    /// Stops the bot of a client; false if it was not running.
    pub async fn stop_bot(&self, client_id: &str) -> Result<bool> {
        let session = self.session(client_id)?;
        if !self.bots.stop(client_id) {
            return Ok(false);
        }
        self.report_bot(client_id, BotStatus::default());
        self.publish(&mut self.state.lock().unwrap());
        // What it had the client drop must not go on being dropped, nor whatever the bot last
        // ordered be carried out after it: each is undone even if the other cannot be.
        let released = session.block_packets(&BOT, Vec::new()).await;
        session.call::<api::player::Stop>(()).await?;
        released?;
        Ok(true)
    }

    pub fn bot_running(&self, client_id: &str) -> bool {
        self.bots.is_running(client_id)
    }

    /// Tells the tools and the subscriptions what the bot of a client is doing now.
    fn report_bot(&self, client_id: &str, status: BotStatus) {
        self.tools.bot(client_id, &status);
        self.announce(Some(client_id), Update::Bot { status });
    }
}
