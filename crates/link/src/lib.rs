//! The link between NosVibeBOT and the game: live connections to injected DLLs over a named
//! pipe, one independent [`Session`] per game process.
//!
//! * [`SessionHub`] accepts the DLLs that connect and keeps their sessions.
//! * [`api`] is every method of the DLL, typed: what it takes and what it answers.
//! * [`GameLink`] is the one thing the bot and the macros need of a session, so that they
//!   can be run against a game that is not there (the `testkit` feature has one).
//! * [`LayoutSource`] is where a session gets the layout of its version of the game from.

pub mod api;
mod layout;
mod link;
mod listener;
mod session;
#[cfg(feature = "testkit")]
pub mod testkit;
pub mod win32;
mod wire;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use anyhow::Result;
use nosvibebot_game::{Entity, EntityChanges, packets::Packet};
use tokio::sync::{Notify, mpsc::UnboundedSender, watch};

pub use layout::{Layout, LayoutSource};
pub use link::{GameLink, call};
pub use listener::Listener;
pub use session::{CallFailure, Owner, Pong, Session};
pub use wire::{CallError, ErrorCode};

/// Something a session reports on its own, because it was asked to keep an eye on it.
pub enum SessionEvent {
    /// Packets that passed through the game client, as its DLL reported them.
    Packets {
        packets: Vec<Packet>,
        /// Packets before these that were lost because they piled up inside the game.
        dropped: u32,
    },
    /// Everything that stands on the client's map.
    Entities(Vec<Entity>),
    /// What changed on the map since the last `Entities` or `EntityChanges`.
    EntityChanges(EntityChanges),
}

/// Registry of the live sessions, keyed by the pid of the game process.
pub struct SessionHub {
    sessions: Mutex<HashMap<u32, Arc<Session>>>,
    changed: Notify,
    /// Where the events of every session go, each with the pid of its game client.
    events: UnboundedSender<(u32, SessionEvent)>,
    /// What each session hands its DLL first: the layout of its version of the game.
    layouts: Arc<dyn LayoutSource>,
    /// The names the characters are shown under, as every DLL is to have them.
    names: watch::Sender<api::names::ConfigureParams>,
}

impl SessionHub {
    pub fn new(events: UnboundedSender<(u32, SessionEvent)>, layouts: Arc<dyn LayoutSource>) -> Self {
        Self { sessions: Mutex::default(), changed: Notify::new(), events, layouts, names: watch::Sender::default() }
    }

    /// Sets the names of the characters in every game client, those that connect later too.
    pub fn set_names(&self, names: api::names::ConfigureParams) {
        self.names.send_if_modified(|now| {
            let changed = *now != names;
            *now = names;
            changed
        });
    }

    /// Accepts DLL connections forever, running each session on its own task.
    pub async fn serve(self: Arc<Self>, mut listener: Listener) -> Result<()> {
        loop {
            let (pipe, pid) = listener.accept().await?;
            let hub = self.clone();
            tokio::spawn(async move {
                if let Err(e) = session::run(pipe, pid, &hub).await {
                    tracing::warn!("session with game client {pid} failed: {e:#}");
                }
            });
        }
    }

    pub fn get(&self, pid: u32) -> Option<Arc<Session>> {
        self.sessions.lock().unwrap().get(&pid).cloned()
    }

    /// Resolves after a session was added or removed, or the game state of one changed.
    /// Meant for a single waiter.
    pub async fn changed(&self) {
        self.changed.notified().await;
    }

    fn notify_changed(&self) {
        self.changed.notify_one();
    }

    fn report(&self, pid: u32, event: SessionEvent) {
        // The receiver lives as long as the app; a failure only happens during shutdown.
        let _ = self.events.send((pid, event));
    }

    fn insert(&self, session: Arc<Session>) {
        tracing::info!("game client {} connected (dll v{})", session.pid(), session.version());
        // Replaces a stale session of the same process, if its task has not noticed yet.
        self.sessions.lock().unwrap().insert(session.pid(), session);
        self.notify_changed();
    }

    fn remove(&self, session: &Arc<Session>) {
        let mut sessions = self.sessions.lock().unwrap();
        if sessions.get(&session.pid()).is_some_and(|current| Arc::ptr_eq(current, session)) {
            sessions.remove(&session.pid());
            tracing::info!("game client {} disconnected", session.pid());
            self.notify_changed();
        }
    }
}
