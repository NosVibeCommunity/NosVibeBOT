//! Ties the pieces together: tracks the game clients on this machine, carries out what is
//! asked of them, and tells whoever subscribed what changes.

mod bots;
mod community;
mod game;
mod gamefiles;
mod host;
mod injection;
mod layout_editor;
mod library;
mod names;
mod official;
mod plugins;
mod subscriptions;
mod updates;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use nosvibebot_bot::Bots;
use nosvibebot_clients::{
    GameClient,
    layouts::{Layouts, Resolved},
};
use nosvibebot_configs::library::Library;
use nosvibebot_game::{ClientInfo, ClientStatus, GameState, Integrity, packets::PacketRule};
use nosvibebot_link::{Owner, Session, SessionEvent, SessionHub};
use nosvibebot_macros::Macros;
use nosvibebot_plugin_api::Registered;
use tokio::{
    sync::{broadcast, mpsc::UnboundedReceiver},
    time::{MissedTickBehavior, interval},
};

use plugins::Plugins;
use subscriptions::Interests;
pub use subscriptions::{Interest, Subscription, Wanted};
pub use updates::install_downloaded;

use crate::{
    config::Settings,
    images::Images,
    log::Log,
    tools::{ToolBook, ToolHub},
    views::{ClientPing, Update},
};

pub(super) const SCAN_INTERVAL: Duration = Duration::from_secs(2);
/// How long a freshly loaded DLL gets to connect back before the injection counts as failed.
pub(super) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How many announcements wait for a subscription that is busy, before the oldest are dropped.
pub(super) const BACKLOG: usize = 4096;
/// How often it is announced what the macros are doing, at most.
pub(super) const MACRO_REPORT_INTERVAL: Duration = Duration::from_millis(250);

pub struct Runtime {
    sessions: Arc<SessionHub>,
    /// What the DLL and the outside reader need to know about each version of the game.
    pub layouts: Arc<Layouts>,
    images: Arc<Images>,
    bots: Bots,
    /// The macros of the clients: their runs, their triggers and their logs.
    macros: Arc<Macros>,
    /// Where NosVibeBOT keeps what it knows: its data directory.
    data: PathBuf,
    /// What the player set for this NosVibeBOT.
    settings: Mutex<Settings>,
    /// The plugins compiled into NosVibeBOT, and what each is doing.
    plugins: Plugins,
    /// The tools connected to the tool API, and what they subscribed to.
    pub(crate) tools: ToolHub,
    /// The tools the player allowed, and those that ask to be.
    pub(crate) tool_book: ToolBook,
    /// What happens, for the subscriptions (see [`Runtime::subscribe`]).
    events: broadcast::Sender<Arc<Event>>,
    /// How many events were announced so far (see [`Event::number`]).
    announced: AtomicU64,
    /// Whose packets and maps the subscriptions want.
    interests: Mutex<Interests>,
    /// Held while the sessions are told what the subscriptions want, so that they are
    /// told one change at a time, in order.
    interest_sync: tokio::sync::Mutex<()>,
    /// Held while a client is told what to drop for the player (see `Runtime::follow_packets`). Holds what each client
    /// was last told for a loadout.
    packet_sync: tokio::sync::Mutex<HashMap<String, LoadoutRules>>,
    /// The configs of the player and what their characters play.
    pub library: Arc<Library>,
    /// The files of the official game client, from Gameforge's patchlist; none while not known.
    official: Mutex<Option<nosvibebot_clients::official::Official>>,
    /// How many are on NosVibeBOT's Discord server, as last asked.
    discord: Mutex<community::Counted>,
    /// What the updater knows and does.
    updates: updates::Updates,
    state: Mutex<State>,
}

