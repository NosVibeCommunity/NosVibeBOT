//! What the API of a running macro works with: the client it is about, a short-lived copy
//! of what the game looks like, and the run it belongs to.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use mlua::{Error as LuaError, Result as LuaResult};
use nosvibebot_configs::macros::{BotHelp, LogLevel, Permission};
use nosvibebot_game::{Bag, Entity, Map, Player, Skill};
use tokio::sync::watch;

use super::{ClientShared, Clients, dialogs::SkipSlot, host::Host, shared_of, timespace::StarterSlot};
use nosvibebot_bot::Directive;
use nosvibebot_link::{CallFailure, ErrorCode, GameLink, api, call};

/// How long a look at the game is used again before the game is asked anew. Short enough
/// to be current, long enough that a condition with several checks reads the game once.
const FRESH_FOR: Duration = Duration::from_millis(150);

/// Keeps a macro from taking the app hostage: how long it may compute without waiting, and
/// whether it was stopped.
///
/// Only the time its Lua is run counts ([`Guard::turns`]): while it waits for a call of the
/// API to come back, the clock stands still. Whether some call is under way says nothing
/// about that, since `together` runs other Lua of the macro meanwhile.
pub struct Guard {
    base: Instant,
    /// Microseconds after `base` when the macro last waited for something, moved on by the
    /// time it was not run since.
    last_wait: AtomicU64,
    /// Microseconds after `base` since when the macro is not run; [`RUNNING`] while it is.
    idle_since: AtomicU64,
    stopped: AtomicBool,
}

/// What `idle_since` is while the macro runs.
const RUNNING: u64 = u64::MAX;

impl Guard {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            base: Instant::now(),
            last_wait: AtomicU64::new(0),
            idle_since: AtomicU64::new(RUNNING),
            stopped: AtomicBool::new(false),
        })
    }

    fn now(&self) -> u64 {
        self.base.elapsed().as_micros() as u64
    }

    /// Runs Lua of the macro to its end. The time between two turns of it (it waits for the
    /// game, or for time to pass) does not count as computing.
    pub async fn turns<F: Future>(&self, future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        std::future::poll_fn(|context| {
            let idle_since = self.idle_since.swap(RUNNING, Ordering::Relaxed);
            if idle_since != RUNNING {
                self.last_wait.fetch_add(self.now().saturating_sub(idle_since), Ordering::Relaxed);
            }
            let polled = future.as_mut().poll(context);
            self.idle_since.store(self.now(), Ordering::Relaxed);
            polled
        })
        .await
    }

    /// The macro waited (for the game, or for time to pass): it gave the app a moment.
    pub fn waited(&self) {
        self.last_wait.store(self.now(), Ordering::Relaxed);
    }

    /// How long the macro has been computing without waiting.
    pub fn busy_for(&self) -> Duration {
        Duration::from_micros(self.now().saturating_sub(self.last_wait.load(Ordering::Relaxed)))
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }
}

/// One run of a macro, as its API sees it.
pub struct RunShared {
    pub run_id: String,
    pub name: String,
    /// The step each character of the macro is at; 0 before the first.
    pub steps: Vec<AtomicU32>,
    /// Where the characters of the macro meet.
    pub syncs: Syncs,
    /// What the bots of the clients it plays play while it has them: the macro's configs
    /// over the character's own. Empty if the macro chose none.
    pub bot_configs: std::collections::HashMap<String, nosvibebot_configs::bot::BotConfig>,
    /// The clients whose bots it started, which it stops when it ends.
    pub started_bots: Mutex<Vec<String>>,
    /// The clients whose bots it has, those of other characters than its own (`client()`)
    /// among them: all given back when it ends.
    pub held_bots: Mutex<HashSet<String>>,
}

/// Where the characters of a macro wait for each other: `sync(name)` returns once every
/// character that syncs on `name` (every character, for a name none of them was seen to
/// use) is there too, or has ended.
pub struct Syncs {
    state: Mutex<SyncState>,
    /// Raised whenever a meeting is complete.
    met: watch::Sender<u64>,
}

struct SyncState {
    characters: usize,
    /// The names each character syncs on.
    uses: Vec<Vec<String>>,
    /// Who is there, by name.
    waiting: HashMap<String, HashSet<usize>>,
    /// How many times everyone met, by name.
    rounds: HashMap<String, u64>,
    ended: HashSet<usize>,
}

