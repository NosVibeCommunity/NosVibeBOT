//! What a plugin of NosVibeBOT is, and what it can ask of NosVibeBOT. A plugin is a built-in
//! part of NosVibeBOT: a crate under `plugins/`, compiled into the app, that reaches the rest
//! of the app through this crate. See docs/PLUGINS.md.
//!
//! * A plugin is a [`Plugin`], with a [`Manifest`] (its `plugin.toml`).
//! * [`Host`] is NosVibeBOT as the plugin sees it; [`Character`] is one character in the
//!   game, for [`Plugin::attach`].
//! * [`Call`] is something the plugin's own UI asks of it.
//! * `testkit` (a feature) is a host to test a plugin against.

#![forbid(unsafe_code)]

mod manifest;
#[cfg(feature = "testkit")]
pub mod testkit;

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

pub use anyhow::{self, Context, Result, bail, ensure};
pub use async_trait::async_trait;
pub use manifest::{Category, Manifest, is_id};
/// The game as NosVibeBOT knows it: characters, maps, packets.
pub use nosvibebot_game as game;
use nosvibebot_game::{
    Bag, ClientInfo, ClientStatus, Entity, EntityKey, GameState, Skill,
    packets::{Packet, PacketDirection, PacketRule},
};
/// What NosVibeBOT reads from the game's data files: the catalog of monsters, items and
/// skills, and images.
pub use nosvibebot_gamefiles as gamefiles;
use nosvibebot_gamefiles::{CatalogEntry, CatalogKind, ImageRef};
/// Everything the game client can be asked to do, for [`Character::ask`]: one type per
/// method, with what it takes and answers.
pub use nosvibebot_link::api as dll;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
pub use serde_json::{self, Value, json};
/// For waiting on several things at once (`tokio::select!`) and for keeping state.
pub use tokio;
use tokio::sync::mpsc;

/// A plugin. NosVibeBOT makes one each time the plugin is turned on and keeps it until it is
/// turned off or fails; whatever a plugin remembers between calls, it keeps behind a lock
/// of its own.
///
/// Each of the three runs in a task of its own that NosVibeBOT watches: one that panics
/// marks the plugin as failed and ends its other tasks, and nothing else of NosVibeBOT.
/// A task that is cancelled is dropped where it waits: hold what must be released in
/// values that release on drop, as everything [`Host`] and [`Character`] hand out does.
#[async_trait]
pub trait Plugin: Send + Sync + 'static {
    /// Runs when the plugin is turned on, until it returns or the plugin is turned off.
    /// An error marks the plugin as failed.
    async fn run(&self, host: Host) -> Result<()> {
        let _ = host;
        Ok(())
    }

    /// Runs for each character in the game on a connected client, until it returns, the
    /// character leaves, its client goes away or the plugin is turned off. An error is
    /// logged; the character is attached again when it next comes into the game.
    async fn attach(&self, character: Character) -> Result<()> {
        let _ = character;
        Ok(())
    }

    /// Answers something its own UI asked. It has a few seconds to.
    async fn call(&self, call: Call) -> Result<Value> {
        bail!("this plugin has no method `{}`", call.method)
    }
}

/// A plugin as NosVibeBOT is given it: what it says about itself, and how one is made.
pub struct Registered {
    pub manifest: Manifest,
    make: Box<dyn Fn() -> Arc<dyn Plugin> + Send + Sync>,
}

impl Registered {
    /// The plugin of the folder `id`, with its `plugin.toml`. `make` is not called here:
    /// NosVibeBOT calls it when the plugin is turned on, where a panic of it stops that
    /// plugin alone.
    ///
    /// # Panics
    /// If the manifest is not one. A test of the registry keeps that from reaching anybody.
    pub fn new<P: Plugin>(id: &str, manifest: &str, make: impl Fn() -> P + Send + Sync + 'static) -> Self {
        let manifest = Manifest::parse(id, manifest).unwrap_or_else(|e| panic!("{e:#}"));
        Self { manifest, make: Box::new(move || Arc::new(make())) }
    }