#[derive(Default)]
pub(super) struct State {
    clients: Vec<GameClient>,
    /// Whether each client is the official game client, by client id.
    integrity: HashMap<String, Integrity>,
    /// Injection attempts by client id; absent for clients that were never injected.
    injections: HashMap<String, Injection>,
    /// What clients without a DLL session are up to, read from the outside; by client id.
    peeked: HashMap<String, GameState>,
    /// The version of the game each client runs and its layout; by client id.
    layouts: HashMap<String, Resolved>,
    /// The client list as it was last announced.
    published: Vec<ClientInfo>,
}

pub(super) enum Injection {
    Running,
    Failed(String),
}

impl Runtime {
    /// A runtime that keeps what it knows in `data`, with these plugins compiled in.
    pub fn new(
        sessions: Arc<SessionHub>,
        layouts: Arc<Layouts>,
        library: Arc<Library>,
        data: PathBuf,
        log: Arc<Log>,
        plugins: Vec<Registered>,
    ) -> Self {
        Self {
            sessions,
            layouts,
            images: Arc::default(),
            bots: Bots::new(library.clone()),
            library,
            macros: Arc::default(),
            settings: Mutex::new(Settings::load(&data)),
            official: Mutex::new(official::load(&data)),
            discord: Mutex::default(),
            updates: updates::Updates::default(),
            plugins: Plugins::new(plugins, log),
            tools: ToolHub::default(),
            tool_book: ToolBook::open(&data),
            events: broadcast::Sender::new(BACKLOG),
            announced: AtomicU64::new(0),
            interests: Mutex::default(),
            interest_sync: tokio::sync::Mutex::default(),
            packet_sync: tokio::sync::Mutex::default(),
            state: Mutex::default(),
            data,
        }
    }

