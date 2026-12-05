//! A host that is not NosVibeBOT: what a plugin asks of it is answered from what a test
//! put there, and what the plugin does is remembered for the test to look at.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
};

use async_trait::async_trait;
use nosvibebot_game::{
    Bag, ClientInfo, ClientStatus, Entity, GameState, Gauge, Map, Player, PlayerClass, Position, Skill,
    packets::{PacketDirection, PacketRule},
};
use nosvibebot_gamefiles::{CatalogEntry, CatalogKind, ImageRef};
use serde_json::Value;
use tokio::sync::{mpsc, watch};

use crate::{Category, Character, Host, HostApi, LogLevel, LogLine, Manifest, PacketBatch, Result, Stream};

/// The id of the plugin under test, as the host sees it.
pub const ID: &str = "test";

/// How many batches of packets, or lines of the log, wait for a plugin that is busy.
const WAITING: usize = 64;

/// A NosVibeBOT for a test. It keeps what plugins store in a folder of its own, which is
/// removed with it.
pub struct FakeHost {
    folder: PathBuf,
    state: Mutex<State>,
    /// Whether the UI listens, by plugin and client.
    listening: watch::Sender<HashMap<(String, Option<String>), bool>>,
}

#[derive(Default)]
struct State {
    clients: Vec<ClientInfo>,
    packets: HashMap<String, Vec<mpsc::Sender<PacketBatch>>>,
    log: Vec<mpsc::Sender<LogLine>>,
    lines: Vec<LogLine>,
    emitted: Vec<(Option<String>, Value)>,
    sent: Vec<(String, PacketDirection, String)>,
    blocked: HashMap<(String, String), Vec<PacketRule>>,
    logged: Vec<(LogLevel, String)>,
    answers: HashMap<&'static str, Value>,
    asked: Vec<(String, &'static str, Value)>,
    bots: HashMap<String, bool>,
    entities: HashMap<String, Vec<Entity>>,
}

impl FakeHost {
    pub fn new() -> Arc<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("nosvibebot-plugin-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        Arc::new(Self { folder: std::env::temp_dir().join(name), state: Mutex::default(), listening: watch::Sender::default() })
    }

    /// NosVibeBOT as the plugin under test sees it. Its id is [`ID`].
    pub fn host(self: &Arc<Self>) -> Host {
        let manifest = Manifest {
            id: ID.into(),
            name: "Test".into(),
            description: "The plugin under test.".into(),
            authors: Vec::new(),
            category: Category::Utility,
            default_enabled: true,
        };
        Host::new(self.clone(), manifest)
    }

    /// What stands on the map of a client's character, as `entities()` answers.
    pub fn set_entities(&self, client_id: &str, entities: Vec<Entity>) {
        self.state.lock().unwrap().entities.insert(client_id.to_owned(), entities);
    }

    /// Puts a client there, with or without a character in the game.
    pub fn add_client(&self, client: ClientInfo) {
        self.state.lock().unwrap().clients.push(client);
    }

    /// The character of a client that was put there, as the plugin under test sees it.
    pub fn character(self: &Arc<Self>, client_id: &str) -> Character {
        self.host().character(client_id).expect("a client with a character in the game was put there")
    }

    /// What the game client answers a method of [`crate::dll`] with, from now on (by its
    /// name, such as `"player.walk"`). A method with no answer set is answered with `null`.
    pub fn answer(&self, method: &'static str, answer: Value) {
        self.state.lock().unwrap().answers.insert(method, answer);
    }

    /// What plugins asked the game clients so far: client, method, params.
    pub fn asked(&self) -> Vec<(String, &'static str, Value)> {
        self.state.lock().unwrap().asked.clone()
    }

    /// Whether a plugin left the bot of a client running.
    pub fn bot_running_on(&self, client_id: &str) -> bool {
        self.state.lock().unwrap().bots.get(client_id).copied().unwrap_or(false)
    }

    /// Has packets pass through a client. Answers how many streams took them.
    pub fn pass_packets(&self, client_id: &str, batch: PacketBatch) -> usize {
        let mut state = self.state.lock().unwrap();
        let streams = state.packets.entry(client_id.to_owned()).or_default();
        streams.retain(|stream| !stream.is_closed());
        streams.iter().filter(|stream| stream.try_send(batch.clone()).is_ok()).count()
    }

    /// How many streams of a client's packets plugins keep right now.
    pub fn capturing(&self, client_id: &str) -> usize {
        self.state.lock().unwrap().packets.get(client_id).map_or(0, |streams| streams.iter().filter(|stream| !stream.is_closed()).count())
    }

    /// Has NosVibeBOT log a line.
    pub fn log_line(&self, level: LogLevel, text: &str) {
        let mut state = self.state.lock().unwrap();
        let line = LogLine { seq: state.lines.len() as u64 + 1, time: "12:00:00".into(), level, text: text.to_owned() };
        state.lines.push(line.clone());
        state.log.retain(|stream| stream.try_send(line.clone()).is_ok());
    }

    /// Says whether the UI of the plugin under test listens to its events (about a client).
    pub fn set_listening(&self, client_id: Option<&str>, listening: bool) {
        self.listening.send_modify(|all| {
            all.insert((ID.to_owned(), client_id.map(str::to_owned)), listening);
        });
    }

    /// What plugins told their UIs so far, each with the client it was about.
    pub fn emitted(&self) -> Vec<(Option<String>, Value)> {
        self.state.lock().unwrap().emitted.clone()
    }

    /// The packets plugins sent so far: client, direction, text.
    pub fn sent(&self) -> Vec<(String, PacketDirection, String)> {
        self.state.lock().unwrap().sent.clone()
    }

