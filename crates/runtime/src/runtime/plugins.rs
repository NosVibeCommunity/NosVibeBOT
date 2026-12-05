//! The plugins: turning them on and off, running them, and what they ask of NosVibeBOT.
//!
//! Plugin code runs in tasks of its own that are watched here. One that panics marks its
//! plugin as failed, ends the plugin's other tasks and takes back what it held; the rest
//! of NosVibeBOT, the bots and the other plugins go on.
//!
//! Each time a plugin is turned on is an [`Instance`] of its own. Whatever the plugin is
//! handed knows which instance it is of, and is refused once that one ended: a task the
//! plugin started by itself, or a call that was under way, cannot do for a plugin that is
//! off what it could do while it was on.
//!
//! Locks: `Plugins::live` may be held while the runtime's state is read, never the other
//! way around, and no lock of the runtime is held while a plugin's `run`, `attach` or
//! `call` runs. (A plugin is made under `switching`: it is handed nothing by then.)

use std::{
    any::Any,
    collections::{HashMap, HashSet},
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use futures_util::FutureExt;
use nosvibebot_game::{
    Bag, ClientInfo, ClientStatus, Entity, Skill,
    packets::{PacketDirection, PacketRule},
};
use nosvibebot_gamefiles::{CatalogEntry, CatalogKind, ImageRef};
use nosvibebot_link::{Owner, Session};
use nosvibebot_plugin_api::{Call, Host, HostApi, LogLevel, LogLine, Manifest, PacketBatch, Plugin, Registered, Stream, async_trait};
use serde_json::Value;
use tokio::{
    sync::{RwLock, RwLockReadGuard, mpsc, watch},
    task::AbortHandle,
};

use super::{Runtime, block_packets};
use crate::{
    log::{self, Log},
    views::{PluginView, Topic, Update},
};

/// How long a plugin has to answer its UI.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);
/// How many batches of packets, or lines of the log, wait for a plugin that is busy
/// before the oldest are counted as lost.
const WAITING: usize = 256;

/// What a plugin's UI listens to: the plugin, and the client it is about, if one.
type About = (String, Option<String>);

/// The plugins compiled into NosVibeBOT, and what each is doing.
pub(super) struct Plugins {
    registered: Vec<Registered>,
    log: Arc<Log>,
    live: Mutex<HashMap<String, Live>>,
    /// Counts the times a plugin was turned on.
    instances: AtomicU64,
    /// Held while a plugin is turned on or off: one switch at a time.
    switching: Mutex<()>,
    /// Held while the plugins are announced, so that what is told last is how things are.
    announcing: Mutex<()>,
    /// How many subscriptions listen to the events of each plugin, about each client.
    listeners: watch::Sender<HashMap<About, usize>>,
    /// How many events each plugin told its UI, about each client: an event says which
    /// one it is, so that a subscription sees when one did not reach it.
    emitted: Mutex<HashMap<About, u64>>,
}

/// A plugin that is on, or that failed.
#[derive(Default)]
struct Live {
    /// Why it stopped by itself, until it is turned on again.
    error: Option<String>,
    /// What it is doing, while it runs.
    running: Option<Running>,
}

struct Running {
    instance: Arc<Instance>,
    plugin: Arc<dyn Plugin>,
    /// Its `run`.
    global: AbortHandle,
    /// Its `attach` of each character in the game, by client id.
    attached: HashMap<String, Attached>,
    /// What its UI asked and was not answered yet.
    calls: HashMap<u64, AbortHandle>,
    next_call: u64,
}

struct Attached {
    character_id: u32,
    task: AbortHandle,
}

/// One time a plugin was turned on, until it is turned off or fails.
struct Instance {
    plugin: String,
    /// Which time it is, counted over all plugins.
    number: u64,
    /// Set the moment it ends: nothing is begun for it after.
    ended: AtomicBool,
    /// Held (shared) while something it asked of a game client is under way, and (alone)
    /// by what takes back what it holds, which so comes after all that was under way.
    gate: RwLock<()>,
    /// What it has of NosVibeBOT for as long as it keeps a stream: dropped when it ends,
    /// and none is given after.
    held: Mutex<Option<HashMap<u64, Held>>>,
    next_held: AtomicU64,
    /// The characters it has packets dropped for, by client.
    layers: Mutex<HashSet<(String, u32)>>,
}

/// Something an instance holds for a stream, and the character it is about, if one.
struct Held {
    character: Option<(String, u32)>,
    _kept: Box<dyn Any + Send + Sync>,
}

/// Gives back what an instance holds for a stream when the stream is dropped.
struct Keeping {
    instance: Arc<Instance>,
    key: u64,
}

impl Drop for Keeping {
    fn drop(&mut self) {
        let held = self.instance.held.lock().unwrap().as_mut().and_then(|held| held.remove(&self.key));
        // Dropped out of the lock: ending a subscription is not this lock's business.
        drop(held);
    }
}

impl Instance {
    fn new(plugin: &str, number: u64) -> Arc<Self> {
        Arc::new(Self {
            plugin: plugin.to_owned(),
            number,
            ended: AtomicBool::new(false),
            gate: RwLock::default(),
            held: Mutex::new(Some(HashMap::new())),
            next_held: AtomicU64::new(0),
            layers: Mutex::default(),
        })
    }

    fn running(&self) -> Result<()> {
        ensure!(!self.ended.load(Ordering::SeqCst), "the plugin `{}` was stopped", self.plugin);
        Ok(())
    }

    /// Waits for its turn to ask something of a game client; fails once the instance ended.
    async fn asking(&self) -> Result<RwLockReadGuard<'_, ()>> {
        let turn = self.gate.read().await;
        self.running()?;
        Ok(turn)
    }

    /// Keeps something for a stream; fails once the instance ended.
    fn keep(self: &Arc<Self>, character: Option<(String, u32)>, kept: impl Any + Send + Sync) -> Result<Keeping> {
        self.running()?;
        let key = self.next_held.fetch_add(1, Ordering::Relaxed);
        let mut held = self.held.lock().unwrap();
        let held = held.as_mut().with_context(|| format!("the plugin `{}` was stopped", self.plugin))?;
        held.insert(key, Held { character, _kept: Box::new(kept) });
        Ok(Keeping { instance: self.clone(), key })
    }

    /// The owner of the packets it has dropped for a character. Its own for each instance
    /// and character, so that taking back what one had dropped never takes what the next has.
    fn owner(&self, character_id: u32) -> Owner {
        Owner::named(format!("plugin:{}:{}:{character_id}", self.plugin, self.number))
    }
}

