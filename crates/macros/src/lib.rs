//! Macros: workflows of the player's own, in Luau, run per game client.
//!
//! * `sandbox` is the Luau a macro runs in and the limits around it.
//! * `api` is what a macro can do: read the game, act in it, wait for it.
//! * `ctx` is what that API works with for one run.
//! * [`Host`] is what the engine needs from the rest of the app, and [`MacroEvent`] what it
//!   tells it.
//! * `compile` turns the steps of a macro into the Luau it runs.
//!
//! A macro is a config ([`nosvibebot_configs::macros`]): it plays one or more characters, each
//! with steps (turned into Luau) or a script of its own. A run plays each of them on a client,
//! all at the same time, each in a Luau state of its own, on one task; stopping a run drops
//! it wherever it waits. A run belongs to one client. While it runs it holds the bots of the
//! characters it moves (those whose bot does not follow its own route) and has them help as
//! the macro says. The triggers of the macros the player armed on a client are watched
//! there.

#![forbid(unsafe_code)]

mod api;
mod compile;
mod ctx;
mod dialogs;
mod hold;
mod host;
mod sandbox;
mod timespace;

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use mlua::{Function, Result as LuaResult, Value};
use nosvibebot_configs::{
    config::{Config, ConfigBody},
    macros::{ArmedMacro, LogLevel, MacroConfig, MacroLogLine, MacroMember, MacroRun, RunState, Trigger},
};
use nosvibebot_game::packets::Packet;
use nosvibebot_link::GameLink;
use tokio::{
    sync::{broadcast, watch},
    task::AbortHandle,
    time::{MissedTickBehavior, interval, timeout},
};

use compile::condition;
pub use ctx::Guard;
use ctx::{Ctx, Exit, RunShared, Syncs};
pub use host::{Host, MacroEvent, MacrosView};

/// How many macros may run at once on one client.
const MAX_RUNS: usize = 8;
/// How many ended runs are kept to be shown.
const KEEP_ENDED: usize = 20;
/// How many lines of log are kept per client.
const KEEP_LOGS: usize = 300;
/// How long a line of log may be; what is more of it is left out. With `KEEP_LOGS`, this
/// bounds what the log of a client takes, whatever a macro prints.
const MAX_LOG_BYTES: usize = 4096;
/// How often the triggers of an armed client are looked at.
const TRIGGER_TICK: Duration = Duration::from_millis(500);
/// How long a condition of a trigger may take.
const CHECK_TIMEOUT: Duration = Duration::from_secs(3);
/// The shortest time between two runs of a macro on an interval.
const MIN_INTERVAL: Duration = Duration::from_secs(1);
/// How many packets wait for macros that are busy with others.
const PACKET_BACKLOG: usize = 512;

/// The macros of every client on this machine.
#[derive(Default)]
pub struct Macros {
    clients: Clients,
    /// Taken while a run is started, from looking whether its characters are free until it
    /// is among the runs: two starts at once cannot both find a character free.
    starting: Mutex<()>,
}

/// The macros of each client, by its id.
pub(crate) type Clients = Arc<Mutex<HashMap<String, Arc<ClientShared>>>>;

/// The macros of a client, made when first asked for.
pub(crate) fn shared_of(clients: &Clients, client_id: &str) -> Arc<ClientShared> {
    clients.lock().unwrap().entry(client_id.to_owned()).or_insert_with(|| Arc::new(ClientShared::new(client_id))).clone()
}

/// The macros of one client: their runs, their log, their triggers and their packets.
pub struct ClientShared {
    client_id: String,
    packets: broadcast::Sender<Packet>,
    /// How many runs wait for packets right now.
    listeners: AtomicUsize,
    /// Runs changed (one started, ended, or moved on to another step) since the UI
    /// was told.
    dirty: AtomicBool,
    state: Mutex<ClientState>,
    /// Whether the NPC dialogs of the client are skipped, for which runs.
    skipping: Mutex<dialogs::Skipping>,
    /// The packets the macros have the DLL drop, to answer them in the game's place.
    held: Mutex<hold::Held>,
    /// Taken while the DLL is told what is held, so that changes reach it in order.
    holds_sync: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct ClientState {
    /// The macros whose triggers are armed on this client.
    armed: Vec<Armed>,
    triggers: Option<AbortHandle>,
    /// Whether an armed trigger waits for packets.
    packet_triggers: bool,
    /// Whether the DLL was asked to capture packets for the macros.
    capturing: bool,
    runs: Vec<Run>,
    logs: VecDeque<MacroLogLine>,
    unsent: Vec<MacroLogLine>,
    /// What the UI was last told.
    published: Option<(Vec<ArmedMacro>, Vec<MacroRun>)>,
}

/// A macro armed on a client.
#[derive(Clone)]
struct Armed {
    config: Config,
    members: Vec<MacroMember>,
    /// When it was armed: an interval counts from here until it first ran.
    since: Instant,
}

impl Armed {
    fn describe(&self) -> ArmedMacro {
        ArmedMacro { macro_id: self.config.id.clone(), name: self.config.name.clone(), members: self.members.clone() }
    }
}

struct Run {
    info: MacroRun,
    /// The clients whose bots it holds, which no other macro that moves them may run on.
    controls: Vec<String>,
    /// The names of its characters, when it has several: an error says whose it is.
    names: Vec<String>,
    shared: Arc<RunShared>,
    /// One per character.
    guards: Vec<Arc<Guard>>,
    task: Option<AbortHandle>,
    done: watch::Sender<bool>,
    ended: Option<Instant>,
    /// It gave its bots back and stopped those it started: its characters are free again.
    cleaned: Arc<AtomicBool>,
}

impl Run {
    fn running(&self) -> bool {
        self.info.state == RunState::Running
    }