    /// What plugins said in the log so far.
    pub fn logged(&self) -> Vec<(LogLevel, String)> {
        self.state.lock().unwrap().logged.clone()
    }
}

impl Drop for FakeHost {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[async_trait]
impl HostApi for FakeHost {
    fn log(&self, _plugin: &str, level: LogLevel, text: &str) {
        self.state.lock().unwrap().logged.push((level, text.to_owned()));
    }

    fn check(&self, _character: Option<(&str, u32)>) -> Result<()> {
        // Nothing stops here, and nobody leaves.
        Ok(())
    }

    fn clients(&self) -> Vec<ClientInfo> {
        self.state.lock().unwrap().clients.clone()
    }

    fn folder(&self, plugin: &str) -> PathBuf {
        self.folder.join(plugin)
    }

    fn emit(&self, _plugin: &str, client_id: Option<&str>, event: Value) {
        self.state.lock().unwrap().emitted.push((client_id.map(str::to_owned), event));
    }

    async fn listening(&self, plugin: &str, client_id: Option<&str>, wanted: bool) {
        let key = (plugin.to_owned(), client_id.map(str::to_owned));
        let mut all = self.listening.subscribe();
        // The sender lives as long as the host does.
        let _ = all.wait_for(|all| all.get(&key).copied().unwrap_or(false) == wanted).await;
    }

    fn log_lines(&self, limit: usize) -> Vec<LogLine> {
        let state = self.state.lock().unwrap();
        state.lines.iter().skip(state.lines.len().saturating_sub(limit)).cloned().collect()
    }

    fn watch_log(&self) -> Stream<LogLine> {
        let (lines, taken) = mpsc::channel(WAITING);
        self.state.lock().unwrap().log.push(lines);
        Stream::new(taken, ())
    }

    fn packets(&self, client_id: &str, _character_id: u32) -> Result<Stream<PacketBatch>> {
        let (batches, taken) = mpsc::channel(WAITING);
        self.state.lock().unwrap().packets.entry(client_id.to_owned()).or_default().push(batches);
        Ok(Stream::new(taken, ()))
    }

    async fn send_packet(&self, client_id: &str, _character_id: u32, direction: PacketDirection, text: String) -> Result<()> {
        self.state.lock().unwrap().sent.push((client_id.to_owned(), direction, text));
        Ok(())
    }

    async fn block_packets(&self, plugin: &str, client_id: &str, _character_id: u32, rules: Vec<PacketRule>) -> Result<()> {
        self.state.lock().unwrap().blocked.insert((plugin.to_owned(), client_id.to_owned()), rules);
        Ok(())
    }

    fn blocked_packets(&self, plugin: &str, client_id: &str, _character_id: u32) -> Vec<PacketRule> {
        self.state.lock().unwrap().blocked.get(&(plugin.to_owned(), client_id.to_owned())).cloned().unwrap_or_default()
    }

    async fn inventory(&self, _client_id: &str, _character_id: u32) -> Result<Vec<Bag>> {
        Ok(Vec::new())
    }

    async fn skills(&self, _client_id: &str, _character_id: u32) -> Result<Vec<Skill>> {
        Ok(Vec::new())
    }

    async fn entities(&self, client_id: &str, _character_id: u32) -> Result<Vec<Entity>> {
        Ok(self.state.lock().unwrap().entities.get(client_id).cloned().unwrap_or_default())
    }

    async fn ask(&self, client_id: &str, _character_id: u32, method: &'static str, params: Value) -> Result<Value> {
        let mut state = self.state.lock().unwrap();
        state.asked.push((client_id.to_owned(), method, params));
        Ok(state.answers.get(method).cloned().unwrap_or(Value::Null))
    }

    fn bot_running(&self, client_id: &str) -> bool {
        self.bot_running_on(client_id)
    }

    fn start_bot(&self, client_id: &str, _character_id: u32) -> Result<()> {
        self.state.lock().unwrap().bots.insert(client_id.to_owned(), true);
        Ok(())
    }

    async fn stop_bot(&self, client_id: &str, _character_id: u32) -> Result<bool> {
        Ok(self.state.lock().unwrap().bots.insert(client_id.to_owned(), false).unwrap_or(false))
    }

    async fn search(&self, _client_id: &str, _kind: CatalogKind, _query: String) -> Result<Vec<CatalogEntry>> {
        Ok(Vec::new())
    }

    async fn image(&self, _client_id: &str, _image: ImageRef) -> Result<Option<Vec<u8>>> {
        Ok(None)
    }
}

/// A client with a character in the game: `name`, with the id `character_id`, on map 1.
pub fn client(client_id: &str, character_id: u32, name: &str) -> ClientInfo {
    let full = Gauge { percent: 100, current: None, max: None };
    let player = Player {
        id: character_id,
        name: name.to_owned(),
        class: PlayerClass::Archer,
        level: 50,
        hero_level: 0,
        hp: full,
        mp: full,
        position: Position { x: 10, y: 10 },
        direction: 0,
        speed: 10,
        title: None,
        family: None,
        is_gm: false,
        portrait_icon: None,
        is_resting: false,
        gold: None,
        destination: None,
    };
    let map = Map { id: 1, name: "NosVille".into(), width: 100, height: 100, portals: Vec::new() };
    ClientInfo {
        id: client_id.to_owned(),
        pid: 1,
        title: "NosTale".into(),
        status: ClientStatus::Connected,
        error: None,
        game: Some(GameState { player, map }),
        bot_running: false,
        blocked_packets: Vec::new(),
        layout: Default::default(),
        integrity: Default::default(),
    }
}
