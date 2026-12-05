//! Subscriptions: whoever wants to hear what changes says about what, and is told until it
//! lets go. Capturing a client's packets and watching its map cost the game something, so
//! they are done exactly while somebody is interested.

use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

use nosvibebot_link::Owner;
use tokio::{sync::broadcast::error::RecvError, task::AbortHandle};

use super::{Event, Runtime};
use crate::views::{Topic, Update};

/// The subscriptions and the tools together, as the sessions know them.
const SUBSCRIBERS: Owner = Owner::new("subscribers");

/// What of a client costs something to follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    Packets,
    Entities,
}

/// Who is interested in what, of which client (of every client, without one).
#[derive(Default)]
pub(super) struct Interests {
    last_id: u64,
    wanted: HashMap<u64, (Wanted, Option<String>)>,
}

impl Interests {
    fn wants(&self, what: Wanted, client_id: &str) -> bool {
        self.wanted.values().any(|(wanted, client)| *wanted == what && client.as_deref().is_none_or(|client| client == client_id))
    }
}

/// An interest in the packets or the map of a client, for as long as it is held.
pub struct Interest {
    runtime: Weak<Runtime>,
    id: u64,
}

impl Drop for Interest {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.interests.lock().unwrap().wanted.remove(&self.id);
            runtime.sync_interest();
        }
    }
}

/// A subscription, for as long as it is held: dropping it ends it.
pub struct Subscription(AbortHandle);

impl Drop for Subscription {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Runtime {
    /// Has the packets of a client captured, or its map watched, until the interest is
    /// dropped. Without a client: of every client, those that come later included.
    pub fn interest(self: &Arc<Self>, what: Wanted, client_id: Option<String>) -> Interest {
        let id = {
            let mut interests = self.interests.lock().unwrap();
            interests.last_id += 1;
            let id = interests.last_id;
            interests.wanted.insert(id, (what, client_id));
            id
        };
        self.sync_interest();
        Interest { runtime: Arc::downgrade(self), id }
    }

    /// Has every connected client capture its packets and watch its map exactly while
    /// somebody is interested in them.
    pub(super) fn sync_interest(self: &Arc<Self>) {
        // An interest can be dropped where there is no runtime to work on any more: as the app closes.
        let Ok(tasks) = tokio::runtime::Handle::try_current() else { return };
        let runtime = self.clone();
        tasks.spawn(async move {
            let _one_at_a_time = runtime.interest_sync.lock().await;
            let clients: Vec<(String, u32)> =
                runtime.state.lock().unwrap().clients.iter().map(|client| (client.id(), client.pid)).collect();
            for (id, pid) in clients {
                let Some(session) = runtime.sessions.get(pid) else { continue };
                let (packets, entities) = {
                    let interests = runtime.interests.lock().unwrap();
                    (interests.wants(Wanted::Packets, &id), interests.wants(Wanted::Entities, &id))
                };
                session.watch_entities(&SUBSCRIBERS, entities);
                if let Err(e) = session.capture_packets(&SUBSCRIBERS, packets).await {
                    tracing::warn!("game client {pid}: cannot change the packet capture: {e}");
                }
            }
        });
    }

    /// Has the next report of a watched map be a whole one: of one client's, or of all.
    pub(crate) fn report_all_entities(&self, client_id: Option<&str>) {
        let clients: Vec<(String, u32)> = self.state.lock().unwrap().clients.iter().map(|client| (client.id(), client.pid)).collect();
        for (id, pid) in clients {
            if client_id.is_none_or(|wanted| wanted == id)
                && let Some(session) = self.sessions.get(pid)
            {
                session.report_all_entities();
            }
        }
    }