    /// Makes the plugin: one that knows nothing of those made before it.
    pub fn make(&self) -> Arc<dyn Plugin> {
        (self.make)()
    }
}

/// A line of NosVibeBOT's log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LogLine {
    /// Counts the lines NosVibeBOT logged since it started: one more than the line before.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seq: u64,
    /// The local time of day, `HH:MM:SS`.
    pub time: String,
    pub level: LogLevel,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
// The UI knows another `LogLevel` already: the one of the macros.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "PluginLogLevel"))]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

/// Packets that passed through a game client, in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PacketBatch {
    pub packets: Vec<Packet>,
    /// Packets before these that were lost: there were more than could be taken.
    pub dropped: u32,
}

/// Things that arrive one after the other for as long as this is kept: dropping it ends
/// what NosVibeBOT did to get them (capturing packets, for one).
pub struct Stream<T> {
    items: mpsc::Receiver<T>,
    _kept: Box<dyn Send + Sync>,
}

impl<T> Stream<T> {
    /// A stream of what `items` gives, which keeps `kept` until it is dropped.
    pub fn new(items: mpsc::Receiver<T>, kept: impl Send + Sync + 'static) -> Self {
        Self { items, _kept: Box::new(kept) }
    }

    /// The next one; none when there will be no more (the client is gone).
    pub async fn next(&mut self) -> Option<T> {
        self.items.recv().await
    }
}

/// What NosVibeBOT does for its plugins. NosVibeBOT implements it; a plugin uses it through
/// [`Host`] and [`Character`].
///
/// What is asked of a character names its client and the character: it fails once
/// another character plays on that client, or the client is gone.
#[async_trait]
pub trait HostApi: Send + Sync + 'static {
    fn log(&self, plugin: &str, level: LogLevel, text: &str);
    /// Fails once the plugin was stopped; with a client and a character, also once that
    /// character no longer plays there. Asked before what does not go through NosVibeBOT
    /// otherwise: what the plugin keeps in its folder.
    fn check(&self, character: Option<(&str, u32)>) -> Result<()>;
    /// The game clients on this machine.
    fn clients(&self) -> Vec<ClientInfo>;
    /// The folder of a plugin: `plugins/<id>` in NosVibeBOT's data folder.
    fn folder(&self, plugin: &str) -> PathBuf;
    /// Tells the plugin's UI something: about a client, or about nothing in particular.
    fn emit(&self, plugin: &str, client_id: Option<&str>, event: Value);
    /// Resolves once the plugin's UI listens to its events (about that client), or once
    /// it no longer does, whichever `wanted` says.
    async fn listening(&self, plugin: &str, client_id: Option<&str>, wanted: bool);
    /// The latest lines of NosVibeBOT's log, oldest first.
    fn log_lines(&self, limit: usize) -> Vec<LogLine>;
    /// The lines of NosVibeBOT's log from now on.
    fn watch_log(&self) -> Stream<LogLine>;
    /// The packets of a character from now on. They are captured while the stream is kept.
    fn packets(&self, client_id: &str, character_id: u32) -> Result<Stream<PacketBatch>>;
    async fn send_packet(&self, client_id: &str, character_id: u32, direction: PacketDirection, text: String) -> Result<()>;
    /// Replaces the rules by which a plugin has a character's packets dropped. They end
    /// when the character leaves, and when the plugin stops.
    async fn block_packets(&self, plugin: &str, client_id: &str, character_id: u32, rules: Vec<PacketRule>) -> Result<()>;
    fn blocked_packets(&self, plugin: &str, client_id: &str, character_id: u32) -> Vec<PacketRule>;
    async fn inventory(&self, client_id: &str, character_id: u32) -> Result<Vec<Bag>>;
    async fn skills(&self, client_id: &str, character_id: u32) -> Result<Vec<Skill>>;
    async fn entities(&self, client_id: &str, character_id: u32) -> Result<Vec<Entity>>;
    /// Asks the game client a method of [`dll`] by its name, as JSON both ways.
    async fn ask(&self, client_id: &str, character_id: u32, method: &'static str, params: Value) -> Result<Value>;
    fn bot_running(&self, client_id: &str) -> bool;
    fn start_bot(&self, client_id: &str, character_id: u32) -> Result<()>;
    /// Answers whether it ran.
    async fn stop_bot(&self, client_id: &str, character_id: u32) -> Result<bool>;
    async fn search(&self, client_id: &str, kind: CatalogKind, query: String) -> Result<Vec<CatalogEntry>>;
    async fn image(&self, client_id: &str, image: ImageRef) -> Result<Option<Vec<u8>>>;
}