    /// Keeps the client list fresh: rescans periodically and whenever a session changes.
    /// In between, passes on the `events` of the sessions.
    pub(crate) async fn run(self: Arc<Self>, mut events: UnboundedReceiver<(u32, SessionEvent)>) {
        let mut tick = interval(SCAN_INTERVAL);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                _ = self.sessions.changed() => {}
                Some((pid, event)) = events.recv() => {
                    self.forward(pid, event);
                    continue;
                }
            }
            let sessions = self.sessions.clone();
            let layouts = self.layouts.clone();
            let official = self.official.lock().unwrap().clone();
            let scan = move || {
                let clients = nosvibebot_clients::scan()?;
                // Only the official game client is read from here: another may guard its memory.
                let integrity: HashMap<String, Integrity> = clients
                    .iter()
                    .map(|client| {
                        let checked = match (&official, client.executable()) {
                            (Some(official), Ok(executable)) => official.check(&executable),
                            _ => Integrity::Unchecked,
                        };
                        (client.id(), checked)
                    })
                    .collect();
                let resolved: HashMap<String, Resolved> = clients
                    .iter()
                    .map(|client| {
                        let resolved = client.executable().map(|path| layouts.for_executable(&path)).unwrap_or_default();
                        (client.id(), resolved)
                    })
                    .collect();
                // A connected client reports through its DLL; the others are read from here,
                // once there is a layout for them.
                let peeked: HashMap<String, GameState> = clients
                    .iter()
                    .filter(|client| sessions.get(client.pid).is_none())
                    .filter(|client| integrity.get(&client.id()) == Some(&Integrity::Official))
                    .filter_map(|client| {
                        let layout = resolved.get(&client.id())?.layout.as_ref()?;
                        Some((client.id(), client.peek(layout.text())?))
                    })
                    .collect();
                anyhow::Ok((clients, integrity, peeked, resolved))
            };
            match tokio::task::spawn_blocking(scan).await {
                Ok(Ok((clients, integrity, peeked, resolved))) => {
                    let mut state = self.state.lock().unwrap();
                    state.injections.retain(|id, _| clients.iter().any(|client| client.id() == *id));
                    self.bots.retain(|id| clients.iter().any(|client| client.id() == id));
                    self.macros.retain(|id| clients.iter().any(|client| client.id() == id));
                    state.clients = clients;
                    state.integrity = integrity;
                    state.peeked = peeked;
                    state.layouts = resolved;
                    self.publish(&mut state);
                    drop(state);
                    // A client that connected since is captured and watched for those who subscribed.
                    self.sync_interest();
                    // The plugins run for the characters that are in the game now.
                    self.attach_plugins();
                }
                Ok(Err(e)) => tracing::warn!("client scan failed: {e:#}"),
                Err(e) => tracing::warn!("client scan panicked: {e}"),
            }
        }
    }

    /// Asks the DLL of a client whether it is there.
    pub async fn ping_client(&self, client_id: &str) -> Result<ClientPing> {
        let pong = self.session(client_id)?.ping().await?;
        Ok(ClientPing { pipe_micros: pong.rtt.as_micros() as u64, uptime_ms: pong.uptime.as_millis() as u64 })
    }

    /// The game clients on this machine.
    pub fn clients(&self) -> Vec<ClientInfo> {
        let state = self.state.lock().unwrap();
        state.clients.iter().map(|client| self.describe(&state, client)).collect()
    }

    /// The DLL session of a client.
    pub(crate) fn session(&self, client_id: &str) -> Result<Arc<Session>> {
        let pid = find(&self.state.lock().unwrap(), client_id)?.pid;
        self.sessions.get(pid).context("this client is not connected")
    }

    /// Runs `work` with the session of a client on a task of its own, for what nobody waits
    /// for. A failure is said in the log; either way the client list is announced again if
    /// the work changed it.
    pub(super) fn spawn_for_client<F, Fut>(self: &Arc<Self>, client_id: String, work: F)
    where
        F: FnOnce(Arc<Session>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<()>> + Send,
    {
        let runtime = self.clone();
        tokio::spawn(async move {
            let result = match runtime.session(&client_id) {
                Ok(session) => work(session).await,
                Err(e) => Err(e),
            };
            if let Err(e) = result {
                tracing::warn!("game client {client_id}: {e:#}");
            }
            runtime.publish(&mut runtime.state.lock().unwrap());
        });
    }

    /// Passes on what a session reports: to the tools, to the macros and to the subscriptions.
    pub(super) fn forward(&self, pid: u32, event: SessionEvent) {
        let client_id = self.state.lock().unwrap().clients.iter().find(|c| c.pid == pid).map(GameClient::id);
        let Some(client_id) = client_id else { return };
        match event {
            SessionEvent::Packets { packets, dropped } => {
                self.tools.packets(&client_id, &packets);
                self.macros.packets(&client_id, &packets);
                self.announce(Some(&client_id), Update::Packets { packets, dropped });
            }
            SessionEvent::Entities(entities) => {
                self.tools.entities(&client_id, &entities);
                self.announce(Some(&client_id), Update::Entities { entities });
            }
            SessionEvent::EntityChanges(changes) => {
                self.tools.entity_changes(&client_id, &changes);
                self.announce(Some(&client_id), Update::EntityChanges { changes });
            }
        }
    }

    /// Announces the client list if it changed since the last time.
    pub(super) fn publish(&self, state: &mut State) {
        let clients: Vec<ClientInfo> = state.clients.iter().map(|client| self.describe(state, client)).collect();
        if clients != state.published {
            self.tools.clients(&clients);
            state.published = clients.clone();
            self.announce(None, Update::Clients { clients });
        }
    }

    pub(super) fn describe(&self, state: &State, client: &GameClient) -> ClientInfo {
        let id = client.id();
        let session = self.sessions.get(client.pid);
        let (status, error) = match (&session, state.injections.get(&id)) {
            (Some(_), _) => (ClientStatus::Connected, None),
            (None, Some(Injection::Running)) => (ClientStatus::Injecting, None),
            (None, Some(Injection::Failed(error))) => (ClientStatus::Ready, Some(error.clone())),
            (None, None) => (ClientStatus::Ready, None),
        };
        let game = match &session {
            Some(session) => session.game(),
            None => state.peeked.get(&id).cloned().map(|game| self.hide_name(game)),
        };
        let blocked_packets = session.as_deref().map(players_blocked).unwrap_or_default();
        let bot_running = self.bots.is_running(&id);
        let problem = session.as_ref().and_then(|session| session.layout_problem());
        let layout = state.layouts.get(&id).cloned().unwrap_or_default().describe(problem);
        let integrity = state.integrity.get(&id).copied().unwrap_or_default();
        ClientInfo {
            id,
            pid: client.pid,
            title: client.title.clone(),
            status,
            error,
            game,
            bot_running,
            blocked_packets,
            layout,
            integrity,
        }
    }

    /// Tells the subscriptions something: about one client, or about all of NosVibeBOT.
    /// What it says must already be so, for whoever reads how things are instead.
    pub(super) fn announce(&self, client_id: Option<&str>, update: Update) {
        let number = self.announced.fetch_add(1, Ordering::SeqCst) + 1;
        // Nobody listens while nothing is subscribed, and nothing is kept for later: a
        // subscription is sent how things are when it starts.
        let _ = self.events.send(Arc::new(Event { number, client_id: client_id.map(str::to_owned), update }));
    }

    /// The number of the last event that was announced.
    pub(super) fn last_announced(&self) -> u64 {
        self.announced.load(Ordering::SeqCst)
    }
}