    /// Subscribes to a topic: `sink` is given how things are now, then every change, until
    /// the subscription is dropped or `sink` says (with `false`) that nobody takes them any
    /// more. Call it on the tokio runtime.
    pub fn subscribe(self: &Arc<Self>, topic: Topic, mut sink: impl FnMut(Update) -> bool + Send + 'static) -> Subscription {
        // Listening starts before anything is read, so that nothing in between is missed.
        let mut events = self.events.subscribe();
        let runtime = self.clone();
        let task = tokio::spawn(async move {
            let _interest = match &topic {
                Topic::Packets { client_id } => Some(runtime.interest(Wanted::Packets, Some(client_id.clone()))),
                Topic::Entities { client_id } => Some(runtime.interest(Wanted::Entities, Some(client_id.clone()))),
                _ => None,
            };
            // Events up to this one are older than how things were when they were last
            // read as a whole: telling them after it would put the old state back. What
            // is announced between this and the reading is told again after it; it ends
            // with how things are, so nothing stays wrong.
            let mut read_after = runtime.last_announced();
            // The number of the last thing a plugin told that this subscription knows of:
            // to begin with, what it had told before anybody here listened.
            let mut told = match &topic {
                Topic::Plugin { id, client_id } => runtime.told_by_plugin(id, client_id.as_deref()),
                _ => 0,
            };
            // A plugin does for its UI what is only worth doing while it listens. Counted
            // only now: what the plugin tells because somebody listens is told to them.
            let _listener = match &topic {
                Topic::Plugin { id, client_id } => Some(runtime.listen_to_plugin(id, client_id.as_deref())),
                _ => None,
            };
            // A tool can ask the player to be allowed while somebody is there to be asked.
            let _answers = matches!(topic, Topic::Tools).then(|| runtime.answer_tools());
            if let Some(now) = runtime.snapshot(&topic)
                && !sink(now)
            {
                return;
            }
            loop {
                let update = match events.recv().await {
                    Ok(event) if fits(&topic, &event) && event.number > read_after => {
                        // What a plugin said cannot be read again: its UI is told how much
                        // did not reach it. Counted by what the plugin told, not by what
                        // this subscription fell behind, which is mostly about others.
                        if let Update::Plugin { seq, .. } = &event.update {
                            let missed = seq.saturating_sub(told + 1);
                            told = told.max(*seq);
                            if missed > 0 && !sink(Update::Missed { count: missed.min(u64::from(u32::MAX)) as u32 }) {
                                return;
                            }
                        }
                        event.update.clone()
                    }
                    Ok(_) => continue,
                    // More happened than this subscription took: it is told where things stand.
                    Err(RecvError::Lagged(missed)) => match &topic {
                        Topic::Packets { .. } => Update::Packets { packets: Vec::new(), dropped: missed.min(u64::from(u32::MAX)) as u32 },
                        // How much of it was the plugin's is seen by the number of the
                        // next thing it tells. There may be no next thing, so its UI is
                        // told now that something may be missing.
                        Topic::Plugin { .. } => Update::Missed { count: 0 },
                        _ => {
                            let before = runtime.last_announced();
                            match runtime.snapshot(&topic) {
                                Some(now) => {
                                    read_after = before;
                                    now
                                }
                                None => continue,
                            }
                        }
                    },
                    Err(RecvError::Closed) => return,
                };
                if !sink(update) {
                    return;
                }
            }
        });
        Subscription(task.abort_handle())
    }

    /// How things stand, for a subscription that starts or fell behind. What stands on a
    /// map comes with the next look at it instead; packets are only told as they pass; and
    /// the library is read by whoever is told that it is time to.
    fn snapshot(&self, topic: &Topic) -> Option<Update> {
        match topic {
            Topic::Clients => Some(Update::Clients { clients: self.clients() }),
            Topic::Entities { client_id } => {
                self.report_all_entities(Some(client_id));
                None
            }
            Topic::Bot { client_id } => {
                self.look_at_bot(client_id);
                Some(Update::Bot { status: self.bots.status(client_id) })
            }
            Topic::Macros { client_id } => {
                let view = self.macros.describe(client_id);
                Some(Update::Macros { armed: view.armed, runs: view.runs, logs: view.logs })
            }
            Topic::Library => Some(Update::Library),
            Topic::Plugins => Some(Update::Plugins { plugins: self.plugins() }),
            Topic::Tools => Some(self.tools_update()),
            Topic::Updates => Some(Update::Updates { updates: self.updates() }),
            Topic::Packets { .. } | Topic::Plugin { .. } => None,
        }
    }
}

/// Whether an event is what a topic is about.
fn fits(topic: &Topic, event: &Event) -> bool {
    let kind = match (topic, &event.update) {
        (Topic::Clients, Update::Clients { .. })
        | (Topic::Library, Update::Library)
        | (Topic::Plugins, Update::Plugins { .. })
        | (Topic::Tools, Update::Tools { .. })
        | (Topic::Updates, Update::Updates { .. }) => {
            return true;
        }
        (Topic::Plugin { id, .. }, Update::Plugin { plugin, .. }) => id == plugin,
        (Topic::Entities { .. }, Update::Entities { .. } | Update::EntityChanges { .. })
        | (Topic::Packets { .. }, Update::Packets { .. })
        | (Topic::Bot { .. }, Update::Bot { .. })
        | (Topic::Macros { .. }, Update::Macros { .. } | Update::MacroLog { .. }) => true,
        _ => false,
    };
    kind && topic.client() == event.client_id.as_deref()
}

#[cfg(test)]
mod tests {
    use std::{
        sync::atomic::{AtomicU32, Ordering},
        time::Duration,
    };