/// Which task of a plugin something is.
enum Task {
    Run,
    Attach(String),
}

impl Plugins {
    pub(super) fn new(registered: Vec<Registered>, log: Arc<Log>) -> Self {
        Self {
            registered,
            log,
            live: Mutex::default(),
            instances: AtomicU64::new(0),
            switching: Mutex::default(),
            announcing: Mutex::default(),
            listeners: watch::Sender::default(),
            emitted: Mutex::default(),
        }
    }

    fn registered(&self, id: &str) -> Result<&Registered> {
        self.registered.iter().find(|plugin| plugin.manifest.id == id).with_context(|| format!("there is no plugin `{id}`"))
    }
}

/// A subscription that listens to the events of a plugin, for as long as it is kept.
pub(super) struct Listener {
    runtime: Arc<Runtime>,
    key: About,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.runtime.plugins.listeners.send_modify(|listeners| {
            if let Some(count) = listeners.get_mut(&self.key) {
                *count -= 1;
                if *count == 0 {
                    listeners.remove(&self.key);
                }
            }
        });
    }
}

/// A call of a plugin's UI, until it is answered or no longer waited for.
struct Asked<'a> {
    runtime: &'a Runtime,
    instance: Arc<Instance>,
    call: u64,
    task: AbortHandle,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        // Nobody waits for the answer any more.
        self.task.abort();
        let mut live = self.runtime.plugins.live.lock().unwrap();
        if let Some(running) = live.get_mut(&self.instance.plugin).and_then(|state| state.running.as_mut())
            && running.instance.number == self.instance.number
        {
            running.calls.remove(&self.call);
        }
    }
}

impl Runtime {
    /// The plugins compiled into NosVibeBOT, with whether each is on.
    pub fn plugins(&self) -> Vec<PluginView> {
        let live = self.plugins.live.lock().unwrap();
        let plugins = self.plugins.registered.iter().map(|plugin| {
            let state = live.get(&plugin.manifest.id);
            PluginView {
                manifest: plugin.manifest.clone(),
                enabled: self.plugin_enabled(&plugin.manifest),
                running: state.is_some_and(|state| state.running.is_some()),
                error: state.and_then(|state| state.error.clone()),
            }
        });
        plugins.collect()
    }

    fn plugin_enabled(&self, manifest: &Manifest) -> bool {
        self.settings.lock().unwrap().plugins.get(&manifest.id).map_or(manifest.default_enabled, |plugin| plugin.enabled)
    }

    /// Turns a plugin on or off, now and for the next time NosVibeBOT starts. Turning on
    /// one that failed starts it again. Call it on the tokio runtime.
    pub fn set_plugin_enabled(self: &Arc<Self>, id: &str, enabled: bool) -> Result<()> {
        self.plugins.registered(id)?;
        let kept = {
            let _one_at_a_time = self.plugins.switching.lock().unwrap();
            let kept = {
                let mut settings = self.settings.lock().unwrap();
                settings.plugins.entry(id.to_owned()).or_default().enabled = enabled;
                settings.save(&self.data)
            };
            self.end_plugin(id, None, None);
            if enabled {
                self.start_plugin(id);
            }
            kept
        };
        self.announce_plugins();
        kept.context("the plugin was switched, but that could not be kept for the next time")
    }

    /// Starts the plugins that are on. Call it once, on the tokio runtime.
    pub(crate) fn start_plugins(self: &Arc<Self>) {
        let _one_at_a_time = self.plugins.switching.lock().unwrap();
        for registered in &self.plugins.registered {
            if self.plugin_enabled(&registered.manifest) {
                self.start_plugin(&registered.manifest.id);
            }
        }
    }

