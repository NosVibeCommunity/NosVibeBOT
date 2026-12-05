//! One injected DLL: a task that owns the pipe connection, and the handle used to talk to it.
//!
//! Everything that is specific to a single game client belongs here, so that sessions stay
//! fully independent of each other.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    fmt,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use futures_util::StreamExt;
use nosvibebot_game::{
    Entity, EntityChanges, GameState,
    packets::{PacketDirection, PacketRule},
};
use serde_json::Value;
use tokio::{
    net::windows::named_pipe::NamedPipeServer,
    sync::{mpsc, oneshot},
    time::{MissedTickBehavior, interval, timeout},
};

use super::{
    SessionEvent, SessionHub,
    api::{self, Method, packets::ConfigureParams},
    wire::{self, CallError, Connection, ErrorCode, PROTOCOL_VERSION, PacketBatch, RuntimeMessage, SessionMessage, Stall},
};

const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_QUEUE: usize = 32;
/// How often the game state of a client is refreshed.
const GAME_POLL_INTERVAL: Duration = Duration::from_secs(1);
/// How often a watched map is looked at; what changed in between is reported in one go.
const ENTITY_WATCH_INTERVAL: Duration = Duration::from_millis(200);
/// Loading a layout scans the whole game executable.
const LAYOUT_LOAD_TIMEOUT: Duration = Duration::from_secs(60);
/// How often a session without a working layout looks for one, besides when one arrives.
const LAYOUT_RETRY_INTERVAL: Duration = Duration::from_secs(5);
/// How long a session waits before it tells its DLL the names again, after it could not.
/// (Soon: until then, the packets a client gets name everyone as they are.)
const NAMES_RETRY_INTERVAL: Duration = Duration::from_secs(1);
/// After this many failed tries in a row, the log says that a client keeps the real names.
const NAMES_WARN_AFTER: u32 = 20;
/// A diagnostic line about the same method is logged at most this often; the ones in
/// between are counted.
const LOG_REPEAT_AFTER: Duration = Duration::from_secs(10);
/// How long a call that got no answer is remembered, to log when its answer comes late.
const LATE_ANSWER_KEPT: Duration = Duration::from_secs(120);

type Reply = oneshot::Sender<Result<Value, CallError>>;

struct Request {
    method: &'static str,
    params: Value,
    reply: Reply,
}

/// Why a call to the DLL did not produce a result.
#[derive(Debug)]
pub enum CallFailure {
    /// The DLL answered with an error.
    Rejected(CallError),
    /// The session ended before the answer arrived.
    Closed,
    TimedOut,
    /// The two sides disagree on the shape of the data.
    Malformed(serde_json::Error),
}

impl fmt::Display for CallFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rejected(error) => f.write_str(&error.message),
            Self::Closed => f.write_str("the DLL session was closed"),
            Self::TimedOut => f.write_str("the DLL did not answer in time"),
            Self::Malformed(e) => write!(f, "the DLL sent data this NosVibeBOT does not understand: {e}"),
        }
    }
}

impl std::error::Error for CallFailure {}

/// Handle to a live DLL session. Cheap to share; calls may be issued concurrently.
pub struct Session {
    pid: u32,
    version: String,
    requests: mpsc::Sender<Request>,
    /// Last known game state, refreshed by the session's own task.
    game: Mutex<Option<GameState>>,
    packets: PacketControl,
    entity_watch: Mutex<EntityWatch>,
    layout: Mutex<LayoutState>,
    /// How the pipe to the DLL is doing; for the log when a call gets no answer.
    link: Mutex<Link>,
    timeout_log: Mutex<Throttle>,
}

/// How the pipe to the DLL is doing, as the task that owns it last saw it.
struct Link {
    /// When the DLL last sent anything.
    last_frame: Instant,
    /// Since when a call has been waiting to be written to the pipe; `None` while none is.
    sending_since: Option<Instant>,
    /// Calls sent to the DLL that it has not answered yet.
    in_flight: usize,
}