/// NosVibeBOT, as one plugin sees it.
#[derive(Clone)]
pub struct Host {
    api: Arc<dyn HostApi>,
    manifest: Arc<Manifest>,
}

impl Host {
    /// NosVibeBOT puts the two together; a test does with the `testkit`.
    pub fn new(api: Arc<dyn HostApi>, manifest: Manifest) -> Self {
        Self { api, manifest: Arc::new(manifest) }
    }

    /// The id of the plugin.
    pub fn id(&self) -> &str {
        &self.manifest.id
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Says something in NosVibeBOT's log, under the plugin's name.
    pub fn info(&self, text: impl AsRef<str>) {
        self.api.log(self.id(), LogLevel::Info, text.as_ref());
    }

    pub fn warn(&self, text: impl AsRef<str>) {
        self.api.log(self.id(), LogLevel::Warn, text.as_ref());
    }

    /// The game clients on this machine, and what is known of each.
    pub fn clients(&self) -> Vec<ClientInfo> {
        self.api.clients()
    }

    /// The character that is in the game on a connected client right now, if there is
    /// one: for a [`Call`] about a client.
    pub fn character(&self, client_id: &str) -> Option<Character> {
        let client = self.clients().into_iter().find(|client| client.id == client_id && client.status == ClientStatus::Connected)?;
        let player = client.game?.player;
        Some(Character { host: self.clone(), client_id: client.id, id: player.id, name: player.name })
    }

    /// What the plugin keeps for all of NosVibeBOT; `T::default()` until something was kept.
    pub fn settings<T: DeserializeOwned + Default>(&self) -> Result<T> {
        self.api.check(None)?;
        read(&self.api.folder(self.id()).join("settings.json"))
    }

    pub fn save_settings<T: Serialize>(&self, settings: &T) -> Result<()> {
        self.api.check(None)?;
        write(&self.api.folder(self.id()).join("settings.json"), settings)
    }

    /// A folder for whatever else the plugin keeps. Made when asked for.
    pub fn data_folder(&self) -> Result<PathBuf> {
        self.api.check(None)?;
        let folder = self.api.folder(self.id()).join("data");
        fs::create_dir_all(&folder).with_context(|| format!("cannot make {}", folder.display()))?;
        Ok(folder)
    }

    /// Tells the plugin's UI something that is about no client in particular. Nothing is
    /// kept for a UI that does not listen.
    pub fn emit(&self, event: impl Serialize) -> Result<()> {
        self.api.emit(self.id(), None, serde_json::to_value(event)?);
        Ok(())
    }

    /// Waits until the plugin's UI listens to such events (`true`), or until it no longer
    /// does (`false`): for work that is only worth doing while somebody looks.
    pub async fn listening(&self, wanted: bool) {
        self.api.listening(self.id(), None, wanted).await;
    }

    /// The latest lines of NosVibeBOT's log, oldest first.
    pub fn log_lines(&self, limit: usize) -> Result<Vec<LogLine>> {
        self.api.check(None)?;
        Ok(self.api.log_lines(limit))
    }

    /// The lines of NosVibeBOT's log from now on.
    pub fn watch_log(&self) -> Result<Stream<LogLine>> {
        Ok(self.api.watch_log())
    }

    /// Looks through the monsters, items or skills the game knows, named in the language
    /// of the client `client_id` (from the game files of the installation it runs from).
    pub async fn search(&self, client_id: &str, kind: CatalogKind, query: impl Into<String>) -> Result<Vec<CatalogEntry>> {
        self.api.check(None)?;
        self.api.search(client_id, kind, query.into()).await
    }

    /// An image of the game files (an icon, or the walkable cells of a map) as PNG; none
    /// if the game has no such image.
    pub async fn image(&self, client_id: &str, image: ImageRef) -> Result<Option<Vec<u8>>> {
        self.api.check(None)?;
        self.api.image(client_id, image).await
    }
}

/// One character in the game, as one plugin sees it. Everything asked of it is asked of
/// the game client it is in; it fails once that client is gone, or another character
/// plays on it.
#[derive(Clone)]
pub struct Character {
    host: Host,
    client_id: String,
    id: u32,
    name: String,
}

impl Character {
    pub fn host(&self) -> &Host {
        &self.host
    }