    fn start_plugin(self: &Arc<Self>, id: &str) {
        let Ok(registered) = self.plugins.registered(id) else { return };
        tracing::info!("plugin {id}: on");
        // Its own code from the first line: one that cannot even be made fails alone.
        let plugin = match catch_unwind(AssertUnwindSafe(|| registered.make())) {
            Ok(plugin) => plugin,
            Err(panic) => {
                let error = format!("it panicked: {}", panic_text(&*panic));
                tracing::error!("plugin {id} failed: {error}");
                self.plugins.live.lock().unwrap().insert(id.to_owned(), Live { error: Some(error), running: None });
                return;
            }
        };
        let instance = Instance::new(id, self.plugins.instances.fetch_add(1, Ordering::Relaxed) + 1);
        {
            // It is known as running before its `run` can end: a task spawned here gets
            // nowhere near this lock before it is let go.
            let mut live = self.plugins.live.lock().unwrap();
            let global = {
                let (plugin, host) = (plugin.clone(), self.host_of(&registered.manifest, &instance));
                self.supervise(&instance, Task::Run, async move { plugin.run(host).await })
            };
            let running = Running { instance, plugin, global, attached: HashMap::new(), calls: HashMap::new(), next_call: 0 };
            live.insert(id.to_owned(), Live { error: None, running: Some(running) });
        }
        self.attach_plugins();
    }

    /// Ends everything a plugin does and takes back what it held: of the instance that
    /// runs, or only if it is still the one `instance` names. With `error`, because it
    /// failed: it stays so until it is turned on again. Answers whether it ended one.
    fn end_plugin(self: &Arc<Self>, id: &str, instance: Option<u64>, error: Option<String>) -> bool {
        let ended = {
            let mut live = self.plugins.live.lock().unwrap();
            let Some(state) = live.get_mut(id) else { return false };
            if state.running.is_none() && instance.is_none() {
                // One that failed is turned off, or on again: why it failed is said no more.
                state.error = None;
            }
            if state.running.as_ref().is_none_or(|running| instance.is_some_and(|number| number != running.instance.number)) {
                return false;
            }
            state.error = error;
            state.running.take().expect("it runs")
        };
        tracing::info!("plugin {id}: off");
        // From here on nothing is begun for it; what it asked of a game client and is
        // under way is waited for by what takes back what it held.
        ended.instance.ended.store(true, Ordering::SeqCst);
        let tasks = std::iter::once(ended.global)
            .chain(ended.attached.into_values().map(|attached| attached.task))
            .chain(ended.calls.into_values());
        tasks.for_each(|task| task.abort());
        let (runtime, instance, plugin) = (self.clone(), ended.instance, ended.plugin);
        tokio::spawn(async move {
            runtime.take_back(&instance).await;
            // The plugin is let go of here, after what it held was taken back: a panic of
            // whatever it does at its end (a `Drop` of its own) is nobody else's.
            if catch_unwind(AssertUnwindSafe(move || drop(plugin))).is_err() {
                tracing::warn!("plugin {}: it panicked as it was let go of", instance.plugin);
            }
        });
        true
    }

    /// Takes back what an instance holds for characters that are no longer in the game
    /// on their client, or, once it ended, everything it holds. Comes after whatever the
    /// instance asked of a game client and was under way, and before what it asks next.
    ///
    /// Who is gone is looked at here, after the wait: a character that left and is back
    /// by then keeps what the instance held for it. It is the same character, and the same
    /// instance of the plugin.
    async fn take_back(self: &Arc<Self>, instance: &Arc<Instance>) {
        let _alone = instance.gate.write().await;
        let ended = instance.ended.load(Ordering::SeqCst);
        let present = if ended { HashMap::new() } else { self.characters_present() };
        let here = |(client_id, character_id): &(String, u32)| present.get(client_id) == Some(character_id);

        let streams: Vec<Held> = {
            let mut held = instance.held.lock().unwrap();
            match held.as_mut() {
                Some(held) if !ended => {
                    let gone: Vec<u64> =
                        held.iter().filter(|(_, held)| held.character.as_ref().is_some_and(|c| !here(c))).map(|(key, _)| *key).collect();
                    gone.iter().filter_map(|key| held.remove(key)).collect()
                }
                _ => held.take().into_iter().flat_map(HashMap::into_values).collect(),
            }
        };
        drop(streams);

        let layers: Vec<(String, u32)> = {
            let mut layers = instance.layers.lock().unwrap();
            let gone: Vec<_> = layers.iter().filter(|layer| !here(layer)).cloned().collect();
            for layer in &gone {
                layers.remove(layer);
            }
            gone
        };
        for (client_id, character_id) in layers {
            // A client that is gone holds nothing any more.
            let Ok(session) = self.session(&client_id) else { continue };
            if let Err(e) = session.release_packets(&instance.owner(character_id)).await {
                tracing::warn!("plugin {}: game client {client_id} was not told to let its packets pass again: {e}", instance.plugin);
            }
        }
    }

    /// The character that is in the game on each connected client.
    fn characters_present(&self) -> HashMap<String, u32> {
        let connected = self.clients().into_iter().filter(|client| client.status == ClientStatus::Connected);
        connected.filter_map(|client| Some((client.id, client.game?.player.id))).collect()
    }