impl SyncState {
    /// Whoever has to come to a meeting has come: they go on.
    fn complete(&mut self, name: &str) -> bool {
        let used = self.uses.iter().any(|names| names.iter().any(|known| known == name));
        let waiting = self.waiting.get(name).cloned().unwrap_or_default();
        let missing = (0..self.characters)
            .filter(|character| !self.ended.contains(character))
            .filter(|character| !used || self.uses[*character].iter().any(|known| known == name))
            .any(|character| !waiting.contains(&character));
        if missing || waiting.is_empty() {
            return false;
        }
        self.waiting.remove(name);
        *self.rounds.entry(name.to_owned()).or_default() += 1;
        true
    }
}

impl Syncs {
    pub fn new(uses: Vec<Vec<String>>) -> Self {
        let state = SyncState { characters: uses.len(), uses, waiting: HashMap::new(), rounds: HashMap::new(), ended: HashSet::new() };
        Self { state: Mutex::new(state), met: watch::channel(0).0 }
    }

    /// Waits at the meeting `name` until everyone who has to is there.
    pub async fn meet(&self, name: &str, character: usize) {
        let mut met = self.met.subscribe();
        let round = {
            let mut state = self.state.lock().unwrap();
            state.waiting.entry(name.to_owned()).or_default().insert(character);
            let round = state.rounds.get(name).copied().unwrap_or(0);
            if state.complete(name) {
                drop(state);
                self.met.send_modify(|count| *count += 1);
                return;
            }
            round
        };
        loop {
            if self.state.lock().unwrap().rounds.get(name).copied().unwrap_or(0) > round {
                return;
            }
            if met.changed().await.is_err() {
                return;
            }
        }
    }

    /// A character ended: nobody waits for it any more.
    pub fn ended(&self, character: usize) {
        let mut state = self.state.lock().unwrap();
        state.ended.insert(character);
        let names: Vec<String> = state.waiting.keys().cloned().collect();
        let mut any = false;
        for name in names {
            any |= state.complete(&name);
        }
        drop(state);
        if any {
            self.met.send_modify(|count| *count += 1);
        }
    }
}

/// How a macro ended before its last line.
#[derive(Debug)]
pub enum Exit {
    /// `stop()`: it is done.
    Stop(Option<String>),
    /// `fail()`: it could not do what it is for.
    Fail(String),
}

impl std::fmt::Display for Exit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stop(Some(message)) | Self::Fail(message) => f.write_str(message),
            Self::Stop(None) => f.write_str("stopped"),
        }
    }
}

impl std::error::Error for Exit {}

#[derive(Default)]
struct Cache {
    player: Option<(Instant, Player)>,
    map: Option<(Instant, Map)>,
    entities: Option<(Instant, Vec<Entity>)>,
    skills: Option<(Instant, Vec<Skill>)>,
    bags: Option<(Instant, Vec<Bag>)>,
}

fn fresh<T: Clone>(slot: &Option<(Instant, T)>) -> Option<T> {
    slot.as_ref().filter(|(at, _)| at.elapsed() < FRESH_FOR).map(|(_, value)| value.clone())
}

/// A character of a party, as a run of a party macro plays it: its role, its client, and
/// the way to its DLL.
pub type PartyMember = (String, String, Arc<dyn GameLink>);

pub struct Ctx {
    pub client_id: String,
    /// Which character of the macro this is, by its place among them.
    pub character: usize,
    /// Its name, written before the lines it logs, for a macro of several characters.
    pub character_name: Option<String>,
    /// What the macro has the bot do now, while it has it.
    pub directive: Mutex<Directive>,
    /// The characters of the roles of a party macro, in the order of its roles; empty for
    /// a macro of one character.
    pub party: Vec<PartyMember>,
    pub link: Arc<dyn GameLink>,
    pub host: Arc<dyn Host>,
    /// The macros of the client the run belongs to: where its log goes.
    pub client: Arc<ClientShared>,
    /// The macros of the client this is about: where its packets come from, and what is
    /// dropped and answered for it. Another one than `client` for the other characters of a
    /// party.
    pub packets: Arc<ClientShared>,
    /// The macros of every client, to find those of another character.
    clients: Option<Clients>,
    pub permissions: Vec<Permission>,
    /// The run this API belongs to; `None` for the checks of triggers.
    pub run: Option<Arc<RunShared>>,
    pub guard: Arc<Guard>,
    pub started: Instant,
    /// While the run skips the NPC dialogs of its client (`dialogs.skip()`).
    pub dialogs: SkipSlot,
    /// Answers the offer to start a time-space, once one is to be started.
    pub starter: StarterSlot,
    /// The score of the time-space the run is in (the server's `score`, which ends it), once
    /// a step saw it come and until its reward is taken.
    pub score: Mutex<Option<String>>,
    cache: Mutex<Cache>,
}