/// Keeps a repeated diagnostic line from flooding the console.
#[derive(Default)]
struct Throttle(HashMap<&'static str, (Instant, u32)>);

impl Throttle {
    /// Whether a line about `key` may be logged now; if so, how many were held back since
    /// the last one.
    fn allow(&mut self, key: &'static str) -> Option<u32> {
        let now = Instant::now();
        match self.0.get_mut(key) {
            Some((last, held_back)) if now.duration_since(*last) < LOG_REPEAT_AFTER => {
                *held_back += 1;
                None
            }
            Some((last, held_back)) => {
                *last = now;
                Some(std::mem::take(held_back))
            }
            None => {
                self.0.insert(key, (now, 0));
                Some(0)
            }
        }
    }
}

/// ` (N more like it since the last one)`, or nothing.
fn held_back(count: u32) -> String {
    if count == 0 { String::new() } else { format!(" ({count} more like it since the last one)") }
}

/// The layout the DLL was given.
#[derive(Default)]
struct LayoutState {
    /// Hash of the layout last handed to the DLL (see [`crate::Layout`]), whatever it said.
    sent: Option<u64>,
    /// What went wrong with the last layout, or why the DLL kept the one it had.
    problem: Option<String>,
}

/// Who wants something of a session: its packets captured, its map watched, some of its
/// packets dropped. Each owner says what it wants for itself, and the session does what
/// all of them together want: so nobody has to know who else is there.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Owner(Cow<'static, str>);

impl Owner {
    /// The player, whose rules for dropping packets are the ones shown to them.
    pub const PLAYER: Self = Self(Cow::Borrowed("player"));

    pub const fn new(name: &'static str) -> Self {
        Self(Cow::Borrowed(name))
    }

    pub fn named(name: impl Into<String>) -> Self {
        Self(Cow::Owned(name.into()))
    }
}

/// Who follows what stands on the client's map.
#[derive(Default)]
struct EntityWatch {
    owners: HashSet<Owner>,
    /// The next report must be the whole map, not what changed on it.
    report_all: bool,
}

/// What this app wants the DLL to do with the game's packets, and what the DLL was told.
#[derive(Default)]
struct PacketControl {
    wanted: Mutex<PacketWishes>,
    /// The settings the DLL last accepted; none when it is not known what it does, after
    /// a call it did not answer. Held while it is being told new ones, so that concurrent
    /// changes reach it one at a time, in order.
    applied: tokio::sync::Mutex<Option<ConfigureParams>>,
}

#[derive(Default)]
struct PacketWishes {
    /// Who the packets are captured for.
    capture: HashSet<Owner>,
    /// What each owner has dropped, in the order they first said so.
    blocked: Vec<(Owner, Vec<PacketRule>)>,
}

impl PacketWishes {
    /// Every rule the DLL is to drop packets by, each once.
    fn all_blocked(&self) -> Vec<PacketRule> {
        let mut all: Vec<PacketRule> = Vec::new();
        for rule in self.blocked.iter().flat_map(|(_, rules)| rules) {
            if !all.contains(rule) {
                all.push(rule.clone());
            }
        }
        all
    }

    /// Replaces the rules of an owner; answers with the ones it had.
    fn set_blocked(&mut self, owner: &Owner, rules: Vec<PacketRule>) -> Vec<PacketRule> {
        let previous = match self.blocked.iter_mut().find(|(known, _)| known == owner) {
            Some((_, known)) => std::mem::replace(known, rules),
            None => {
                self.blocked.push((owner.clone(), rules));
                Vec::new()
            }
        };
        self.blocked.retain(|(_, rules)| !rules.is_empty());
        previous
    }
}

/// Puts the rules owners had back when it is dropped, unless told that the new ones stay.
struct UndoBlock<'a> {
    control: &'a PacketControl,
    previous: Vec<(Owner, Vec<PacketRule>)>,
}

impl Drop for UndoBlock<'_> {
    fn drop(&mut self) {
        let mut wishes = self.control.wanted.lock().unwrap();
        for (owner, previous) in self.previous.drain(..) {
            wishes.set_blocked(&owner, previous);
        }
    }
}