    /// Has each plugin that is on run for exactly the characters that are in the game on
    /// a connected client right now, and hold nothing for those that left. Call it on the
    /// tokio runtime, whenever the clients change.
    pub(super) fn attach_plugins(self: &Arc<Self>) {
        for registered in &self.plugins.registered {
            let id = &registered.manifest.id;
            let mut live = self.plugins.live.lock().unwrap();
            // Looked at under the lock: of two that attach at once, the later one saw what is later.
            let present = self.characters_present();
            let Some(running) = live.get_mut(id).and_then(|state| state.running.as_mut()) else { continue };
            let instance = running.instance.clone();

            running.attached.retain(|client_id, attached| {
                let stays = present.get(client_id) == Some(&attached.character_id);
                if !stays {
                    attached.task.abort();
                }
                stays
            });
            let here = |(client_id, character_id): &(String, u32)| present.get(client_id) == Some(character_id);
            let holds_for_gone = instance.layers.lock().unwrap().iter().any(|layer| !here(layer))
                || instance
                    .held
                    .lock()
                    .unwrap()
                    .iter()
                    .flat_map(HashMap::values)
                    .any(|held| held.character.as_ref().is_some_and(|c| !here(c)));
            if holds_for_gone {
                let (runtime, instance) = (self.clone(), instance.clone());
                tokio::spawn(async move { runtime.take_back(&instance).await });
            }

            // Attached under the lock that decided it: a character is attached once.
            let host = self.host_of(&registered.manifest, &instance);
            for (client_id, character_id) in &present {
                if running.attached.contains_key(client_id) {
                    continue;
                }
                // It left again in this very moment: the next look attaches whoever is there then.
                let Some(character) = host.character(client_id).filter(|character| character.id() == *character_id) else { continue };
                let plugin = running.plugin.clone();
                let task = self.supervise(&instance, Task::Attach(client_id.clone()), async move { plugin.attach(character).await });
                running.attached.insert(client_id.clone(), Attached { character_id: *character_id, task });
            }
        }
    }

    /// Runs a task of a plugin where its end is seen: a panic, or a `run` that fails,
    /// marks the plugin as failed, if it is still the instance the task was of.
    fn supervise(
        self: &Arc<Self>,
        instance: &Arc<Instance>,
        task: Task,
        work: impl Future<Output = Result<()>> + Send + 'static,
    ) -> AbortHandle {
        let (runtime, instance) = (self.clone(), instance.clone());
        let watched = async move {
            let id = &instance.plugin;
            match AssertUnwindSafe(work).catch_unwind().await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => match task {
                    Task::Run => runtime.fail_plugin(&instance, format!("{e:#}")),
                    // One character it could not work for is not the end of the plugin.
                    Task::Attach(client_id) => tracing::warn!("plugin {id}: left game client {client_id}: {e:#}"),
                },
                Err(panic) => runtime.fail_plugin(&instance, format!("it panicked: {}", panic_text(&*panic))),
            }
        };
        tokio::spawn(watched).abort_handle()
    }

    fn fail_plugin(self: &Arc<Self>, instance: &Instance, error: String) {
        if self.end_plugin(&instance.plugin, Some(instance.number), Some(error.clone())) {
            tracing::error!("plugin {} failed: {error}", instance.plugin);
            self.announce_plugins();
        }
    }

    /// Asks a plugin something for its UI: about a character in the game on a client (the
    /// client's id and the character's), or about nothing in particular. Fails if the
    /// plugin is off, if another character plays on that client by now, if the plugin
    /// does not answer in time, or with what it says.
    pub async fn call_plugin(self: &Arc<Self>, id: &str, about: Option<(&str, u32)>, method: &str, params: Value) -> Result<Value> {
        let registered = self.plugins.registered(id)?;
        let (answer, asked) = {
            let mut live = self.plugins.live.lock().unwrap();
            let running =
                live.get_mut(id).and_then(|state| state.running.as_mut()).with_context(|| format!("the plugin `{id}` is not on"))?;
            let host = self.host_of(&registered.manifest, &running.instance);
            let character = match about {
                Some((client_id, character_id)) => {
                    let character = host.character(client_id).filter(|character| character.id() == character_id);
                    Some(character.context("that character is not in the game on this game client any more")?)
                }
                None => None,
            };
            let (plugin, call) = (running.plugin.clone(), Call { host, character, method: method.to_owned(), params });
            let (runtime, instance) = (self.clone(), running.instance.clone());
            // Known as a call of this instance before it runs: ending the instance ends it.
            // A panic fails the plugin from the task itself, whether or not the answer is still waited for.
            let answer = tokio::spawn(async move {
                let answer = AssertUnwindSafe(plugin.call(call)).catch_unwind().await;
                answer.map_err(|panic| {
                    let error = format!("it panicked: {}", panic_text(&*panic));
                    runtime.fail_plugin(&instance, error.clone());
                    error
                })
            });
            running.next_call += 1;
            running.calls.insert(running.next_call, answer.abort_handle());
            let asked = Asked { runtime: self, instance: running.instance.clone(), call: running.next_call, task: answer.abort_handle() };
            (answer, asked)
        };
        let _asked = asked;
        match tokio::time::timeout(CALL_TIMEOUT, answer).await {
            Ok(Ok(Ok(result))) => result,
            Ok(Ok(Err(error))) => bail!("the plugin `{id}` failed: {error}"),
            Ok(Err(_)) => bail!("the plugin `{id}` was stopped"),
            Err(_) => bail!("the plugin `{id}` did not answer `{method}` in time"),
        }
    }

    /// Counts a subscription among those that listen to the events of a plugin, until
    /// what is answered is dropped.
    pub(super) fn listen_to_plugin(self: &Arc<Self>, id: &str, client_id: Option<&str>) -> Listener {
        let key = (id.to_owned(), client_id.map(str::to_owned));
        self.plugins.listeners.send_modify(|listeners| *listeners.entry(key.clone()).or_default() += 1);
        Listener { runtime: self.clone(), key }
    }

    /// How many events a plugin told its UI so far (about a client).
    pub(super) fn told_by_plugin(&self, id: &str, client_id: Option<&str>) -> u64 {
        let emitted = self.plugins.emitted.lock().unwrap();
        emitted.get(&(id.to_owned(), client_id.map(str::to_owned))).copied().unwrap_or_default()
    }

    fn announce_plugins(&self) {
        // Read and told as one: of two announcements, the later one says what is later.
        let _in_order = self.plugins.announcing.lock().unwrap();
        self.announce(None, Update::Plugins { plugins: self.plugins() });
    }

    fn host_of(self: &Arc<Self>, manifest: &Manifest, instance: &Arc<Instance>) -> Host {
        Host::new(Arc::new(PluginHost { runtime: self.clone(), instance: instance.clone() }), manifest.clone())
    }
}