impl Ctx {
    pub fn new(
        client_id: String,
        link: Arc<dyn GameLink>,
        host: Arc<dyn Host>,
        client: Arc<ClientShared>,
        permissions: Vec<Permission>,
        run: Option<Arc<RunShared>>,
        guard: Arc<Guard>,
    ) -> Self {
        Self {
            client_id,
            character: 0,
            character_name: None,
            directive: Mutex::default(),
            party: Vec::new(),
            link,
            host,
            packets: client.clone(),
            clients: None,
            client,
            permissions,
            run,
            guard,
            started: Instant::now(),
            dialogs: Mutex::default(),
            starter: Mutex::default(),
            score: Mutex::default(),
            cache: Mutex::default(),
        }
    }

    /// The same, as a character of a macro (by its place, with its name if there are
    /// several) whose bot helps with `help`.
    pub fn playing(mut self, character: usize, name: Option<String>, help: BotHelp) -> Self {
        self.character = character;
        self.character_name = name;
        self.directive = Mutex::new(Directive::help(help));
        self
    }

    /// The same, playing the characters of a party.
    pub fn with_party(mut self, party: Vec<PartyMember>) -> Self {
        self.party = party;
        self
    }

    /// The same, listening to the packets of the client it is about, which is one of
    /// `clients`.
    pub fn listening(mut self, clients: Clients) -> Self {
        self.packets = shared_of(&clients, &self.client_id);
        self.clients = Some(clients);
        self
    }

    /// The same, about another client: for the macros that control other characters.
    pub fn for_client(&self, client_id: String, link: Arc<dyn GameLink>) -> Self {
        let other = Self::new(
            client_id,
            link,
            self.host.clone(),
            self.client.clone(),
            self.permissions.clone(),
            self.run.clone(),
            self.guard.clone(),
        );
        match &self.clients {
            Some(clients) => other.listening(clients.clone()),
            None => other,
        }
    }

    pub fn require(&self, permission: Permission) -> LuaResult<()> {
        match self.permissions.contains(&permission) {
            true => Ok(()),
            false => Err(LuaError::runtime(format!(
                "this macro may not do that: only a macro that is seen to use '{}' may (call the function by its name, such as packets.send(...))",
                permission.as_str()
            ))),
        }
    }

    pub fn log(&self, level: LogLevel, text: String) {
        let (run_id, name) = match &self.run {
            Some(run) => (run.run_id.clone(), run.name.clone()),
            None => (String::new(), "Triggers".into()),
        };
        let text = match &self.character_name {
            Some(character) => format!("[{character}] {text}"),
            None => text,
        };
        self.client.log(level, run_id, name, text);
    }

    /// Calls the DLL for something to read. The game not having it at the moment (no
    /// character in the game, for one) is an error, which ends the macro.
    pub async fn read<M: api::Method>(&self, params: M::Params) -> LuaResult<M::Output> {
        let result = call::<M>(&*self.link, params).await;
        self.guard.waited();
        result.map_err(|failure| match failure {
            CallFailure::Rejected(error) if error.code == ErrorCode::Unavailable => {
                LuaError::runtime(format!("the game cannot tell right now: {}", error.message))
            }
            failure => LuaError::runtime(failure.to_string()),
        })
    }