pub struct Pong {
    /// Round trip over the pipe.
    pub rtt: Duration,
    /// How long the DLL has been running inside the game process.
    pub uptime: Duration,
}

impl Session {
    /// Process id of the game client, as reported by the kernel (not by the DLL).
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Version of the DLL on the other end.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// What went wrong with the layout this client was given, if anything.
    pub fn layout_problem(&self) -> Option<String> {
        self.layout.lock().unwrap().problem.clone()
    }

    /// The character and map, as of the last refresh; `None` while no character is in the game.
    pub fn game(&self) -> Option<GameState> {
        self.game.lock().unwrap().clone()
    }

    /// Calls a method of the DLL (see [`api`]) and waits for its result.
    pub async fn call<M: Method>(&self, params: M::Params) -> Result<M::Output, CallFailure> {
        let params = serde_json::to_value(params).map_err(CallFailure::Malformed)?;
        let result = self.call_raw(M::NAME, params).await?;
        serde_json::from_value(result).map_err(CallFailure::Malformed)
    }

    /// Calls a method of the DLL by its name, with params and result as plain JSON. For the
    /// tool API, which hands both through as they are; the app itself uses [`Self::call`].
    pub async fn call_raw(&self, method: &'static str, params: Value) -> Result<Value, CallFailure> {
        self.call_raw_within(method, params, REQUEST_TIMEOUT).await
    }

    async fn call_raw_within(&self, method: &'static str, params: Value, limit: Duration) -> Result<Value, CallFailure> {
        let (reply, response) = oneshot::channel();
        self.requests.send(Request { method, params, reply }).await.map_err(|_| CallFailure::Closed)?;
        match timeout(limit, response).await {
            Ok(Ok(Ok(result))) => Ok(result),
            Ok(Ok(Err(error))) => Err(CallFailure::Rejected(error)),
            Ok(Err(_)) => Err(CallFailure::Closed),
            Err(_) => {
                self.log_timeout(method, limit);
                Err(CallFailure::TimedOut)
            }
        }
    }

    /// Logs a call that got no answer in time, with what might explain it.
    fn log_timeout(&self, method: &'static str, limit: Duration) {
        let Some(count) = self.timeout_log.lock().unwrap().allow(method) else { return };
        let (silent, in_flight, blocked) = {
            let link = self.link.lock().unwrap();
            (link.last_frame.elapsed(), link.in_flight, link.sending_since.map(|since| since.elapsed()))
        };
        let blocked = match blocked {
            Some(blocked) if blocked >= Duration::from_secs(1) => {
                format!("; a call has been waiting {:.1} s to be written to the pipe", blocked.as_secs_f64())
            }
            _ => String::new(),
        };
        tracing::warn!(
            "game client {}: no answer to {method} within {:.0} s; the DLL last sent something {:.1} s ago, \
             {in_flight} calls await an answer{blocked}{}",
            self.pid,
            limit.as_secs_f64(),
            silent.as_secs_f64(),
            held_back(count),
        );
    }

    pub async fn ping(&self) -> Result<Pong, CallFailure> {
        let started = Instant::now();
        let pong = self.call::<api::client::Ping>(()).await?;
        Ok(Pong { rtt: started.elapsed(), uptime: Duration::from_millis(pong.uptime_ms) })
    }

    /// Everything that stands on the player's map right now; empty while no map is loaded.
    pub async fn entities(&self) -> Result<Vec<Entity>, CallFailure> {
        self.call::<api::entities::List>(api::entities::ListParams::default()).await
    }

    /// Starts or stops reporting what stands on the player's map for an owner: all of it
    /// first ([`SessionEvent::Entities`]), then what changes. The map is watched while any
    /// owner wants it. A new owner makes the next report a whole one, so that it gets everything.
    pub fn watch_entities(&self, owner: &Owner, wanted: bool) {
        let mut watch = self.entity_watch.lock().unwrap();
        if !wanted {
            watch.owners.remove(owner);
        } else if watch.owners.insert(owner.clone()) {
            watch.report_all = true;
        }
    }