    use nosvibebot_configs::{
        bot::BotStatus,
        config::{Config, Loadout},
        library::ConfigSet,
    };
    use serde_json::json;
    use tokio::sync::mpsc;

    use super::*;
    use crate::testing::{Folder, runtime};

    /// A subscription whose updates can be waited for.
    fn subscribed(runtime: &Arc<Runtime>, topic: Topic) -> (Subscription, mpsc::UnboundedReceiver<Update>) {
        let (updates, taken) = mpsc::unbounded_channel();
        (runtime.subscribe(topic, move |update| updates.send(update).is_ok()), taken)
    }

    async fn next(updates: &mut mpsc::UnboundedReceiver<Update>) -> Update {
        tokio::time::timeout(Duration::from_secs(5), updates.recv()).await.expect("nothing was told").expect("the subscription ended")
    }

    /// Lets the tasks that were started get as far as they can.
    async fn settle() {
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
    }

    fn interests(runtime: &Runtime) -> usize {
        runtime.interests.lock().unwrap().wanted.len()
    }

    fn skills(id: &str) -> Config {
        serde_json::from_value(json!({ "id": id, "name": "Skills", "kind": "skills", "config": { "rules": [] } })).unwrap()
    }

    #[tokio::test]
    async fn a_subscription_is_told_how_things_are_and_then_what_changes() {
        let folder = Folder::new();
        let runtime = runtime(&folder);
        let (_clients, mut clients) = subscribed(&runtime, Topic::Clients);
        assert!(matches!(next(&mut clients).await, Update::Clients { clients } if clients.is_empty()));

        let (_bot, mut bot) = subscribed(&runtime, Topic::Bot { client_id: "mine".into() });
        assert!(matches!(next(&mut bot).await, Update::Bot { status } if !status.running));
        // What is about another client, or about something else, is not for it.
        let running = BotStatus { running: true, activity: "Walking".into(), error: None };
        runtime.announce(Some("another"), Update::Bot { status: running.clone() });
        runtime.announce(Some("mine"), Update::MacroLog { lines: Vec::new() });
        runtime.announce(Some("mine"), Update::Bot { status: running });
        assert!(matches!(next(&mut bot).await, Update::Bot { status } if status.activity == "Walking"));
        settle().await;
        assert!(bot.try_recv().is_err() && clients.try_recv().is_err());
    }

    #[tokio::test]
    async fn whoever_changes_the_library_every_subscription_hears_of_it() {
        let folder = Folder::new();
        let runtime = runtime(&folder);
        let (_first, mut first) = subscribed(&runtime, Topic::Library);
        let (_second, mut second) = subscribed(&runtime, Topic::Library);
        // First of all each is told to read it.
        assert!(matches!(next(&mut first).await, Update::Library) && matches!(next(&mut second).await, Update::Library));

        let id = "6f1c0c1e-0000-4000-8000-00000000000a";
        runtime.put_configs(&[skills(id)]).unwrap();
        runtime.put_set(ConfigSet { id: id.into(), name: "Farm".into(), loadout: Loadout::default() }).unwrap();
        runtime.remove_set(id).unwrap();
        runtime.forget_configs(&[id.to_owned()]).unwrap();
        for updates in [&mut first, &mut second] {
            for _ in 0..4 {
                assert!(matches!(next(updates).await, Update::Library));
            }
        }
        assert!(runtime.library().configs().is_empty() && runtime.library().sets().is_empty());
    }