    /// What the UI is told about it.
    fn describe(&self) -> MacroRun {
        let steps = self.shared.steps.iter().map(|step| step.load(Ordering::Relaxed)).collect();
        MacroRun { steps, ..self.info.clone() }
    }

    fn stopped(&self) -> bool {
        self.guards.iter().any(|guard| guard.stopped())
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

impl ClientShared {
    fn new(client_id: &str) -> Self {
        Self {
            client_id: client_id.to_owned(),
            packets: broadcast::channel(PACKET_BACKLOG).0,
            listeners: AtomicUsize::new(0),
            dirty: AtomicBool::new(false),
            state: Mutex::default(),
            skipping: Mutex::default(),
            held: Mutex::default(),
            holds_sync: tokio::sync::Mutex::default(),
        }
    }

    pub fn log(&self, level: LogLevel, run_id: String, name: String, text: String) {
        let line = MacroLogLine { time: now_ms(), run_id, name, level, text: capped(text) };
        let mut state = self.state.lock().unwrap();
        if state.logs.len() >= KEEP_LOGS {
            state.logs.pop_front();
        }
        state.logs.push_back(line.clone());
        // No more waits for the UI than is kept: the oldest is not sent.
        if state.unsent.len() >= KEEP_LOGS {
            state.unsent.remove(0);
        }
        state.unsent.push(line);
    }

    /// Something about the runs changed.
    pub fn touch(&self) {
        self.dirty.store(true, Ordering::Relaxed);
    }

    /// Starts listening to the client's packets. They are captured for as long as somebody
    /// listens.
    pub fn listen(self: &Arc<Self>, host: Arc<dyn Host>) -> PacketListener {
        let receiver = self.packets.subscribe();
        self.listeners.fetch_add(1, Ordering::Relaxed);
        self.update_capture(&*host);
        PacketListener { receiver, client: self.clone(), host }
    }

    fn update_capture(&self, host: &dyn Host) {
        let mut state = self.state.lock().unwrap();
        let wanted = self.listeners.load(Ordering::Relaxed) > 0 || (!state.armed.is_empty() && state.packet_triggers);
        if wanted != state.capturing {
            state.capturing = wanted;
            host.capture_packets(&self.client_id, wanted);
        }
    }

    fn running(&self, macro_id: &str) -> bool {
        self.state.lock().unwrap().runs.iter().any(|run| run.running() && run.info.macro_id == macro_id)
    }

    /// When the last run of a macro ended, if one did lately.
    fn last_end(&self, macro_id: &str) -> Option<Instant> {
        self.state.lock().unwrap().runs.iter().filter(|run| run.info.macro_id == macro_id).filter_map(|run| run.ended).max()
    }

    /// Notes how a run ended (with the character an error is about), unless it was stopped
    /// already.
    fn finish(&self, run_id: &str, result: Result<(), (usize, mlua::Error)>) {
        let mut state = self.state.lock().unwrap();
        let Some(run) = state.runs.iter_mut().find(|run| run.info.run_id == run_id && run.running()) else { return };
        let stopped = run.stopped();
        let (character, result) = match result {
            Ok(()) => (None, Ok(())),
            Err((character, error)) => (Some(character), Err(error)),
        };
        let (end, error) = match &result {
            Ok(()) => (RunState::Finished, None),
            Err(error) => match error.downcast_ref::<Exit>() {
                Some(Exit::Stop(_)) => (RunState::Finished, None),
                Some(Exit::Fail(message)) => (RunState::Failed, Some(message.clone())),
                None if stopped => (RunState::Stopped, None),
                None => (RunState::Failed, Some(sandbox::describe(error))),
            },
        };
        // Whose error it is, when the macro plays several characters.
        let whose = character.and_then(|character| run.names.get(character)).map(|name| format!("[{name}] ")).unwrap_or_default();
        let error = error.map(|error| format!("{whose}{error}"));
        run.info.state = end;
        run.info.error = error.clone();
        run.info.character = character.filter(|_| error.is_some());
        run.info.ended_at = Some(now_ms());
        run.ended = Some(Instant::now());
        run.task = None;
        run.done.send_replace(true);
        let (run_id, name) = (run.info.run_id.clone(), run.info.name.clone());
        let (level, text) = match (end, error, &result) {
            (RunState::Failed, Some(error), _) => (LogLevel::Error, format!("Failed: {error}")),
            (_, _, Err(error)) => match error.downcast_ref::<Exit>() {
                Some(Exit::Stop(Some(message))) => (LogLevel::Info, format!("Ended: {message}")),
                _ => (LogLevel::Info, "Ended".into()),
            },
            _ => (LogLevel::Info, "Ended".into()),
        };
        drop(state);
        self.log(level, run_id, name, text);
        self.prune();
        self.touch();
    }

    /// Forgets the oldest ended runs.
    fn prune(&self) {
        let mut state = self.state.lock().unwrap();
        let ended = state.runs.iter().filter(|run| !run.running()).count();
        if ended > KEEP_ENDED {
            let mut extra = ended - KEEP_ENDED;
            state.runs.retain(|run| {
                if extra > 0 && !run.running() {
                    extra -= 1;
                    return false;
                }
                true
            });
        }
    }

    /// Stops runs: one, or all of them. Answers how many.
    fn stop(&self, run_id: Option<&str>) -> usize {
        self.stop_where(|run| run_id.is_none_or(|id| id == run.run_id))
    }

    /// Stops the runs that are `wanted`. Answers how many.
    fn stop_where(&self, wanted: impl Fn(&MacroRun) -> bool) -> usize {
        let (mut stopped, mut tasks) = (Vec::new(), Vec::new());
        {
            let mut state = self.state.lock().unwrap();
            for run in state.runs.iter_mut().filter(|run| run.running() && wanted(&run.info)) {
                for guard in &run.guards {
                    guard.stop();
                }
                tasks.extend(run.task.take());
                run.info.state = RunState::Stopped;
                run.info.ended_at = Some(now_ms());
                run.ended = Some(Instant::now());
                run.done.send_replace(true);
                stopped.push((run.info.run_id.clone(), run.info.name.clone()));
            }
        }
        // Aborted without the lock: what a run leaves behind may need it.
        for task in tasks {
            task.abort();
        }
        let count = stopped.len();
        for (run_id, name) in stopped {
            self.log(LogLevel::Info, run_id, name, "Stopped".into());
        }
        if count > 0 {
            self.touch();
        }
        count
    }

    fn describe(&self) -> (Vec<ArmedMacro>, Vec<MacroRun>) {
        let state = self.state.lock().unwrap();
        (state.armed.iter().map(Armed::describe).collect(), state.runs.iter().map(Run::describe).collect())
    }

    /// The macro that moves the character of this client, if any: of this client, or one of
    /// another client that plays it too. One that ended has it until it gave its bot back.
    fn controller(&self, client_id: &str) -> Option<String> {
        let state = self.state.lock().unwrap();
        let has = |run: &&Run| (run.running() || !run.cleaned.load(Ordering::Relaxed)) && run.controls.iter().any(|id| id == client_id);
        let run = state.runs.iter().find(has);
        run.map(|run| run.info.name.clone())
    }
}

/// A run's interest in the packets of its client; it ends when this is dropped.
pub struct PacketListener {
    receiver: broadcast::Receiver<Packet>,
    client: Arc<ClientShared>,
    host: Arc<dyn Host>,
}

impl PacketListener {
    pub async fn recv(&mut self) -> Result<Packet, broadcast::error::RecvError> {
        self.receiver.recv().await
    }

    fn try_recv(&mut self) -> Option<Packet> {
        loop {
            match self.receiver.try_recv() {
                Ok(packet) => return Some(packet),
                Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                Err(_) => return None,
            }
        }
    }
}

impl Drop for PacketListener {
    fn drop(&mut self) {
        self.client.listeners.fetch_sub(1, Ordering::Relaxed);
        self.client.update_capture(&*self.host);
    }
}

/// A line of log no longer than `MAX_LOG_BYTES`, in memory no larger than it is long: what
/// was left out is not kept.
fn capped(text: String) -> String {
    if text.len() <= MAX_LOG_BYTES {
        // What it was put together in may be larger than it.
        return String::from(text.as_str());
    }
    let left_out = text.len() - MAX_LOG_BYTES;
    let mut end = MAX_LOG_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… ({left_out} more bytes left out)", &text[..end])
}

/// Gives the bots back when a run that held them ends, however it ends, and stops those it
/// started.
struct Release {
    host: Arc<dyn Host>,
    /// The clients of the characters of the macro.
    clients: Vec<String>,
    run: Arc<RunShared>,
    /// Turns true once all of it is done.
    cleaned: Arc<AtomicBool>,
    began: bool,
}

impl Release {
    /// Gives the bots back now and stops those the run started, on a task of its own (so
    /// that it is done even if the run is dropped meanwhile), which it answers. Once only.
    fn clean(&mut self) -> Option<tokio::task::JoinHandle<()>> {
        if std::mem::replace(&mut self.began, true) {
            return None;
        }
        let holder = &self.run.run_id;
        // Those of its characters, and those it took of others (`client()`).
        let mut clients: HashSet<String> = self.run.held_bots.lock().unwrap().drain().collect();
        clients.extend(self.clients.iter().cloned());
        for client_id in &clients {
            self.host.release_bot(client_id, holder);
            self.host.release_bot(client_id, &format!("{holder}:pause"));
        }
        let started = std::mem::take(&mut *self.run.started_bots.lock().unwrap());
        let stops: Vec<_> = started.iter().map(|client_id| self.host.stop_bot(client_id)).collect();
        let cleaned = self.cleaned.clone();
        let runtime = tokio::runtime::Handle::try_current().ok().filter(|_| !stops.is_empty());
        let Some(runtime) = runtime else {
            cleaned.store(true, Ordering::Relaxed);
            return None;
        };
        Some(runtime.spawn(async move {
            for stop in stops {
                if let Err(e) = stop.await {
                    tracing::warn!("cannot stop the bot a macro started: {e:#}");
                }
            }
            cleaned.store(true, Ordering::Relaxed);
        }))
    }
}

impl Drop for Release {
    fn drop(&mut self) {
        self.clean();
    }
}

/// What the bot of each character of a macro plays while the macro has it: the configs the
/// macro chose over the character's own. Absent for the characters it chose none for.
fn bot_configs(host: &dyn Host, body: &MacroConfig, clients: &[String]) -> Result<HashMap<String, nosvibebot_configs::bot::BotConfig>> {
    let mut all = HashMap::new();
    for (character, client_id) in body.characters.iter().zip(clients) {
        let chosen = &character.configs;
        if chosen.is_empty() {
            continue;
        }
        let mut stored = HashMap::new();
        for id in chosen.ids() {
            let config = host
                .stored_config(id)
                .with_context(|| format!("the config {id} the macro plays is no longer among the player's configs"))?;
            stored.insert(id.to_owned(), config.body);
        }
        let body_of = |id: &Option<String>| id.as_ref().and_then(|id| stored.get(id));
        let mut config = host.own_bot_config(client_id);
        if let Some(ConfigBody::Combat(combat)) = body_of(&chosen.combat) {
            config.combat = combat.clone();
        }
        if let Some(ConfigBody::Skills(skills)) = body_of(&chosen.skills) {
            config.skills = skills.rules.clone();
        }
        if let Some(ConfigBody::Items(items)) = body_of(&chosen.items) {
            config.items = items.rules.clone();
        }
        if let Some(ConfigBody::Drops(drops)) = body_of(&chosen.drops) {
            config.drops = Some(drops.clone());
        }
        all.insert(client_id.clone(), config);
    }
    Ok(all)
}

/// Runs a script to its end.
async fn execute(ctx: Arc<Ctx>, source: String) -> LuaResult<()> {
    let lua = sandbox::new_vm(ctx.guard.clone(), |lua| api::install(lua, ctx.clone()))?;
    let function = sandbox::compile(&lua, &source)?;
    ctx.guard.waited();
    ctx.guard.turns(function.call_async::<()>(())).await
}

/// What a macro config says, if it is one.
fn body_of(config: &Config) -> Result<&MacroConfig> {
    match &config.body {
        ConfigBody::Macro(body) => Ok(body),
        _ => bail!("'{}' is not a macro", config.name),
    }
}

impl Macros {
    fn client(&self, client_id: &str) -> Arc<ClientShared> {
        shared_of(&self.clients, client_id)
    }

    /// Starts a macro on a client for the player, who asked for it now: each of its
    /// characters with the client `members` gives it (a macro of one character: with this
    /// client, unless `members` says otherwise). Answers the id of the run and what turns
    /// true once it ended.
    pub fn start(
        &self,
        host: &Arc<dyn Host>,
        client_id: &str,
        config: Config,
        members: Vec<MacroMember>,
        cause: &str,
    ) -> Result<(String, watch::Receiver<bool>)> {
        let body = body_of(&config)?;
        if let Some(problem) = body.character_problem() {
            bail!("{problem}");
        }
        host.link(client_id).context("this client is not connected")?;
        let several = body.characters.len() > 1;
        // The client of every character, in the order of the characters.
        let mut party = Vec::new();
        for character in &body.characters {
            let key = character.key();
            let member = members.iter().find(|member| member.character == key).map(|member| member.client_id.clone());
            let played_by = match (member, several) {
                (Some(member), _) => member,
                (None, false) => client_id.to_owned(),
                (None, true) => bail!("no character plays {}", character.name),
            };
            let link = host.link(&played_by).with_context(|| format!("the character playing {} is not connected", character.name))?;
            if party.iter().any(|(_, known, _): &(String, String, Arc<dyn GameLink>)| *known == played_by) {
                bail!("one character cannot play two characters of a macro");
            }
            party.push((key, played_by, link));
        }
        let clients: Vec<String> = party.iter().map(|(_, client, _)| client.clone()).collect();
        // The characters the macro moves: those whose bot does not follow its route.
        let controls: Vec<String> =
            body.characters.iter().zip(&clients).filter(|(character, _)| !character.bot.route).map(|(_, client)| client.clone()).collect();
        // From here until the run is among the runs, no other start looks.
        let starting = self.starting.lock().unwrap();
        let all: Vec<Arc<ClientShared>> = self.clients.lock().unwrap().values().cloned().collect();
        for played in &controls {
            if let Some(other) = all.iter().find_map(|shared| shared.controller(played)) {
                bail!("'{other}' moves a character of this macro; stop it first");
            }
        }
        let client = self.client(client_id);
        let run_id = uuid::Uuid::new_v4().to_string();
        let shared = Arc::new(RunShared {
            run_id: run_id.clone(),
            name: config.name.clone(),
            steps: body.characters.iter().map(|_| Default::default()).collect(),
            syncs: Syncs::new(body.syncs()),
            bot_configs: bot_configs(&**host, body, &clients)?,
            started_bots: Mutex::default(),
            held_bots: Mutex::default(),
        });
        let guards: Vec<Arc<Guard>> = body.characters.iter().map(|_| Guard::new()).collect();
        let names: Vec<String> =
            if several { body.characters.iter().map(|character| character.name.clone()).collect() } else { Vec::new() };
        let (done, ended) = watch::channel(false);
        let cleaned = Arc::new(AtomicBool::new(false));
        {
            let mut state = client.state.lock().unwrap();
            let running = state.runs.iter().filter(|run| run.running()).count();
            ensure!(running < MAX_RUNS, "{MAX_RUNS} macros run on this character already");
            let info = MacroRun {
                run_id: run_id.clone(),
                macro_id: config.id.clone(),
                name: config.name.clone(),
                state: RunState::Running,
                cause: cause.to_owned(),
                started_at: now_ms(),
                ended_at: None,
                steps: Vec::new(),
                error: None,
                character: None,
                members: party
                    .iter()
                    .map(|(key, client_id, _)| MacroMember { character: key.clone(), client_id: client_id.clone() })
                    .collect(),
            };
            let run = Run {
                info,
                controls,
                names: names.clone(),
                shared: shared.clone(),
                guards: guards.clone(),
                task: None,
                done,
                ended: None,
                cleaned: cleaned.clone(),
            };
            state.runs.push(run);
        }
        drop(starting);
        let mut release = Release { host: host.clone(), clients: clients.clone(), run: shared.clone(), cleaned, began: false };
        let permissions = body.permissions();
        let mut lanes = Vec::new();
        for (index, character) in body.characters.iter().enumerate() {
            let (_, played_by, link) = &party[index];
            // Each character listens to the packets of its own client; the log is the run's.
            let ctx = Ctx::new(
                played_by.clone(),
                link.clone(),
                host.clone(),
                client.clone(),
                permissions.clone(),
                Some(shared.clone()),
                guards[index].clone(),
            )
            .listening(self.clients.clone())
            .with_party(party.clone())
            .playing(index, names.get(index).cloned(), character.bot);
            let ctx = Arc::new(ctx);
            // A bot that follows its own route is left as it is: the macro runs alongside it.
            if !character.bot.route
                && let Err(e) = ctx.take_bot()
            {
                ctx.log(LogLevel::Warn, format!("{e}"));
            }
            lanes.push((index, ctx, compile::source(character)));
        }
        let task = {
            let (client, run_id, shared) = (client.clone(), run_id.clone(), shared.clone());
            tokio::spawn(async move {
                let characters = lanes.into_iter().map(|(index, ctx, source)| {
                    let shared = shared.clone();
                    async move {
                        let result = execute(ctx, source).await;
                        shared.syncs.ended(index);
                        result.map_err(|error| (index, error))
                    }
                });
                // The first error (or `stop()`) of any character ends them all. Should the
                // engine itself break down, the run still ends as one that failed.
                let all = std::panic::AssertUnwindSafe(futures_util::future::try_join_all(characters));
                let result = match futures_util::FutureExt::catch_unwind(all).await {
                    Ok(result) => result.map(|_| ()),
                    Err(_) => Err((0, mlua::Error::runtime("the macro engine broke down running it (see the console of NosVibeBOT)"))),
                };
                // Its characters are free before it is said to have ended.
                if let Some(cleaning) = release.clean() {
                    let _ = cleaning.await;
                }
                client.finish(&run_id, result);
            })
        };
        if let Some(run) = client.state.lock().unwrap().runs.iter_mut().find(|run| run.info.run_id == run_id && run.running()) {
            run.task = Some(task.abort_handle());
        }
        client.log(LogLevel::Info, run_id.clone(), config.name.clone(), format!("Started ({cause})"));
        client.touch();
        Ok((run_id, ended))
    }

    /// Starts one of the macros the character of a client has at hand, or else another of
    /// the player's (for another character that plays the same route).
    pub fn start_by_id(
        &self,
        host: &Arc<dyn Host>,
        client_id: &str,
        macro_id: &str,
        cause: &str,
    ) -> Result<(String, watch::Receiver<bool>)> {
        let config = host
            .macros_of(client_id)
            .into_iter()
            .find(|config| config.id == macro_id)
            .or_else(|| host.stored_config(macro_id))
            .context("the macro is no longer among the player's configs")?;
        ensure!(body_of(&config)?.characters.len() == 1, "'{}' plays several characters: start it from the Macros page", config.name);
        self.start(host, client_id, config, Vec::new(), cause)
    }

    /// Stops a run of a macro on a client, or all of them. Answers how many were stopped.
    pub fn stop(&self, client_id: &str, run_id: Option<&str>) -> usize {
        self.client(client_id).stop(run_id)
    }

    /// Arms the trigger of a macro on a client (with its config, and for a party macro the
    /// characters of its roles), or disarms it (without a config).
    pub fn arm(
        self: &Arc<Self>,
        host: &Arc<dyn Host>,
        client_id: &str,
        macro_id: &str,
        config: Option<Config>,
        members: Vec<MacroMember>,
    ) -> Result<()> {
        if let Some(config) = &config {
            let body = body_of(config)?;
            ensure!(body.trigger != Trigger::Manual, "'{}' has no trigger to arm", config.name);
            if let Some(problem) = body.character_problem() {
                bail!("{problem}");
            }
            if body.characters.len() > 1 {
                for character in &body.characters {
                    let key = character.key();
                    ensure!(members.iter().any(|member| member.character == key), "no character plays {}", character.name);
                }
            }
        }
        let client = self.client(client_id);
        let mut state = client.state.lock().unwrap();
        let name = config.as_ref().map(|config| config.name.clone());
        state.armed.retain(|armed| armed.config.id != macro_id);
        if let Some(config) = config {
            state.armed.push(Armed { config, members, since: Instant::now() });
        }
        let (previous, start) = match (state.armed.is_empty(), state.triggers.is_some()) {
            (true, true) => (state.triggers.take(), false),
            (false, false) => (None, true),
            _ => (None, false),
        };
        if start {
            let (engine, host, client) = (self.clone(), host.clone(), client.clone());
            state.triggers = Some(tokio::spawn(async move { engine.watch_triggers(host, client).await }).abort_handle());
        }
        if state.armed.is_empty() {
            state.packet_triggers = false;
        }
        drop(state);
        if let Some(task) = previous {
            task.abort();
        }
        client.update_capture(&**host);
        let text = match &name {
            Some(_) => "Trigger armed",
            None => "Trigger disarmed",
        };
        client.log(LogLevel::Info, String::new(), name.unwrap_or_else(|| "Triggers".into()), text.into());
        client.touch();
        Ok(())
    }

    /// Takes new versions of configs: the armed macros follow them.
    pub fn update(&self, configs: &[Config]) {
        let clients: Vec<Arc<ClientShared>> = self.clients.lock().unwrap().values().cloned().collect();
        for client in clients {
            let mut state = client.state.lock().unwrap();
            for armed in &mut state.armed {
                if let Some(config) = configs.iter().find(|config| config.id == armed.config.id) {
                    armed.config = config.clone();
                }
            }
        }
    }

    /// Disarms the macros that were deleted, and stops their runs.
    pub fn forget(&self, ids: &[String]) {
        let clients: Vec<Arc<ClientShared>> = self.clients.lock().unwrap().values().cloned().collect();
        for client in clients {
            client.state.lock().unwrap().armed.retain(|armed| !ids.contains(&armed.config.id));
            client.stop_where(|run| ids.contains(&run.macro_id));
            client.touch();
        }
    }

    /// Everything about a client's macros, for whoever asks.
    pub fn describe(&self, client_id: &str) -> MacrosView {
        let client = self.client(client_id);
        let (armed, runs) = client.describe();
        let logs = client.state.lock().unwrap().logs.iter().cloned().collect();
        MacrosView { armed, runs, logs }
    }

    /// Tells the host what changed since the last time.
    pub fn flush(&self, host: &dyn Host) {
        let clients: Vec<Arc<ClientShared>> = self.clients.lock().unwrap().values().cloned().collect();
        for client in clients {
            // Steps move on without touching; they are compared here.
            let current = client.describe();
            let lines = std::mem::take(&mut client.state.lock().unwrap().unsent);
            let changed = {
                let mut state = client.state.lock().unwrap();
                let changed = state.published.as_ref() != Some(&current);
                if changed {
                    state.published = Some(current.clone());
                }
                changed
            };
            client.dirty.store(false, Ordering::Relaxed);
            let client_id = client.client_id.clone();
            if changed {
                let (armed, runs) = current;
                host.report(MacroEvent::Changed { client_id: client_id.clone(), armed, runs });
            }
            if !lines.is_empty() {
                host.report(MacroEvent::Log { client_id, lines });
            }
        }
    }

    /// Hands packets of a client to its macros that wait for them.
    pub fn packets(&self, client_id: &str, packets: &[Packet]) {
        let Some(client) = self.clients.lock().unwrap().get(client_id).cloned() else { return };
        if client.packets.receiver_count() == 0 {
            return;
        }
        for packet in packets {
            let _ = client.packets.send(packet.clone());
        }
    }

    /// Ends everything of the clients that are gone.
    pub fn retain(&self, alive: impl Fn(&str) -> bool) {
        let gone: Vec<Arc<ClientShared>> = {
            let mut clients = self.clients.lock().unwrap();
            let gone = clients.iter().filter(|(id, _)| !alive(id)).map(|(_, client)| client.clone()).collect();
            clients.retain(|id, _| alive(id));
            gone
        };
        for client in gone {
            client.stop(None);
            let triggers = client.state.lock().unwrap().triggers.take();
            if let Some(task) = triggers {
                task.abort();
            }
        }
    }

    /// Fires the triggers of a client's macros, for as long as they are armed.
    async fn watch_triggers(self: Arc<Self>, host: Arc<dyn Host>, client: Arc<ClientShared>) {
        let client_id = client.client_id.clone();
        let mut tick = interval(TRIGGER_TICK);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut watcher: Option<(Arc<Ctx>, mlua::Lua)> = None;
        let mut checks: HashMap<String, Function> = HashMap::new();
        let mut listener: Option<PacketListener> = None;
        let mut last_map: Option<u32> = None;
        let mut fired: HashMap<String, Instant> = HashMap::new();
        let mut packet_fired: HashSet<String> = HashSet::new();
        // The last problem told about each macro, so that it is told once.
        let mut told: HashMap<String, String> = HashMap::new();
        // What checks the conditions of the macros of several characters, by macro.
        let mut parties: HashMap<String, PartyWatcher> = HashMap::new();

        loop {
            tick.tick().await;
            let Some(link) = host.link(&client_id) else {
                watcher = None;
                continue;
            };
            let (ctx, lua) = match &watcher {
                Some(watcher) => watcher.clone(),
                None => {
                    let ctx = Arc::new(
                        Ctx::new(client_id.clone(), link.clone(), host.clone(), client.clone(), Vec::new(), None, Guard::new())
                            .listening(self.clients.clone()),
                    );
                    match sandbox::new_vm(ctx.guard.clone(), |lua| api::install(lua, ctx.clone())) {
                        Ok(lua) => {
                            checks.clear();
                            watcher.insert((ctx, lua)).clone()
                        }
                        Err(e) => {
                            client.log(LogLevel::Error, String::new(), "Triggers".into(), format!("cannot watch the triggers: {e}"));
                            return;
                        }
                    }
                }
            };
            ctx.invalidate();
            ctx.guard.waited();

            let armed = client.state.lock().unwrap().armed.clone();
            let macros: Vec<(Config, MacroConfig)> = armed
                .iter()
                .filter_map(|armed| match &armed.config.body {
                    ConfigBody::Macro(body) if body.trigger != Trigger::Manual => Some((armed.config.clone(), body.clone())),
                    _ => None,
                })
                .collect();
            parties.retain(|id, _| macros.iter().any(|(config, _)| config.id == *id));

            // Packets: listened to only while some trigger is about them.
            let wants_packets = macros.iter().any(|(_, body)| matches!(body.trigger, Trigger::Packet { .. }));
            {
                let mut state = client.state.lock().unwrap();
                state.packet_triggers = wants_packets;
            }
            match (wants_packets, listener.is_some()) {
                (true, false) => listener = Some(client.listen(host.clone())),
                (false, true) => listener = None,
                _ => client.update_capture(&*host),
            }
            if let Some(listener) = &mut listener {
                while let Some(packet) = listener.try_recv() {
                    for (config, body) in &macros {
                        if let Trigger::Packet { direction, header, contains } = &body.trigger
                            && packet.direction == *direction
                            && packet.text.split(' ').next() == Some(header.as_str())
                            && (contains.is_empty() || packet.text.contains(contains.as_str()))
                        {
                            packet_fired.insert(config.id.clone());
                        }
                    }
                }
            }

            let map_now = ctx.map().await.ok().map(|map| map.id);
            let entered = map_now.is_some() && last_map.is_some() && map_now != last_map;
            if map_now.is_some() {
                last_map = map_now;
            }

            for (config, body) in &macros {
                if client.running(&config.id) {
                    packet_fired.remove(&config.id);
                    continue;
                }
                let since_end = client.last_end(&config.id).map(|end| end.elapsed());
                let fire = match &body.trigger {
                    Trigger::Manual => false,
                    Trigger::Interval { seconds } => {
                        let every = Duration::from_secs((*seconds).into()).max(MIN_INTERVAL);
                        let armed_at =
                            armed.iter().find(|armed| armed.config.id == config.id).map_or_else(Instant::now, |armed| armed.since);
                        let since = since_end.or_else(|| fired.get(&config.id).map(Instant::elapsed)).unwrap_or_else(|| armed_at.elapsed());
                        since >= every
                    }
                    Trigger::MapEntered { map_id, .. } => entered && map_id.is_none_or(|wanted| Some(wanted) == map_now),
                    Trigger::Packet { .. } => packet_fired.remove(&config.id),
                    Trigger::Condition { checks: list, any, cooldown_seconds } => {
                        let cooled = since_end.is_none_or(|since| since >= Duration::from_secs((*cooldown_seconds).into()));
                        cooled && {
                            let expression = condition(list, *any);
                            // A macro of several characters checks them: each on its client.
                            let holds = match body.characters.len() > 1 {
                                false => evaluate(&lua, &ctx.guard, &mut checks, &expression).await,
                                true => {
                                    let members = armed
                                        .iter()
                                        .find(|armed| armed.config.id == config.id)
                                        .map(|armed| armed.members.as_slice())
                                        .unwrap_or_default();
                                    let found =
                                        PartyWatcher::of(&mut parties, &config.id, body, members, &link, &host, &client, &self.clients);
                                    match found {
                                        Ok(party) => {
                                            party.ctx.invalidate();
                                            party.ctx.guard.waited();
                                            evaluate(&party.lua, &party.ctx.guard, &mut party.checks, &expression).await
                                        }
                                        Err(e) => Err(e),
                                    }
                                }
                            };
                            match holds {
                                Ok(holds) => holds,
                                Err(e) => {
                                    let message = sandbox::describe(&e);
                                    if told.get(&config.id) != Some(&message) {
                                        told.insert(config.id.clone(), message.clone());
                                        client.log(
                                            LogLevel::Warn,
                                            String::new(),
                                            config.name.clone(),
                                            format!("Cannot check the trigger: {message}"),
                                        );
                                    }
                                    false
                                }
                            }
                        }
                    }
                };
                if !fire {
                    continue;
                }
                fired.insert(config.id.clone(), Instant::now());
                let members =
                    armed.iter().find(|armed| armed.config.id == config.id).map(|armed| armed.members.clone()).unwrap_or_default();
                match self.start(&host, &client_id, config.clone(), members, &format!("trigger: {}", describe_trigger(&body.trigger))) {
                    Ok(_) => {
                        told.remove(&config.id);
                    }
                    Err(e) => {
                        let message = format!("{e:#}");
                        if told.get(&config.id) != Some(&message) {
                            told.insert(config.id.clone(), message.clone());
                            client.log(LogLevel::Warn, String::new(), config.name.clone(), format!("The trigger fired, but: {message}"));
                        }
                    }
                }
            }
        }
    }
}

/// The Luau state the condition of an armed macro of several characters is checked in: its
/// `party` is the characters that play the macro, each on its own client. Made anew when
/// who plays them changes, or one of them connects again.
struct PartyWatcher {
    members: Vec<MacroMember>,
    links: Vec<Arc<dyn GameLink>>,
    ctx: Arc<Ctx>,
    lua: mlua::Lua,
    checks: HashMap<String, Function>,
}

impl PartyWatcher {
    /// The watcher of the macro `id` among `watchers`, for who plays it now.
    #[allow(clippy::too_many_arguments)]
    fn of<'a>(
        watchers: &'a mut HashMap<String, PartyWatcher>,
        id: &str,
        body: &MacroConfig,
        members: &[MacroMember],
        link: &Arc<dyn GameLink>,
        host: &Arc<dyn Host>,
        client: &Arc<ClientShared>,
        clients: &Clients,
    ) -> LuaResult<&'a mut PartyWatcher> {
        let mut party = Vec::new();
        for character in &body.characters {
            let key = character.key();
            let played_by = members
                .iter()
                .find(|member| member.character == key)
                .map(|member| member.client_id.clone())
                .ok_or_else(|| mlua::Error::runtime(format!("no character plays {}", character.name)))?;
            let link = host
                .link(&played_by)
                .ok_or_else(|| mlua::Error::runtime(format!("the character playing {} is not connected", character.name)))?;
            party.push((key, played_by, link));
        }
        let same_link = |a: &Arc<dyn GameLink>, b: &Arc<dyn GameLink>| std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b));
        let current = watchers.get(id).is_some_and(|watcher| {
            watcher.members == members
                && watcher.links.len() == party.len()
                && watcher.links.iter().zip(&party).all(|(known, (_, _, link))| same_link(known, link))
        });
        if !current {
            let links = party.iter().map(|(_, _, link)| link.clone()).collect();
            let ctx = Ctx::new(client.client_id.clone(), link.clone(), host.clone(), client.clone(), Vec::new(), None, Guard::new())
                .listening(clients.clone())
                .with_party(party);
            let ctx = Arc::new(ctx);
            let lua = sandbox::new_vm(ctx.guard.clone(), |lua| api::install(lua, ctx.clone()))?;
            watchers.insert(id.to_owned(), PartyWatcher { members: members.to_vec(), links, ctx, lua, checks: HashMap::new() });
        }
        watchers.get_mut(id).ok_or_else(|| mlua::Error::runtime("the trigger cannot be watched"))
    }
}