    /// Makes the next report of the map, if it is watched, a whole one.
    pub fn report_all_entities(&self) {
        self.entity_watch.lock().unwrap().report_all = true;
    }

    /// Starts or stops capturing the game's packets for an owner. They are captured while
    /// any owner wants them. Asking again for what is already wanted is how a call the DLL
    /// did not answer is tried again: the DLL is told whenever it does not do what is wanted.
    pub async fn capture_packets(&self, owner: &Owner, wanted: bool) -> Result<(), CallFailure> {
        {
            let mut wishes = self.packets.wanted.lock().unwrap();
            if wanted {
                wishes.capture.insert(owner.clone());
            } else {
                wishes.capture.remove(owner);
            }
        }
        self.apply_packet_wishes().await
    }

    /// Replaces the rules by which an owner has the game's packets dropped; the game drops
    /// what any owner says. They stay as they were if the DLL does not accept the new ones.
    pub async fn block_packets(&self, owner: &Owner, rules: Vec<PacketRule>) -> Result<(), CallFailure> {
        self.block_packets_of(vec![(owner.clone(), rules)]).await
    }

    /// Like [`Self::block_packets`], for several owners as one change: the DLL takes all
    /// of it, or the rules of every one of them stay as they were.
    pub async fn block_packets_of(&self, changes: Vec<(Owner, Vec<PacketRule>)>) -> Result<(), CallFailure> {
        // One change at a time, from the wish to the DLL's answer: a change that fails
        // must not take back what another made meanwhile.
        let mut applied = self.packets.applied.lock().await;
        let previous = {
            let mut wishes = self.packets.wanted.lock().unwrap();
            changes.into_iter().map(|(owner, rules)| (owner.clone(), wishes.set_blocked(&owner, rules))).collect()
        };
        // Put back unless the DLL took the new ones: also when whoever asked no longer
        // waits for its answer. The DLL is then told again with the next thing wanted.
        let mut undo = UndoBlock { control: &self.packets, previous };
        let result = self.tell_packet_wishes(&mut applied).await;
        if result.is_ok() {
            undo.previous.clear();
        }
        result
    }

    /// Takes back everything an owner wanted of the packets: what it had dropped passes
    /// again, and nothing is captured for it. Unlike [`Self::block_packets`], this is not
    /// undone when the DLL does not answer: the owner is gone, and the DLL is told again
    /// with the next thing that is wanted of the packets.
    pub async fn release_packets(&self, owner: &Owner) -> Result<(), CallFailure> {
        let mut applied = self.packets.applied.lock().await;
        {
            let mut wishes = self.packets.wanted.lock().unwrap();
            wishes.set_blocked(owner, Vec::new());
            wishes.capture.remove(owner);
        }
        self.tell_packet_wishes(&mut applied).await
    }

    /// The rules by which an owner has the game's packets dropped right now.
    pub fn blocked_packets(&self, owner: &Owner) -> Vec<PacketRule> {
        let wishes = self.packets.wanted.lock().unwrap();
        wishes.blocked.iter().find(|(known, _)| known == owner).map(|(_, rules)| rules.clone()).unwrap_or_default()
    }

    /// Adds a packet to the game's traffic: `Sent` goes to the server as if the game had
    /// built it, `Received` is handled by the game as if the server had sent it.
    pub async fn inject_packet(&self, direction: PacketDirection, text: String) -> Result<(), CallFailure> {
        self.call::<api::packets::Inject>(api::packets::InjectParams { direction, text }).await
    }

    /// Tells the DLL what is wanted of the packets, if that differs from what it does.
    async fn apply_packet_wishes(&self) -> Result<(), CallFailure> {
        let mut applied = self.packets.applied.lock().await;
        self.tell_packet_wishes(&mut applied).await
    }

