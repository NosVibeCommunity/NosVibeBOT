//! What the UI hears without asking each time: it subscribes to a topic with a channel of
//! its own, and is sent how things are and then every change, until it unsubscribes. A
//! view subscribes while it is shown; what nobody shows costs the game nothing.
//!
//! A subscription also ends when the page that made it is gone: reloaded, or its window
//! destroyed (main.rs). Should a channel stop taking what it is sent, its subscription
//! ends there. And while the window is closed to the notification area its subscriptions
//! rest: packets are never captured, nor a map watched, for nobody.
//!
//! An update goes over its channel in pieces, each small enough that Tauri hands it to
//! the page itself. A larger message Tauri keeps for the page to fetch, by a number that
//! counts up, through a command its ACL does not check and that any frame of the window
//! may call with the key Tauri gives every frame on Windows: the page of a tool could
//! take the window's updates (docs/EMBEDDING.md).

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard},
};

use nosvibebot_runtime::{
    Runtime, Subscription,
    views::{Topic, Update},
};
use tauri::{State, Webview, ipc::Channel};

use super::{Answer, Shared, on_tokio, plugins::is_mobbing_window};

/// The subscriptions of the UI.
#[derive(Default)]
pub struct Subscriptions(Mutex<Held>);

#[derive(Default)]
struct Held {
    last_id: u32,
    subscriptions: HashMap<u32, Asked>,
    /// The webviews nobody sees: their subscriptions rest.
    resting: HashSet<String>,
}

/// A subscription as the UI asked for it.
struct Asked {
    /// The webview it belongs to, by its label.
    webview: String,
    topic: Topic,
    updates: Channel<Piece>,
    /// Which telling may send: held while an update goes out piece by piece, so that the
    /// pieces of two updates never mix, and moved on when a telling ends, so that one that
    /// was still under way sends nothing after the next began.
    turn: Arc<Mutex<u64>>,
    /// The subscription itself; none while it rests.
    told: Option<Subscription>,
}

impl Asked {
    /// Starts telling the channel: how things are now, then what changes.
    fn tell(&mut self, runtime: &Arc<Runtime>) {
        let updates = self.updates.clone();
        let turn = self.turn.clone();
        let mine = self.next_turn();
        self.told = Some(runtime.subscribe(self.topic.clone(), move |update| {
            let now = turn.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            *now == mine && send(&updates, &update)
        }));
    }

    /// Stops telling the channel: what the telling sends from now on goes nowhere.
    fn stop(&mut self) {
        self.told = None;
        self.next_turn();
    }

    fn next_turn(&self) -> u64 {
        let mut turn = self.turn.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        *turn += 1;
        *turn
    }
}

/// A piece of an update's JSON: `(true, …)` has more after it, `(false, …)` is the last.
type Piece = (bool, String);

/// The most of an update's JSON a piece holds, in bytes. Written out, a piece is at most
/// twice that (each `"` and `\` escaped) and a few bytes more: below the 8192 bytes from
/// which Tauri 2 keeps a message to be fetched (`MAX_JSON_DIRECT_EXECUTE_THRESHOLD`,
/// tauri/src/ipc/channel.rs).
const PIECE: usize = 3000;

/// Sends an update in pieces; false once the channel takes no more.
fn send(updates: &Channel<Piece>, update: &Update) -> bool {
    match serde_json::to_string(update) {
        Ok(json) => pieces(&json).all(|piece| updates.send(piece).is_ok()),
        Err(e) => {
            tracing::error!("cannot write an update for the window: {e}");
            true
        }
    }
}

/// The pieces of a JSON text, cut between characters.
fn pieces(json: &str) -> impl Iterator<Item = Piece> + '_ {
    let mut rest = Some(json);
    std::iter::from_fn(move || {
        let text = rest?;
        let mut cut = text.len().min(PIECE);
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        let (piece, more) = text.split_at(cut);
        rest = (!more.is_empty()).then_some(more);
        Some((rest.is_some(), piece.to_owned()))
    })
}

impl Subscriptions {
    fn held(&self) -> MutexGuard<'_, Held> {
        // Nothing done under this lock can leave what it guards half changed.
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Ends every subscription of a webview: its page is gone.
    pub fn end_all_of(&self, webview: &str) {
        self.held().subscriptions.retain(|_, asked| asked.webview != webview);
    }

    /// Nobody sees a webview any more: its subscriptions are told nothing until [`Self::wake`].
    pub fn rest(&self, webview: &str) {
        let mut held = self.held();
        held.resting.insert(webview.to_owned());
        for asked in held.subscriptions.values_mut().filter(|asked| asked.webview == webview) {
            asked.stop();
        }
    }

    /// A webview is seen again: its subscriptions are told how things are now, and what
    /// changes from then on. Call it on the tokio runtime.
    pub fn wake(&self, runtime: &Arc<Runtime>, webview: &str) {
        let mut held = self.held();
        if held.resting.remove(webview) {
            for asked in held.subscriptions.values_mut().filter(|asked| asked.webview == webview) {
                asked.tell(runtime);
            }
        }
    }
}

/// Subscribes to a topic; `updates` is sent everything about it. Answers with the id to
/// unsubscribe with.
#[tauri::command]
pub fn subscribe(
    runtime: Shared<'_>,
    subscriptions: State<'_, Subscriptions>,
    webview: Webview,
    topic: Topic,
    updates: Channel<Piece>,
) -> Answer<u32> {
    if is_mobbing_window(webview.label())
        && !matches!(&topic, Topic::Plugins)
        && !matches!(&topic, Topic::Plugin { id, .. } if id == "mobbing")
    {
        return Err("This window can only subscribe to Mobbing.".into());
    }
    Ok(on_tokio(|| {
        let mut held = subscriptions.held();
        let mut asked = Asked { webview: webview.label().to_owned(), topic, updates, turn: Arc::default(), told: None };
        if !held.resting.contains(&asked.webview) {
            asked.tell(&runtime);
        }
        held.last_id += 1;
        let id = held.last_id;
        held.subscriptions.insert(id, asked);
        id
    }))
}

#[tauri::command]
pub fn unsubscribe(subscriptions: State<'_, Subscriptions>, webview: Webview, id: u32) {
    on_tokio(|| {
        let mut held = subscriptions.held();
        if held.subscriptions.get(&id).is_some_and(|asked| asked.webview == webview.label()) {
            held.subscriptions.remove(&id);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_goes_in_pieces_tauri_hands_to_the_page_itself() {
        for json in
            [String::from("{}"), r#""\"#.repeat(10_000), "ż🦀a".repeat(5_000), serde_json::to_string(&"\u{1}\n\"".repeat(4_000)).unwrap()]
        {
            let pieces: Vec<Piece> = pieces(&json).collect();
            assert_eq!(pieces.iter().map(|(_, piece)| piece.as_str()).collect::<String>(), json);
            let (last, before) = pieces.split_last().unwrap();
            assert!(!last.0 && before.iter().all(|(more, _)| *more));
            for piece in &pieces {
                assert!(serde_json::to_string(piece).unwrap().len() < 8192);
            }
        }
    }
}