/// Whether a condition of a trigger holds now.
async fn evaluate(lua: &mlua::Lua, guard: &Guard, checks: &mut HashMap<String, Function>, expression: &str) -> LuaResult<bool> {
    let function = match checks.get(expression) {
        Some(function) => function.clone(),
        None => {
            let function = sandbox::compile(lua, &format!("return {expression}"))?;
            checks.insert(expression.to_owned(), function.clone());
            function
        }
    };
    match timeout(CHECK_TIMEOUT, guard.turns(function.call_async::<Value>(()))).await {
        Ok(value) => Ok(!matches!(value?, Value::Nil | Value::Boolean(false))),
        Err(_) => Err(mlua::Error::runtime("the condition took too long")),
    }
}

/// A trigger in a few words, for the log.
fn describe_trigger(trigger: &Trigger) -> String {
    match trigger {
        Trigger::Manual => "by hand".into(),
        Trigger::Interval { seconds } => format!("every {seconds} s"),
        Trigger::Condition { .. } => "condition".into(),
        Trigger::MapEntered { map_id: Some(id), map_name } if !map_name.is_empty() => format!("entered {map_name} ({id})"),
        Trigger::MapEntered { map_id: Some(id), .. } => format!("entered map {id}"),
        Trigger::MapEntered { map_id: None, .. } => "entered a map".into(),
        Trigger::Packet { header, .. } => format!("packet '{header}'"),
    }
}

#[cfg(test)]
mod tests;