/// Something that happened, as the subscriptions hear of it.
pub(super) struct Event {
    /// Which event it is, counted from the first. A subscription that read how things are
    /// has no use for the events numbered before it read: what they say is older.
    pub(super) number: u64,
    /// The client it is about; none for what is about all of NosVibeBOT.
    pub(super) client_id: Option<String>,
    pub(super) update: Update,
}

/// What a client was last told to drop for a loadout: in which session, for which
/// character, and by which rules.
pub(super) struct LoadoutRules {
    pub(super) session: Weak<Session>,
    /// The character whose loadout it was; None if no character was ever in the game on the client.
    pub(super) character_id: Option<u32>,
    pub(super) rules: Vec<PacketRule>,
}

/// Owns the packets a client drops because the loadout of its character says so.
pub(super) const LOADOUT: Owner = Owner::new("loadout");

/// The packets a client drops for the player, each rule once: what was said by hand (a
/// tool), and what the packets config of the character says.
pub(crate) fn players_blocked(session: &Session) -> Vec<PacketRule> {
    let mut rules = session.blocked_packets(&Owner::PLAYER);
    for rule in session.blocked_packets(&LOADOUT) {
        if !rules.contains(&rule) {
            rules.push(rule);
        }
    }
    rules
}

pub(super) async fn block_packets(session: Arc<Session>, owner: &Owner, rules: Vec<PacketRule>) -> Result<()> {
    check_rules(&rules)?;
    Ok(session.block_packets(owner, rules).await?)
}

/// Fails if a rule names something that is not the header of a packet.
pub(super) fn check_rules(rules: &[PacketRule]) -> Result<()> {
    for rule in rules {
        ensure!(is_header(&rule.header), "'{}' is not a packet header: it must be one word", rule.header);
    }
    Ok(())
}

/// Id of the character a client is logged in with: what its bot config is kept under.
pub(super) fn character_of(session: &Session) -> Result<u32> {
    Ok(session.game().context("no character is in the game")?.player.id)
}

/// A packet's header is its first word.
pub(super) fn is_header(header: &str) -> bool {
    !header.is_empty() && !header.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// Why a client has no layout yet.
pub(super) fn missing_layout(resolved: Option<&Resolved>) -> String {
    match resolved.and_then(|resolved| resolved.game_version.as_deref()) {
        None => "cannot read the version of this game client".into(),
        Some(version) => format!("no layout for game version {version}: put one into the layouts folder (Settings shows where it is)"),
    }
}

pub(super) fn find(state: &State, client_id: &str) -> Result<GameClient> {
    state.clients.iter().find(|client| client.id() == client_id).cloned().context("this client is no longer running")
}
