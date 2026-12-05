//! The layout of a version of the game: what the DLL needs to know to read it. A session
//! hands its DLL one first, and a new one whenever there is one.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

use serde_json::Value;
use tokio::sync::watch;

/// One layout, as its file has it.
#[derive(Debug)]
pub struct Layout {
    /// The version of the game it was made for: the name of its file.
    pub game_version: String,
    data: Value,
    text: String,
    /// Tells layouts apart cheaply.
    pub(crate) hash: u64,
}

impl Layout {
    pub fn new(game_version: String, mut data: Value) -> Self {
        strip_notes(&mut data);
        let text = data.to_string();
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        Self { game_version, data, text, hash: hasher.finish() }
    }

    /// The layout JSON, as the DLL and the reader take it.
    pub fn data(&self) -> &Value {
        &self.data
    }

    /// The same JSON as text.
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// Takes the notes out of every entry: they say where in the game each value comes from,
/// for whoever edits the file.
fn strip_notes(data: &mut Value) {
    let Some(sections) = data.as_object_mut() else { return };
    sections.remove("note");
    for section in sections.values_mut() {
        for entry in section.as_object_mut().into_iter().flat_map(|entries| entries.values_mut()) {
            if let Some(entry) = entry.as_object_mut() {
                entry.remove("note");
            }
        }
    }
}

/// Where sessions get layouts from: files, as NosVibeBOT keeps them, or anything else.
pub trait LayoutSource: Send + Sync + 'static {
    /// The layout for the game client that runs as the process `pid`; none if there is
    /// none for it. Blocking: it may read files.
    fn for_pid(&self, pid: u32) -> Option<Arc<Layout>>;

    /// Changes whenever the layouts do, so that a session asks again.
    fn changes(&self) -> watch::Receiver<u64>;
}