    /// Calls the DLL for something to do. `None` if the game could not do it right now,
    /// which a macro is told as `false`; a broken session is an error.
    pub async fn act<M: api::Method>(&self, params: M::Params) -> LuaResult<Option<M::Output>> {
        let result = call::<M>(&*self.link, params).await;
        self.guard.waited();
        self.invalidate();
        match result {
            Ok(output) => Ok(Some(output)),
            Err(CallFailure::Rejected(error)) if error.code == ErrorCode::Unavailable => Ok(None),
            Err(CallFailure::TimedOut) => Ok(None),
            Err(failure) => Err(LuaError::runtime(failure.to_string())),
        }
    }

    /// Forgets what was seen of the game: after an order, it is about to change.
    pub fn invalidate(&self) {
        *self.cache.lock().unwrap() = Cache::default();
    }

    pub async fn player(&self) -> LuaResult<Player> {
        if let Some(player) = fresh(&self.cache.lock().unwrap().player) {
            return Ok(player);
        }
        let player = self.read::<api::player::Get>(()).await.map_err(|_| no_character())?;
        self.cache.lock().unwrap().player = Some((Instant::now(), player.clone()));
        Ok(player)
    }

    pub async fn map(&self) -> LuaResult<Map> {
        if let Some(map) = fresh(&self.cache.lock().unwrap().map) {
            return Ok(map);
        }
        let map = self.read::<api::map::Get>(()).await.map_err(|_| no_character())?;
        self.cache.lock().unwrap().map = Some((Instant::now(), map.clone()));
        Ok(map)
    }

    /// Everything on the map: players (the character among them), monsters, NPCs, items.
    pub async fn entities(&self) -> LuaResult<Vec<Entity>> {
        if let Some(entities) = fresh(&self.cache.lock().unwrap().entities) {
            return Ok(entities);
        }
        let entities = self.read::<api::entities::List>(api::entities::ListParams::default()).await?;
        self.cache.lock().unwrap().entities = Some((Instant::now(), entities.clone()));
        Ok(entities)
    }

    pub async fn skills(&self) -> LuaResult<Vec<Skill>> {
        if let Some(skills) = fresh(&self.cache.lock().unwrap().skills) {
            return Ok(skills);
        }
        let skills = self.read::<api::skills::List>(()).await?;
        self.cache.lock().unwrap().skills = Some((Instant::now(), skills.clone()));
        Ok(skills)
    }

    pub async fn bags(&self) -> LuaResult<Vec<Bag>> {
        if let Some(bags) = fresh(&self.cache.lock().unwrap().bags) {
            return Ok(bags);
        }
        let bags = self.read::<api::inventory::Get>(()).await?;
        self.cache.lock().unwrap().bags = Some((Instant::now(), bags.clone()));
        Ok(bags)
    }

    /// Waits a while, which also lets the app do other things.
    pub async fn sleep(&self, duration: Duration) {
        tokio::time::sleep(duration).await;
        self.guard.waited();
    }

    /// Has the bot of this client do what the macro says, until the macro ends (or lets go):
    /// with the configs the macro chose, and started if it was not running and has
    /// something to do.
    pub fn take_bot(&self) -> LuaResult<()> {
        let Some(run) = &self.run else { return Err(LuaError::runtime("only a running macro can direct the bot")) };
        self.host.hold_bot(&self.client_id, &run.run_id, &run.name);
        run.held_bots.lock().unwrap().insert(self.client_id.clone());
        if let Some(config) = run.bot_configs.get(&self.client_id) {
            self.host.override_bot(&self.client_id, Some(config.clone()));
        }
        let directive = *self.directive.lock().unwrap();
        self.host.direct_bot(&self.client_id, directive);
        let busy = directive.help.any() || directive.fight.is_some();
        if busy && !self.host.bot_status(&self.client_id).running {
            self.host.start_bot(&self.client_id).map_err(|e| LuaError::runtime(format!("the bot cannot start: {e:#}")))?;
            run.started_bots.lock().unwrap().push(self.client_id.clone());
        }
        Ok(())
    }

    /// Has the bot do something else, and takes it if the macro did not have it.
    pub fn direct(&self, change: impl FnOnce(&mut Directive)) -> LuaResult<()> {
        change(&mut self.directive.lock().unwrap());
        self.take_bot()
    }

    pub fn holder(&self) -> String {
        self.run.as_ref().map(|run| run.run_id.clone()).unwrap_or_default()
    }
}

fn no_character() -> LuaError {
    LuaError::runtime("no character is in the game")
}