    #[tokio::test]
    async fn what_was_announced_before_things_were_read_is_not_told_after_them() {
        let folder = Folder::new();
        let runtime = runtime(&folder);
        // The subscription listens from here on, and reads how things are a moment later.
        let (_bot, mut bot) = subscribed(&runtime, Topic::Bot { client_id: "c".into() });
        // In between, a bot starts and stops: by the time things are read, it has stopped.
        let walking = BotStatus { running: true, activity: "Walking".into(), error: None };
        runtime.announce(Some("c"), Update::Bot { status: walking });
        runtime.announce(Some("c"), Update::Bot { status: BotStatus::default() });

        assert!(matches!(next(&mut bot).await, Update::Bot { status } if !status.running));
        settle().await;
        assert!(bot.try_recv().is_err(), "the bot is not said to walk after it was read as stopped");

        let fighting = BotStatus { running: true, activity: "Fighting".into(), error: None };
        runtime.announce(Some("c"), Update::Bot { status: fighting });
        assert!(matches!(next(&mut bot).await, Update::Bot { status } if status.activity == "Fighting"));
    }

    #[tokio::test]
    async fn packets_are_wanted_exactly_while_a_subscription_takes_them() {
        let folder = Folder::new();
        let runtime = runtime(&folder);
        let (kept, mut packets) = subscribed(&runtime, Topic::Packets { client_id: "c".into() });
        let (other, _entities) = subscribed(&runtime, Topic::Entities { client_id: "c".into() });
        settle().await;
        assert_eq!(interests(&runtime), 2);
        {
            let wanted = runtime.interests.lock().unwrap();
            assert!(wanted.wants(Wanted::Packets, "c") && wanted.wants(Wanted::Entities, "c"));
            assert!(!wanted.wants(Wanted::Packets, "another"));
        }
        runtime.announce(Some("c"), Update::Packets { packets: Vec::new(), dropped: 3 });
        assert!(matches!(next(&mut packets).await, Update::Packets { dropped: 3, .. }));

        // Ended by whoever holds it: the page unsubscribed, reloaded or is gone.
        drop(kept);
        settle().await;
        assert_eq!(interests(&runtime), 1);
        assert!(!runtime.interests.lock().unwrap().wants(Wanted::Packets, "c"));
        drop(other);
        settle().await;
        assert_eq!(interests(&runtime), 0);
    }

    #[tokio::test]
    async fn a_subscription_nobody_takes_from_ends_by_itself() {
        let folder = Folder::new();
        let runtime = runtime(&folder);
        // The page went away without saying so: what it is sent goes nowhere.
        let told = Arc::new(AtomicU32::new(0));
        let count = told.clone();
        let _held = runtime.subscribe(Topic::Packets { client_id: "c".into() }, move |_| {
            count.fetch_add(1, Ordering::Relaxed);
            false
        });
        settle().await;
        assert_eq!(interests(&runtime), 1);

        runtime.announce(Some("c"), Update::Packets { packets: Vec::new(), dropped: 0 });
        settle().await;
        runtime.announce(Some("c"), Update::Packets { packets: Vec::new(), dropped: 0 });
        settle().await;
        assert_eq!(told.load(Ordering::Relaxed), 1, "it is not sent anything after the first that went nowhere");
        assert_eq!(interests(&runtime), 0, "and the packets are no longer captured for it");
    }

    #[tokio::test]
    async fn an_interest_of_every_client_covers_those_that_come_later() {
        let folder = Folder::new();
        let runtime = runtime(&folder);
        let all = runtime.interest(Wanted::Entities, None);
        assert!(runtime.interests.lock().unwrap().wants(Wanted::Entities, "whoever comes"));
        assert!(!runtime.interests.lock().unwrap().wants(Wanted::Packets, "whoever comes"));
        drop(all);
        assert_eq!(interests(&runtime), 0);
    }
}
