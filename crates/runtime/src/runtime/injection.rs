//! Loading the DLL into a game client, and waiting for it to connect back.

use std::time::{Duration, Instant};

use anyhow::{Result, bail, ensure};
use nosvibebot_clients::{GameClient, payload};
use nosvibebot_game::Integrity;
use tokio::time::sleep;

use super::{CONNECT_TIMEOUT, Injection, Runtime, find, missing_layout};

impl Runtime {
    /// Injects the DLL and waits for its session. A failed attempt is recorded on the client
    /// (and so reaches the UI with the client list); `Err` means it never started.
    ///
    /// A client that is not the official game client is injected only `at_own_risk`: the
    /// player said so, knowing a private server may guard against it.
    pub async fn inject(&self, client_id: &str, at_own_risk: bool) -> Result<()> {
        let client = {
            let mut state = self.state.lock().unwrap();
            let client = find(&state, client_id)?;
            if self.sessions.get(client.pid).is_some() {
                bail!("this client is already connected");
            }
            if matches!(state.injections.get(client_id), Some(Injection::Running)) {
                bail!("an injection is already in progress for this client");
            }
            let integrity = state.integrity.get(client_id).copied().unwrap_or_default();
            ensure!(
                integrity == Integrity::Official || at_own_risk,
                "this does not seem to be the official game client: it is connected only at your own risk, when you say so"
            );
            // The DLL can do nothing without the layout of the client's version of the game.
            ensure!(
                state.layouts.get(client_id).is_some_and(|resolved| resolved.layout.is_some()),
                "{}",
                missing_layout(state.layouts.get(client_id))
            );
            state.injections.insert(client_id.to_owned(), Injection::Running);
            self.publish(&mut state);
            client
        };

        let outcome = self.load_dll(client).await;

        let mut state = self.state.lock().unwrap();
        match outcome {
            Ok(()) => state.injections.remove(client_id),
            Err(e) => {
                tracing::warn!("injection into game client {client_id} failed: {e:#}");
                state.injections.insert(client_id.to_owned(), Injection::Failed(format!("{e:#}")))
            }
        };
        self.publish(&mut state);
        Ok(())
    }

    pub(super) async fn load_dll(&self, client: GameClient) -> Result<()> {
        let pid = client.pid;
        tokio::task::spawn_blocking(move || {
            nosvibebot_clients::inject(&client, &payload::extract(&crate::config::data_dir()?.join("runtime"))?)
        })
        .await??;

        let deadline = Instant::now() + CONNECT_TIMEOUT;
        while self.sessions.get(pid).is_none() {
            if Instant::now() >= deadline {
                bail!("the DLL was loaded but did not connect back");
            }
            sleep(Duration::from_millis(50)).await;
        }
        Ok(())
    }

    /// Why the last injection into a client failed, if it did.
    pub fn injection_error(&self, client_id: &str) -> Option<String> {
        match self.state.lock().unwrap().injections.get(client_id) {
            Some(Injection::Failed(error)) => Some(error.clone()),
            _ => None,
        }
    }
}
