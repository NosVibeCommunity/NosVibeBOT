//! The player's configs and sets. The library ([`Library`]) holds them, here and on disk;
//! whatever plays them follows every change, and the subscriptions are told of it.

use std::sync::Arc;

use anyhow::Result;
use nosvibebot_configs::{
    config::Config,
    library::{ConfigSet, Library},
};

use super::Runtime;
use crate::views::Update;

impl Runtime {
    /// The player's configs and sets, to read.
    pub fn library(&self) -> &Library {
        &self.library
    }

    /// Takes configs as they are now: they were made, or changed. The bots and the macros
    /// that play them follow. Fails if one could not be saved; it is played all the same,
    /// until NosVibeBOT closes. Call it on the tokio runtime: following may start tasks.
    pub fn put_configs(self: &Arc<Self>, configs: &[Config]) -> Result<()> {
        let saved = self.library.put(configs);
        self.macros.update(configs);
        self.follow_configs(self.bots.update(configs));
        self.announce(None, Update::Library);
        saved
    }

    /// Deletes configs: nothing plays them any more. Fails if a file could not be
    /// deleted; then they are back when NosVibeBOT starts again. Call it on the tokio runtime.
    pub fn forget_configs(self: &Arc<Self>, ids: &[String]) -> Result<()> {
        let deleted = self.library.remove(ids);
        self.macros.forget(ids);
        self.follow_configs(self.bots.forget(ids));
        self.announce(None, Update::Library);
        deleted
    }

    /// Keeps a set: a new one, or one that changed.
    pub fn put_set(&self, set: ConfigSet) -> Result<()> {
        let saved = self.library.put_set(set);
        self.announce(None, Update::Library);
        saved
    }

    /// Deletes a set. The characters that were given it keep what it named.
    pub fn remove_set(&self, id: &str) -> Result<()> {
        let removed = self.library.remove_set(id);
        self.announce(None, Update::Library);
        removed
    }

    /// After configs changed: the clients whose bots play them drop the packets those now
    /// say to drop. What the bots themselves do, they follow on their own.
    fn follow_configs(self: &Arc<Self>, users: Vec<String>) {
        for client_id in users {
            let runtime = self.clone();
            self.spawn_for_client(client_id.clone(), move |session| async move { runtime.follow_packets(&client_id, session).await });
        }
    }
}
