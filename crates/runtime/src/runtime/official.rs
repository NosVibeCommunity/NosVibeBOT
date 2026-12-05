//! Which game clients are the official NosTale, by Gameforge's patchlist: only those are read
//! by NosVibeBOT by itself (see `nosvibebot_clients::official`). The patchlist is kept in the
//! data folder, so that a NosVibeBOT started offline still knows it.

use std::{fs, path::Path, sync::Arc, time::Duration};

use super::Runtime;
use nosvibebot_clients::official::{self, Official};

/// How often the patchlist is asked for again: a patch changes the files.
const REFRESH: Duration = Duration::from_secs(15 * 60);
/// How soon after a failure it is asked for again.
const RETRY: Duration = Duration::from_secs(60);
/// The file in the data folder the patchlist is kept in.
const FILE: &str = "official.json";

/// The official files as last known, from the data folder.
pub(super) fn load(data: &Path) -> Option<Official> {
    fs::read(data.join(FILE)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok())
}

impl Runtime {
    /// Gets the patchlist now and then, for as long as NosVibeBOT runs.
    pub(crate) async fn keep_official(self: Arc<Self>) {
        let mut failing = false;
        loop {
            let wait = match tokio::task::spawn_blocking(official::fetch).await {
                Ok(Ok(fetched)) => {
                    failing = false;
                    let changed = self.official.lock().unwrap().as_ref() != Some(&fetched);
                    if changed {
                        tracing::info!("the official game client is build {}", fetched.build);
                        if let Err(e) = serde_json::to_vec_pretty(&fetched).map(|bytes| fs::write(self.data.join(FILE), bytes)) {
                            tracing::warn!("cannot keep the patchlist: {e}");
                        }
                        *self.official.lock().unwrap() = Some(fetched);
                    }
                    REFRESH
                }
                Ok(Err(e)) => {
                    if !failing {
                        tracing::warn!("{e:#}; clients are checked against the one known before, if any");
                    }
                    failing = true;
                    RETRY
                }
                Err(_) => RETRY,
            };
            tokio::time::sleep(wait).await;
        }
    }
}