/// What a panic said.
fn panic_text(panic: &(dyn Any + Send)) -> &str {
    panic.downcast_ref::<&str>().copied().or_else(|| panic.downcast_ref::<String>().map(String::as_str)).unwrap_or("(nothing it could say)")
}

/// Ends a task when it is dropped.
struct AbortOnDrop(AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// NosVibeBOT, for one instance of a plugin.
struct PluginHost {
    runtime: Arc<Runtime>,
    instance: Arc<Instance>,
}

impl PluginHost {
    /// The session of a client, if that character is in the game on it right now.
    fn session_of(&self, client_id: &str, character_id: u32) -> Result<Arc<Session>> {
        let session = self.runtime.session(client_id)?;
        let playing = self.runtime.clients().into_iter().find(|client| client.id == client_id).and_then(|client| client.game);
        ensure!(
            playing.is_some_and(|game| game.player.id == character_id),
            "that character is not in the game on this game client any more"
        );
        Ok(session)
    }
}

#[async_trait]
impl HostApi for PluginHost {
    fn log(&self, plugin: &str, level: LogLevel, text: &str) {
        match level {
            LogLevel::Info => tracing::info!("plugin {plugin}: {text}"),
            LogLevel::Warn => tracing::warn!("plugin {plugin}: {text}"),
            LogLevel::Error => tracing::error!("plugin {plugin}: {text}"),
        }
    }

    fn check(&self, character: Option<(&str, u32)>) -> Result<()> {
        self.instance.running()?;
        if let Some((client_id, character_id)) = character {
            self.session_of(client_id, character_id)?;
        }
        Ok(())
    }

    fn clients(&self) -> Vec<ClientInfo> {
        self.runtime.clients()
    }

    fn folder(&self, plugin: &str) -> PathBuf {
        self.runtime.data.join("plugins").join(plugin)
    }

    fn emit(&self, plugin: &str, client_id: Option<&str>, event: Value) {
        if self.instance.running().is_err() {
            return;
        }
        // Numbered and told as one, so that the numbers are told in order.
        let mut emitted = self.runtime.plugins.emitted.lock().unwrap();
        let seq = emitted.entry((plugin.to_owned(), client_id.map(str::to_owned))).or_default();
        *seq += 1;
        self.runtime.announce(client_id, Update::Plugin { plugin: plugin.to_owned(), seq: *seq, event });
    }

    async fn listening(&self, plugin: &str, client_id: Option<&str>, wanted: bool) {
        let key = (plugin.to_owned(), client_id.map(str::to_owned));
        let mut listeners = self.runtime.plugins.listeners.subscribe();
        // The sender is the runtime's, which is kept here.
        let _ = listeners.wait_for(|listeners| listeners.contains_key(&key) == wanted).await;
    }

    fn log_lines(&self, limit: usize) -> Vec<LogLine> {
        self.runtime.plugins.log.lines(limit).into_iter().map(line_of).collect()
    }

    fn watch_log(&self) -> Stream<LogLine> {
        let (lines, taken) = mpsc::channel(WAITING);
        if self.instance.running().is_err() {
            // One that ended is given a stream that ends at once.
            return Stream::new(taken, ());
        }
        let log = self.runtime.plugins.log.clone();
        // From this moment on, not from when the task first runs.
        let mut logged = log.subscribe();
        let mut seen = *logged.borrow_and_update();
        let task = tokio::spawn(async move {
            loop {
                let (now, new) = log.lines_after(seen);
                seen = now;
                for line in new {
                    if lines.send(line_of(line)).await.is_err() {
                        return;
                    }
                }
                if logged.changed().await.is_err() {
                    return;
                }
            }
        });
        // Kept by the instance: one that ended meanwhile is given a stream that ends at once.
        match self.instance.keep(None, AbortOnDrop(task.abort_handle())) {
            Ok(keeping) => Stream::new(taken, keeping),
            Err(_) => {
                task.abort();
                Stream::new(taken, ())
            }
        }
    }

    fn packets(&self, client_id: &str, character_id: u32) -> Result<Stream<PacketBatch>> {
        self.instance.running()?;
        self.session_of(client_id, character_id)?;
        let (batches, taken) = mpsc::channel(WAITING);
        // Packets that could not be handed over, counted for the next batch that can.
        let mut lost = 0u32;
        let subscription = self.runtime.subscribe(Topic::Packets { client_id: client_id.to_owned() }, move |update| {
            let Update::Packets { packets, dropped } = update else { return true };
            match batches.try_send(PacketBatch { packets, dropped: dropped.saturating_add(lost) }) {
                Ok(()) => lost = 0,
                Err(mpsc::error::TrySendError::Full(batch)) => lost = batch.dropped.saturating_add(batch.packets.len() as u32),
                Err(mpsc::error::TrySendError::Closed(_)) => return false,
            }
            true
        });
        // Kept by the instance, for the character: the capture ends when either does.
        let keeping = self.instance.keep(Some((client_id.to_owned(), character_id)), subscription)?;
        // Looked at again now that it is kept: had the character left in between, nothing
        // would have known to take this back.
        self.session_of(client_id, character_id)?;
        Ok(Stream::new(taken, keeping))
    }

    async fn send_packet(&self, client_id: &str, character_id: u32, direction: PacketDirection, text: String) -> Result<()> {
        let _turn = self.instance.asking().await?;
        ensure!(!text.trim().is_empty(), "the packet is empty");
        Ok(self.session_of(client_id, character_id)?.inject_packet(direction, text).await?)
    }

    async fn block_packets(&self, _plugin: &str, client_id: &str, character_id: u32, rules: Vec<PacketRule>) -> Result<()> {
        let _turn = self.instance.asking().await?;
        let session = self.session_of(client_id, character_id)?;
        // Known as held before it is: what takes it back comes after this, and finds it.
        self.instance.layers.lock().unwrap().insert((client_id.to_owned(), character_id));
        block_packets(session, &self.instance.owner(character_id), rules).await
    }

    fn blocked_packets(&self, _plugin: &str, client_id: &str, character_id: u32) -> Vec<PacketRule> {
        let session = self.session_of(client_id, character_id);
        session.map(|session| session.blocked_packets(&self.instance.owner(character_id))).unwrap_or_default()
    }

    async fn inventory(&self, client_id: &str, character_id: u32) -> Result<Vec<Bag>> {
        let _turn = self.instance.asking().await?;
        self.session_of(client_id, character_id)?;
        self.runtime.inventory(client_id).await
    }

    async fn skills(&self, client_id: &str, character_id: u32) -> Result<Vec<Skill>> {
        let _turn = self.instance.asking().await?;
        self.session_of(client_id, character_id)?;
        Ok(self.runtime.skills(client_id).await?.skills)
    }

    async fn entities(&self, client_id: &str, character_id: u32) -> Result<Vec<Entity>> {
        let _turn = self.instance.asking().await?;
        Ok(self.session_of(client_id, character_id)?.entities().await?)
    }

    async fn ask(&self, client_id: &str, character_id: u32, method: &'static str, params: Value) -> Result<Value> {
        let _turn = self.instance.asking().await?;
        Ok(self.session_of(client_id, character_id)?.call_raw(method, params).await?)
    }

    fn bot_running(&self, client_id: &str) -> bool {
        self.runtime.bot_running(client_id)
    }

    fn start_bot(&self, client_id: &str, character_id: u32) -> Result<()> {
        self.instance.running()?;
        self.session_of(client_id, character_id)?;
        ensure!(!self.runtime.bot_running(client_id), "the bot of this character is already running");
        self.runtime.start_bot(client_id)
    }

    async fn stop_bot(&self, client_id: &str, character_id: u32) -> Result<bool> {
        let _turn = self.instance.asking().await?;
        self.session_of(client_id, character_id)?;
        self.runtime.stop_bot(client_id).await
    }

    async fn search(&self, client_id: &str, kind: CatalogKind, query: String) -> Result<Vec<CatalogEntry>> {
        self.runtime.search(client_id, kind, query).await
    }

    async fn image(&self, client_id: &str, image: ImageRef) -> Result<Option<Vec<u8>>> {
        self.runtime.image(client_id, image).await
    }
}

fn line_of((seq, line): (u64, log::Line)) -> LogLine {
    let level = match line.level {
        log::Level::Info => LogLevel::Info,
        log::Level::Warn => LogLevel::Warn,
        log::Level::Error => LogLevel::Error,
    };
    LogLine { seq, time: line.time, level, text: line.text }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use nosvibebot_plugin_api::Plugin;
    use serde_json::json;

    use super::*;
    use crate::testing::{Folder, runtime_with};

    const GOOD: &str = r#"
        name = "Good"
        description = "Answers what it is asked."
    "#;

    /// Answers `echo`, panics on `panic`, never answers `hang`; counts how often it ran.
    struct Echo(Arc<AtomicU32>);

    #[async_trait]
    impl Plugin for Echo {
        async fn run(&self, host: Host) -> Result<()> {
            self.0.fetch_add(1, Ordering::SeqCst);
            // Until it is turned off.
            host.listening(true).await;
            Ok(())
        }

        async fn call(&self, call: Call) -> Result<Value> {
            match call.method.as_str() {
                "echo" => Ok(call.params),
                "emit" => call.host.emit(call.params).map(|()| Value::Null),
                "panic" => panic!("on purpose"),
                "hang" => std::future::pending().await,
                other => bail!("no `{other}`"),
            }
        }
    }

    /// Fails as soon as it runs.
    struct Broken;

    #[async_trait]
    impl Plugin for Broken {
        async fn run(&self, _host: Host) -> Result<()> {
            bail!("cannot start")
        }
    }

    fn plugins(runs: &Arc<AtomicU32>) -> Vec<Registered> {
        let off = format!("{GOOD}\ndefault_enabled = false");
        let echo = |runs: &Arc<AtomicU32>| {
            let runs = runs.clone();
            move || Echo(runs.clone())
        };
        vec![
            Registered::new("good", GOOD, echo(runs)),
            Registered::new("broken", GOOD, || Broken),
            Registered::new("unmade", GOOD, || -> Echo { panic!("cannot be made") }),
            Registered::new("off", &off, echo(runs)),
        ]
    }

    async fn settle() {
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
    }

    fn view(runtime: &Runtime, id: &str) -> PluginView {
        runtime.plugins().into_iter().find(|plugin| plugin.manifest.id == id).unwrap()
    }

    #[tokio::test]
    async fn a_plugin_is_turned_on_and_off_while_nosvibebot_runs() {
        let folder = Folder::new();
        let runs = Arc::default();
        let runtime = runtime_with(&folder, plugins(&runs));
        runtime.start_plugins();
        settle().await;
        assert_eq!(runs.load(Ordering::SeqCst), 1, "only the one that is on by default runs");
        assert!(view(&runtime, "good").running && !view(&runtime, "off").running);

        let echoed = runtime.call_plugin("good", None, "echo", json!({ "a": 1 })).await.unwrap();
        assert_eq!(echoed, json!({ "a": 1 }));
        let off = runtime.call_plugin("off", None, "echo", Value::Null).await.unwrap_err();
        assert!(off.to_string().contains("not on"));

        runtime.set_plugin_enabled("off", true).unwrap();
        runtime.set_plugin_enabled("good", false).unwrap();
        settle().await;
        assert_eq!(runs.load(Ordering::SeqCst), 2);
        assert!(!view(&runtime, "good").enabled && !view(&runtime, "good").running);
        assert!(view(&runtime, "off").enabled && view(&runtime, "off").running);
        assert!(runtime.call_plugin("good", None, "echo", Value::Null).await.is_err());

        // What was chosen is there the next time NosVibeBOT starts.
        let again = runtime_with(&folder, plugins(&runs));
        assert!(!view(&again, "good").enabled && view(&again, "off").enabled);
        assert!(runtime.set_plugin_enabled("nobody", true).is_err());
    }

    #[tokio::test]
    async fn a_plugin_that_panics_fails_alone() {
        let folder = Folder::new();
        let runs = Arc::default();
        let runtime = runtime_with(&folder, plugins(&runs));
        runtime.start_plugins();
        runtime.set_plugin_enabled("off", true).unwrap();
        settle().await;
        // One that cannot start says why, and is not in anybody's way.
        let broken = view(&runtime, "broken");
        assert!(broken.enabled && !broken.running);
        assert_eq!(broken.error.as_deref(), Some("cannot start"));
        // Nor is one that cannot even be made.
        let unmade = view(&runtime, "unmade");
        assert!(unmade.enabled && !unmade.running && unmade.error.unwrap().contains("cannot be made"));

        let failed = runtime.call_plugin("good", None, "panic", Value::Null).await.unwrap_err();
        assert!(failed.to_string().contains("on purpose"), "{failed}");
        let good = view(&runtime, "good");
        assert!(!good.running);
        assert!(good.error.unwrap().contains("on purpose"));
        // The runtime and the other plugins go on.
        assert_eq!(runtime.call_plugin("off", None, "echo", json!(1)).await.unwrap(), json!(1));
        assert!(runtime.clients().is_empty());

        // Turning it on again starts it again.
        runtime.set_plugin_enabled("good", true).unwrap();
        settle().await;
        assert!(view(&runtime, "good").running && view(&runtime, "good").error.is_none());
        assert_eq!(runtime.call_plugin("good", None, "echo", json!(2)).await.unwrap(), json!(2));
    }

    #[tokio::test(start_paused = true)]
    async fn a_plugin_that_does_not_answer_is_not_waited_for() {
        let folder = Folder::new();
        let runtime = runtime_with(&folder, plugins(&Arc::default()));
        runtime.start_plugins();
        let late = runtime.call_plugin("good", None, "hang", Value::Null).await.unwrap_err();
        assert!(late.to_string().contains("in time"));
        assert!(view(&runtime, "good").running, "being slow is not failing");
    }

    #[tokio::test]
    async fn a_plugin_tells_its_ui_and_knows_whether_it_listens() {
        let folder = Folder::new();
        let runs = Arc::default();
        let runtime = runtime_with(&folder, plugins(&runs));
        runtime.start_plugins();
        let (told, mut events) = tokio::sync::mpsc::unbounded_channel();
        let subscription = runtime.subscribe(Topic::Plugin { id: "good".into(), client_id: None }, move |update| told.send(update).is_ok());
        settle().await;
        assert_eq!(*runtime.plugins.listeners.borrow(), HashMap::from([(("good".to_owned(), None), 1)]));

        runtime.call_plugin("good", None, "emit", json!("hello")).await.unwrap();
        // What another plugin says, or says about a client, is not for this subscription.
        runtime.announce(None, Update::Plugin { plugin: "off".into(), seq: 1, event: json!("other") });
        runtime.announce(Some("c"), Update::Plugin { plugin: "good".into(), seq: 1, event: json!("about c") });
        let update = events.recv().await.unwrap();
        assert!(matches!(update, Update::Plugin { plugin, event, .. } if plugin == "good" && event == "hello"));
        settle().await;
        assert!(events.try_recv().is_err());

        drop(subscription);
        settle().await;
        assert!(runtime.plugins.listeners.borrow().is_empty());
    }

    #[tokio::test]
    async fn what_was_asked_of_a_plugin_ends_when_it_is_turned_off() {
        let folder = Folder::new();
        let runtime = runtime_with(&folder, plugins(&Arc::default()));
        runtime.start_plugins();
        let hanging = tokio::spawn({
            let runtime = runtime.clone();
            async move { runtime.call_plugin("good", None, "hang", Value::Null).await }
        });
        settle().await;

        // Off and on again: the call was of the one that was turned off.
        runtime.set_plugin_enabled("good", false).unwrap();
        runtime.set_plugin_enabled("good", true).unwrap();
        let stopped = hanging.await.unwrap().unwrap_err();
        assert!(stopped.to_string().contains("was stopped"), "{stopped}");
        assert!(view(&runtime, "good").running, "the one that runs now is none the worse for it");
        assert!(runtime.plugins.live.lock().unwrap()["good"].running.as_ref().unwrap().calls.is_empty());
    }

    /// Hands what it was given to the test, as a plugin does that keeps it in a task of its own.
    struct Leaky(Arc<Mutex<Option<Host>>>);

    #[async_trait]
    impl Plugin for Leaky {
        async fn run(&self, host: Host) -> Result<()> {
            *self.0.lock().unwrap() = Some(host.clone());
            host.listening(true).await;
            Ok(())
        }
    }

    #[tokio::test]
    async fn what_a_plugin_kept_is_of_no_use_once_it_is_off() {
        let folder = Folder::new();
        let leaked = Arc::new(Mutex::new(None));
        let make = {
            let leaked = leaked.clone();
            move || Leaky(leaked.clone())
        };
        let runtime = runtime_with(&folder, vec![Registered::new("good", GOOD, make)]);
        runtime.start_plugins();
        settle().await;
        let host = leaked.lock().unwrap().take().expect("it ran");
        let (told, mut events) = tokio::sync::mpsc::unbounded_channel();
        let _subscription =
            runtime.subscribe(Topic::Plugin { id: "good".into(), client_id: None }, move |update| told.send(update).is_ok());
        let mut lines = host.watch_log().unwrap();
        // A subscription hears what is said once it has started.
        settle().await;
        host.emit("while it runs").unwrap();
        assert!(matches!(events.recv().await.unwrap(), Update::Plugin { event, .. } if event == "while it runs"));

        runtime.set_plugin_enabled("good", false).unwrap();
        settle().await;
        // The stream it kept has ended, a new one ends at once, and its UI hears nothing.
        assert!(lines.next().await.is_none());
        assert!(host.watch_log().unwrap().next().await.is_none());
        host.emit("after it was turned off").unwrap();
        settle().await;
        assert!(events.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_subscription_is_told_how_much_of_what_a_plugin_said_did_not_reach_it() {
        let folder = Folder::new();
        let runtime = runtime_with(&folder, plugins(&Arc::default()));
        // What the plugin told before anybody listened is not counted as missed.
        runtime.plugins.emitted.lock().unwrap().insert(("good".into(), None), 6);
        let (told, mut events) = tokio::sync::mpsc::unbounded_channel();
        let _subscription =
            runtime.subscribe(Topic::Plugin { id: "good".into(), client_id: None }, move |update| told.send(update).is_ok());
        settle().await;

        let say = |seq: u64| runtime.announce(None, Update::Plugin { plugin: "good".into(), seq, event: json!(seq) });
        say(7);
        say(8);
        say(11);
        assert!(matches!(events.recv().await.unwrap(), Update::Plugin { seq: 7, .. }));
        assert!(matches!(events.recv().await.unwrap(), Update::Plugin { seq: 8, .. }));
        assert!(matches!(events.recv().await.unwrap(), Update::Missed { count: 2 }));
        assert!(matches!(events.recv().await.unwrap(), Update::Plugin { seq: 11, .. }));
    }
}
