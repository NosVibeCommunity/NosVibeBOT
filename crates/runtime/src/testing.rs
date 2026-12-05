//! A runtime to test against: one with a data folder of its own and no game client around.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use nosvibebot_clients::layouts::Layouts;
use nosvibebot_configs::library::Library;
use nosvibebot_link::SessionHub;
use nosvibebot_plugin_api::Registered;
use tokio::sync::mpsc;

use crate::runtime::Runtime;

/// A folder of its own for a test, removed when the test ends.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("nosvibebot-runtime-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A runtime that keeps what it knows in `folder`, without plugins.
pub fn runtime(folder: &Folder) -> Arc<Runtime> {
    runtime_with(folder, Vec::new())
}

/// A runtime that keeps what it knows in `folder`, with these plugins compiled in.
pub fn runtime_with(folder: &Folder, plugins: Vec<Registered>) -> Arc<Runtime> {
    let layouts = Arc::new(Layouts::open(folder.0.join("layouts")));
    let library = Arc::new(Library::open(folder.0.clone()));
    let (events, _) = mpsc::unbounded_channel();
    let sessions = Arc::new(SessionHub::new(events, layouts.clone()));
    Arc::new(Runtime::new(sessions, layouts, library, folder.0.clone(), Arc::default(), plugins))
}