    /// Does that, for whoever holds what the DLL was last told.
    async fn tell_packet_wishes(&self, applied: &mut Option<ConfigureParams>) -> Result<(), CallFailure> {
        let wanted = {
            let wishes = self.packets.wanted.lock().unwrap();
            ConfigureParams { capture: !wishes.capture.is_empty(), blocked: wishes.all_blocked() }
        };
        if applied.as_ref() != Some(&wanted) {
            // A call that fails may have been carried out all the same: until one is
            // answered, the DLL is told whatever is wanted, even what it was last known to do.
            *applied = None;
            self.call::<api::packets::Configure>(wanted.clone()).await?;
            *applied = Some(wanted);
        }
        Ok(())
    }

    /// Reads the current game state from the DLL. `Ok(None)` means "no character in the game".
    async fn read_game(&self) -> Result<Option<GameState>, CallFailure> {
        let player = self.call::<api::player::Get>(()).await;
        let map = self.call::<api::map::Get>(()).await;
        match (player, map) {
            (Ok(player), Ok(map)) => Ok(Some(GameState { player, map })),
            (Err(CallFailure::Rejected(e)), _) | (_, Err(CallFailure::Rejected(e))) if e.code == ErrorCode::Unavailable => Ok(None),
            (Err(e), _) | (_, Err(e)) => Err(e),
        }
    }
}

/// Drives one DLL connection from handshake until it drops, keeping it registered in `hub`.
pub(super) async fn run(pipe: NamedPipeServer, pid: u32, hub: &SessionHub) -> Result<()> {
    let mut connection = wire::framed(pipe);

    let hello = timeout(HELLO_TIMEOUT, wire::recv(&mut connection)).await.context("no hello from the DLL")??;
    let Some(SessionMessage::Hello { protocol, version, log }) = hello else { bail!("the DLL did not start with a hello") };
    ensure!(
        protocol == PROTOCOL_VERSION,
        "DLL v{version} speaks protocol {protocol}, this NosVibeBOT speaks {PROTOCOL_VERSION}; restart the game client"
    );

    let (requests, queue) = mpsc::channel(REQUEST_QUEUE);
    let session = Arc::new(Session {
        pid,
        version,
        requests,
        game: Mutex::default(),
        packets: PacketControl::default(),
        entity_watch: Mutex::default(),
        layout: Mutex::default(),
        link: Mutex::new(Link { last_frame: Instant::now(), sending_since: None, in_flight: 0 }),
        timeout_log: Mutex::default(),
    });
    hub.insert(session.clone());
    if let Some(log) = log.filter(|log| !log.is_empty()) {
        tracing::info!("game client {pid}: the DLL logs to {log}");
    }
    let result = tokio::select! {
        result = serve(connection, queue, &session, hub) => result,
        () = keep_layout(&session, hub) => unreachable!("the layout keeper runs until the session ends"),
        () = keep_names(&session, hub) => unreachable!("the names keeper runs until the session ends"),
        () = watch_game(&session, hub) => unreachable!("the game watcher runs until the session ends"),
        () = watch_entities(&session, hub) => unreachable!("the map watcher runs until the session ends"),
    };
    hub.remove(&session);
    result
}

/// A call sent to the DLL that has not been answered yet.
struct Pending {
    reply: Reply,
    method: &'static str,
    sent: Instant,
}