    /// The game client it is in. Names it only while that client runs.
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// The id the game gives the character: the same whichever client it logs in from.
    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Where the character is and how it is doing, as NosVibeBOT last saw it; none once it
    /// left the game.
    pub fn game(&self) -> Option<GameState> {
        let client = self.host.clients().into_iter().find(|client| client.id == self.client_id)?;
        client.game.filter(|game| game.player.id == self.id)
    }

    /// What the plugin keeps for this character; `T::default()` until something was kept.
    pub fn settings<T: DeserializeOwned + Default>(&self) -> Result<T> {
        self.here()?;
        read(&self.settings_file())
    }

    pub fn save_settings<T: Serialize>(&self, settings: &T) -> Result<()> {
        self.here()?;
        write(&self.settings_file(), settings)
    }

    /// Fails once the character left its client, or the plugin was stopped.
    fn here(&self) -> Result<()> {
        self.host.api.check(Some((&self.client_id, self.id)))
    }

    fn settings_file(&self) -> PathBuf {
        self.host.api.folder(self.host.id()).join("characters").join(format!("{}.json", self.id))
    }

    /// Tells the plugin's UI something about this character's client. Fails once the
    /// character left it: what is shown there by then is about somebody else.
    pub fn emit(&self, event: impl Serialize) -> Result<()> {
        self.here()?;
        self.host.api.emit(self.host.id(), Some(&self.client_id), serde_json::to_value(event)?);
        Ok(())
    }

    /// Like [`Host::listening`], for events about this character's client.
    pub async fn listening(&self, wanted: bool) {
        self.host.api.listening(self.host.id(), Some(&self.client_id), wanted).await;
    }

    /// The packets of the character from now on; they are captured for as long as the
    /// stream is kept.
    pub fn packets(&self) -> Result<Stream<PacketBatch>> {
        self.host.api.packets(&self.client_id, self.id)
    }

    /// Adds a packet to the traffic: `Sent` goes to the server as if the game had built
    /// it, `Received` is handled by the game as if the server had sent it.
    pub async fn send_packet(&self, direction: PacketDirection, text: impl Into<String>) -> Result<()> {
        self.host.api.send_packet(&self.client_id, self.id, direction, text.into()).await
    }

    /// Replaces the rules by which the plugin has the character's packets dropped. They
    /// are the plugin's own, next to what the player and others have dropped, and end
    /// when the character leaves, and when the plugin stops.
    pub async fn block_packets(&self, rules: Vec<PacketRule>) -> Result<()> {
        self.host.api.block_packets(self.host.id(), &self.client_id, self.id, rules).await
    }

    /// The rules by which the plugin has the character's packets dropped right now.
    pub fn blocked_packets(&self) -> Vec<PacketRule> {
        self.host.api.blocked_packets(self.host.id(), &self.client_id, self.id)
    }

    /// What the character carries.
    pub async fn inventory(&self) -> Result<Vec<Bag>> {
        self.host.api.inventory(&self.client_id, self.id).await
    }

    /// The character's skills, and which are cooling down.
    pub async fn skills(&self) -> Result<Vec<Skill>> {
        self.host.api.skills(&self.client_id, self.id).await
    }

    /// Everything that stands on the character's map.
    pub async fn entities(&self) -> Result<Vec<Entity>> {
        self.host.api.entities(&self.client_id, self.id).await
    }