/// The calls of a connection, shared by the halves of [`serve`].
#[derive(Default)]
struct Calls {
    pending: HashMap<u64, Pending>,
    /// Calls whose caller stopped waiting, to log it when their answer still comes.
    abandoned: HashMap<u64, (&'static str, Instant)>,
}

/// Owns the pipe: forwards queued calls to the DLL, routes its responses back and hands
/// its events to `hub`.
///
/// Receiving never waits for sending. Both ends write while the other reads; if this side
/// stopped reading while a call waited to be written, and the DLL stopped reading while an
/// answer waited, with both pipe buffers full neither write would ever finish.
async fn serve(connection: Connection, queue: mpsc::Receiver<Request>, session: &Session, hub: &SessionHub) -> Result<()> {
    let (outgoing, incoming) = connection.split();
    let calls = Mutex::new(Calls::default());
    tokio::select! {
        result = receive(incoming, &calls, session, hub) => result,
        result = forward(outgoing, queue, &calls, session) => result,
    }
}

/// Hands what the DLL sends to whoever waits for it, until the DLL goes away.
async fn receive(mut incoming: wire::Incoming, calls: &Mutex<Calls>, session: &Session, hub: &SessionHub) -> Result<()> {
    let pid = session.pid();
    let mut late_log = Throttle::default();
    loop {
        let message = wire::recv(&mut incoming).await?;
        session.link.lock().unwrap().last_frame = Instant::now();
        match message {
            Some(SessionMessage::Response { id, result, error }) => {
                let late = {
                    let mut calls = calls.lock().unwrap();
                    let late = match calls.pending.remove(&id) {
                        Some(call) if !call.reply.is_closed() => {
                            let _ = call.reply.send(match error {
                                Some(error) => Err(error),
                                None => Ok(result.unwrap_or(Value::Null)),
                            });
                            None
                        }
                        Some(call) => Some((call.method, call.sent)),
                        None => calls.abandoned.remove(&id),
                    };
                    session.link.lock().unwrap().in_flight = calls.pending.len();
                    late
                };
                // Only an answer that came after its caller gave up on it; a caller that went
                // away for another reason is no news.
                if let Some((method, sent)) = late.filter(|(_, sent)| sent.elapsed() >= REQUEST_TIMEOUT)
                    && let Some(count) = late_log.allow(method)
                {
                    tracing::warn!(
                        "game client {pid}: the DLL answered {method} #{id} only after {:.1} s{}",
                        sent.elapsed().as_secs_f64(),
                        held_back(count),
                    );
                }
            }
            Some(SessionMessage::Event { event, data }) if event == wire::EVENT_PACKETS => {
                let PacketBatch { mut packets, dropped } = serde_json::from_value(data).context("malformed packets event")?;
                // The game hands on some packets with the line break that ended them; a packet
                // is one line, and so it can be matched, parsed and injected again as it is.
                for packet in &mut packets {
                    let length = packet.text.trim_end_matches(['\r', '\n']).len();
                    packet.text.truncate(length);
                }
                hub.report(pid, SessionEvent::Packets { packets, dropped });
            }
            Some(SessionMessage::Event { event, data }) if event == wire::EVENT_STALL => match serde_json::from_value::<Stall>(data) {
                Ok(stall) => log_stall(pid, &stall),
                Err(e) => tracing::warn!("game client {pid}: malformed stall report: {e}"),
            },
            // An event this app does not know: the DLL is newer. Nothing to do with it.
            Some(SessionMessage::Event { .. }) => {}
            Some(SessionMessage::Hello { .. }) => bail!("unexpected second hello"),
            None => return Ok(()),
        }
    }
}

/// Writes the queued calls to the DLL, one after the other.
async fn forward(mut outgoing: wire::Outgoing, mut queue: mpsc::Receiver<Request>, calls: &Mutex<Calls>, session: &Session) -> Result<()> {
    let mut last_id = 0;
    // Ends only with the session, which holds the sending side of the queue.
    while let Some(Request { method, params, reply }) = queue.recv().await {
        last_id += 1;
        {
            let mut calls = calls.lock().unwrap();
            let Calls { pending, abandoned } = &mut *calls;
            // Forget calls whose caller stopped waiting, but remember them for a late answer.
            pending.retain(|&id, call| {
                let waiting = !call.reply.is_closed();
                if !waiting {
                    abandoned.insert(id, (call.method, call.sent));
                }
                waiting
            });
            abandoned.retain(|_, (_, sent)| sent.elapsed() < LATE_ANSWER_KEPT);
            pending.insert(last_id, Pending { reply, method, sent: Instant::now() });
            let mut link = session.link.lock().unwrap();
            link.in_flight = pending.len();
            link.sending_since = Some(Instant::now());
        }
        let sent = wire::send(&mut outgoing, &RuntimeMessage::Request { id: last_id, method, params }).await;
        session.link.lock().unwrap().sending_since = None;
        sent?;
    }
    Ok(())
}

/// Prints what the DLL reported about a call that keeps it busy.
fn log_stall(pid: u32, stall: &Stall) {
    let seconds = stall.elapsed_ms as f64 / 1000.0;
    if stall.finished {
        tracing::info!("game client {pid}: the DLL finished {} #{} after {seconds:.1} s", stall.method, stall.id);
        return;
    }
    let mut text = format!(
        "game client {pid}: the DLL has been busy with {} #{} on its {} thread for {seconds:.1} s",
        stall.method, stall.id, stall.thread
    );
    for thread in &stall.threads {
        text.push_str(&format!("\n    {} thread:", thread.name));
        for frame in &thread.frames {
            text.push_str(&format!("\n      at {frame}"));
        }
    }
    tracing::warn!("{text}");
}

/// Hands the DLL the layout of its version of the game as soon as there is one, and a new
/// one whenever its file changes (the DLL keeps one that works; see `layout.load`).
async fn keep_layout(session: &Session, hub: &SessionHub) {
    let mut changes = hub.layouts.changes();
    loop {
        let layouts = hub.layouts.clone();
        let pid = session.pid();
        let layout = tokio::task::spawn_blocking(move || layouts.for_pid(pid)).await.ok().flatten();
        let sent = session.layout.lock().unwrap().sent;
        if let Some(layout) = layout.filter(|layout| Some(layout.hash) != sent) {
            let params = api::layout::LoadParams { layout: layout.data().clone() };
            let outcome = match serde_json::to_value(params) {
                Ok(params) => session.call_raw_within(api::layout::Load::NAME, params, LAYOUT_LOAD_TIMEOUT).await,
                Err(e) => Err(CallFailure::Malformed(e)),
            };
            let report = {
                let mut state = session.layout.lock().unwrap();
                match outcome {
                    Ok(result) => {
                        let loaded: Option<api::layout::Loaded> = serde_json::from_value(result).ok();
                        let unchanged = loaded.as_ref().is_some_and(|loaded| loaded.unchanged);
                        state.sent = Some(layout.hash);
                        state.problem = loaded.and_then(|loaded| loaded.note);
                        match &state.problem {
                            Some(note) => Some(format!("kept its layout: {note}")),
                            // A DLL that survived a restart of NosVibeBOT already had it.
                            None if unchanged => None,
                            None => Some(format!("reads the game with the layout for version {}", layout.game_version)),
                        }
                    }
                    Err(CallFailure::Rejected(error)) => {
                        state.sent = Some(layout.hash);
                        // A layout that worked before stays in use inside the DLL.
                        state.problem = Some(error.message.clone());
                        Some(format!("the layout for version {} does not fit: {}", layout.game_version, error.message))
                    }
                    // The DLL is busy or gone: try again later.
                    Err(e) => Some(format!("cannot hand over the layout: {e}")),
                }
            };
            if let Some(report) = report {
                tracing::info!("game client {pid} {report}");
            }
            hub.notify_changed();
        }
        tokio::select! {
            _ = changes.changed() => {}
            () = tokio::time::sleep(LAYOUT_RETRY_INTERVAL) => {}
        }
    }
}

/// Tells the DLL the names of the characters, and again whenever they change. A DLL that
/// cannot change them yet (it has no layout) is told again a little later.
async fn keep_names(session: &Session, hub: &SessionHub) {
    let mut names = hub.names.subscribe();
    let mut told: Option<api::names::ConfigureParams> = None;
    // Failed tries in a row: the first few are a DLL that waits for its layout.
    let mut failures = 0;
    loop {
        let wanted = names.borrow_and_update().clone();
        // Also that they are off: a DLL that outlived another NosVibeBOT may have had them on.
        let needed = told.as_ref() != Some(&wanted);
        let retry = if needed {
            match session.call::<api::names::Configure>(wanted.clone()).await {
                Ok(()) => {
                    told = Some(wanted);
                    failures = 0;
                    false
                }
                Err(e) => {
                    failures += 1;
                    if failures == NAMES_WARN_AFTER {
                        tracing::warn!("game client {} cannot change the names of the characters: {e}", session.pid());
                    } else {
                        tracing::debug!("game client {}: cannot hand over the names yet: {e}", session.pid());
                    }
                    true
                }
            }
        } else {
            false
        };
        tokio::select! {
            _ = names.changed() => {}
            () = tokio::time::sleep(NAMES_RETRY_INTERVAL), if retry => {}
        }
    }
}

/// While the map is watched, looks at it a few times a second and reports what changed.
async fn watch_entities(session: &Session, hub: &SessionHub) {
    let mut tick = interval(ENTITY_WATCH_INTERVAL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    // What was last reported; `None` while nobody watches.
    let mut reported: Option<Vec<Entity>> = None;

    loop {
        tick.tick().await;
        let report_all = {
            let mut watch = session.entity_watch.lock().unwrap();
            if watch.owners.is_empty() {
                reported = None;
                continue;
            }
            std::mem::take(&mut watch.report_all)
        };
        // A failed look (no character in the game right now) is simply tried again; whoever
        // asked for the whole map is still owed it.
        let Ok(current) = session.entities().await else {
            if report_all {
                session.entity_watch.lock().unwrap().report_all = true;
            }
            continue;
        };

        match &reported {
            Some(before) if !report_all => {
                let changes = EntityChanges::between(before, &current);
                if !changes.is_empty() {
                    hub.report(session.pid(), SessionEvent::EntityChanges(changes));
                }
            }
            _ => hub.report(session.pid(), SessionEvent::Entities(current.clone())),
        }
        reported = Some(current);
    }
}

/// Keeps the session's game state fresh and tells the hub whenever it changes.
async fn watch_game(session: &Session, hub: &SessionHub) {
    let mut tick = interval(GAME_POLL_INTERVAL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut last_error = None;

    loop {
        tick.tick().await;
        let game = match session.read_game().await {
            Ok(game) => {
                if last_error.take().is_some() {
                    tracing::info!("game client {}: reads the game state again", session.pid());
                }
                game
            }
            Err(e) => {
                // Report a persistent problem once, not every second.
                let message = e.to_string();
                if last_error.as_ref() != Some(&message) {
                    tracing::warn!("game client {}: cannot read the game state: {message}", session.pid());
                    last_error = Some(message);
                }
                None
            }
        };
        let changed = {
            let mut current = session.game.lock().unwrap();
            let changed = *current != game;
            *current = game;
            changed
        };
        if changed {
            hub.notify_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOT: Owner = Owner::new("bot");

    fn rule(header: &str) -> PacketRule {
        PacketRule { direction: PacketDirection::Received, header: header.into() }
    }

    #[test]
    fn the_game_drops_what_any_owner_says_each_rule_once() {
        let mut wishes = PacketWishes::default();
        assert!(wishes.set_blocked(&Owner::PLAYER, vec![rule("eff"), rule("su")]).is_empty());
        wishes.set_blocked(&BOT, vec![rule("su"), rule("in")]);
        assert_eq!(wishes.all_blocked(), [rule("eff"), rule("su"), rule("in")]);
    }

    #[test]
    fn an_owner_replaces_its_own_rules_and_no_others() {
        let mut wishes = PacketWishes::default();
        wishes.set_blocked(&Owner::PLAYER, vec![rule("eff")]);
        wishes.set_blocked(&BOT, vec![rule("in")]);
        // What it had is answered, to put back if the DLL does not take the new ones.
        assert_eq!(wishes.set_blocked(&Owner::PLAYER, vec![rule("su")]), [rule("eff")]);
        assert_eq!(wishes.all_blocked(), [rule("su"), rule("in")]);

        // An owner without rules is no longer kept.
        assert_eq!(wishes.set_blocked(&Owner::PLAYER, Vec::new()), [rule("su")]);
        assert_eq!(wishes.all_blocked(), [rule("in")]);
        assert_eq!(wishes.blocked.len(), 1);
    }
}