    /// Asks the game client to do or to say something: any method of [`dll`], as in
    /// `character.ask::<dll::companions::List>(())`. The methods below are the common ones.
    pub async fn ask<M: dll::Method>(&self, params: M::Params) -> Result<M::Output> {
        let answer = self.host.api.ask(&self.client_id, self.id, M::NAME, serde_json::to_value(params)?).await?;
        serde_json::from_value(answer).with_context(|| format!("the game client answered `{}` with something else", M::NAME))
    }

    /// Walks to a cell of the map. Answers whether the game found a way there.
    pub async fn walk(&self, x: u16, y: u16) -> Result<bool> {
        self.ask::<dll::player::Walk>(dll::Cell { x, y }).await
    }

    /// Stops walking.
    pub async fn stop(&self) -> Result<()> {
        self.ask::<dll::player::Stop>(()).await
    }

    /// Targets an entity of the map, as a click on it does.
    pub async fn target(&self, entity: EntityKey) -> Result<()> {
        self.ask::<dll::player::Target>(entity).await
    }

    /// Picks up an item that lies on the map.
    pub async fn pick_up(&self, item_id: u32) -> Result<()> {
        self.ask::<dll::player::PickUp>(dll::player::PickUpParams { id: item_id }).await
    }

    /// Uses a skill (by the `cast_id` that [`Self::skills`] gives) on a target, or on
    /// what is targeted already.
    pub async fn use_skill(&self, cast_id: u16, target: Option<EntityKey>) -> Result<()> {
        self.ask::<dll::skills::Use>(dll::skills::UseParams { cast_id, select: target.is_some(), target }).await
    }

    /// Uses an item of the inventory, by its vnum.
    pub async fn use_item(&self, vnum: u32) -> Result<()> {
        self.ask::<dll::inventory::Use>(dll::inventory::UseParams { vnum }).await
    }

    /// Whether the bot plays this character right now.
    pub fn bot_running(&self) -> bool {
        self.host.api.bot_running(&self.client_id)
    }

    /// Starts the bot of this character, with the configs it has.
    pub fn start_bot(&self) -> Result<()> {
        self.host.api.start_bot(&self.client_id, self.id)
    }

    /// Stops the bot of this character. Answers whether it ran.
    pub async fn stop_bot(&self) -> Result<bool> {
        self.host.api.stop_bot(&self.client_id, self.id).await
    }
}

/// Something the plugin's own UI asks of it.
pub struct Call {
    pub host: Host,
    /// The character the UI asked about, if it asked about a client and one is in the game there.
    pub character: Option<Character>,
    pub method: String,
    pub params: Value,
}

impl Call {
    /// What was passed along, as the type the method takes.
    pub fn params<T: DeserializeOwned>(&self) -> Result<T> {
        T::deserialize(&self.params).with_context(|| format!("`{}` was not given what it takes", self.method))
    }

    /// The character the call is about; fails if it is about none.
    pub fn character(&self) -> Result<&Character> {
        self.character.as_ref().with_context(|| format!("`{}` is asked of a character that is in the game", self.method))
    }
}

fn read<T: DeserializeOwned + Default>(file: &Path) -> Result<T> {
    match fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).with_context(|| format!("{} is not what the plugin keeps there", file.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", file.display())),
    }
}

fn write<T: Serialize>(file: &Path, value: &T) -> Result<()> {
    let folder = file.parent().context("a settings file is in a folder")?;
    fs::create_dir_all(folder).with_context(|| format!("cannot make {}", folder.display()))?;
    // Written whole or not at all: a file half written would be read as broken settings.
    // A draft of its own for every write: two at once must not write into each other's.
    static DRAFTS: AtomicU64 = AtomicU64::new(0);
    let draft = file.with_extension(format!("json.{}.tmp", DRAFTS.fetch_add(1, Ordering::Relaxed)));
    let written = fs::write(&draft, serde_json::to_vec_pretty(value)?)
        .with_context(|| format!("cannot write {}", draft.display()))
        .and_then(|()| fs::rename(&draft, file).with_context(|| format!("cannot write {}", file.display())));
    if written.is_err() {
        // Best effort: the draft is of no use to anybody.
        let _ = fs::remove_file(&draft);
    }
    written
}
