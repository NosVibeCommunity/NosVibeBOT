//! The tool API of NosVibeBOT, as it goes over the wire: a websocket on this machine through
//! which programs of the user's own (their "tools") use NosVibeBOT. Every message is one JSON
//! text frame. docs/TOOL_API.md describes all of it; these are its shapes, for NosVibeBOT,
//! which serves them, and for tools written in Rust, which may use them as they are.
//!
//! * NosVibeBOT greets a tool with a [`Welcome`].
//! * A tool says who it is and what it wants to do ([`Register`]); the player allows it
//!   once, and it is given a token to say so the next time ([`Registered`]).
//! * A tool sends a [`Call`] and gets a [`Response`] with the same `id`.
//! * What it subscribed to comes as [`Event`]s, each about a [`Topic`].
//! * What a call can fail with is an [`ApiError`]; its codes are in [`code`].
//! * Every method there is, is in [`METHODS`], with the [`Permission`] it takes: NosVibeBOT
//!   answers the calls it lists and no others, and docs/TOOL_API.md describes exactly those
//!   (a test holds the two together).
//!
//! What a call takes and answers (the game's data) is in the `nosvibebot-game` crate; the
//! few answers that are the API's own ([`Version`], [`Subscribed`], [`SubscriptionInfo`],
//! [`Png`]) are here.
//!
//! With the feature `client`, [`client::Client`] is a connection to NosVibeBOT for a tool
//! written in Rust.

#![forbid(unsafe_code)]

#[cfg(feature = "client")]
pub mod client;

use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The version of the API described in docs/TOOL_API.md; raised on incompatible changes.
pub const API_VERSION: u32 = 2;
/// Where the API listens unless [`ADDR_ENV`] says otherwise. Only this machine can connect.
pub const DEFAULT_ADDR: &str = "127.0.0.1:47800";
/// The environment variable that names another address for the API to listen on.
pub const ADDR_ENV: &str = "NOSVIBEBOT_API_ADDR";
/// The largest message a tool may send, in bytes.
pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;

/// The first frame of a connection: who the tool is talking to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    /// Always `"welcome"`.
    #[serde(rename = "type")]
    pub kind: Cow<'static, str>,
    /// The version of NosVibeBOT.
    pub app: String,
    /// The version of the API it speaks: [`API_VERSION`].
    pub api: u32,
}

impl Welcome {
    /// What a frame of this kind says its `type` is.
    pub const KIND: &'static str = "welcome";

    pub fn new(app: &str) -> Self {
        Self { kind: Cow::Borrowed(Self::KIND), app: app.to_owned(), api: API_VERSION }
    }
}

/// A call from a tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Call {
    /// Echoed in the response; any JSON value the tool likes.
    #[serde(default)]
    pub id: Value,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

/// The answer to a [`Call`]: its result, or why it failed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    /// Always `"response"`.
    #[serde(rename = "type")]
    pub kind: Cow<'static, str>,
    /// The `id` of the call.
    pub id: Value,
    /// What the call answered; `null` for a call that answers nothing.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ApiError>,
}

impl Response {
    /// What a frame of this kind says its `type` is.
    pub const KIND: &'static str = "response";

    pub fn new(id: Value, outcome: Result<Value, ApiError>) -> Self {
        let (result, error) = match outcome {
            Ok(result) => (Some(result), None),
            Err(error) => (None, Some(error)),
        };
        Self { kind: Cow::Borrowed(Self::KIND), id, result, error }
    }
}

/// Why a call failed, as the tool gets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    /// One of [`code`].
    pub code: Cow<'static, str>,
    /// For people: what went wrong, in words.
    pub message: String,
}

impl ApiError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code: Cow::Borrowed(code), message: message.into() }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(code::INVALID_PARAMS, message)
    }
}

/// The codes an [`ApiError`] carries.
pub mod code {
    /// The tool did not say who it is yet: `tool.register` comes first.
    pub const UNREGISTERED: &str = "unregistered";
    /// The player did not allow the tool what the method takes.
    pub const FORBIDDEN: &str = "forbidden";
    /// The player did not allow the tool, or could not be asked.
    pub const DENIED: &str = "denied";
    /// The frame was not a call.
    pub const PARSE_ERROR: &str = "parse_error";
    /// The frame was larger than [`crate::MAX_MESSAGE_BYTES`].
    pub const TOO_LARGE: &str = "too_large";
    pub const UNKNOWN_METHOD: &str = "unknown_method";
    pub const INVALID_PARAMS: &str = "invalid_params";
    /// No such game client is running.
    pub const NO_CLIENT: &str = "no_client";
    /// The game client is there, but NosVibeBOT is not connected to it.
    pub const NOT_CONNECTED: &str = "not_connected";
    /// The game cannot do it now: no character is in the game, say.
    pub const UNAVAILABLE: &str = "unavailable";
    /// The game client is of a version NosVibeBOT cannot read.
    pub const UNSUPPORTED_CLIENT: &str = "unsupported_client";
    /// NosVibeBOT has no layout for the version of the game client.
    pub const LAYOUT_MISSING: &str = "layout_missing";
    /// The game client did not answer in time.
    pub const TIMEOUT: &str = "timeout";
    /// It was tried and did not work; the message says why.
    pub const FAILED: &str = "failed";
    /// NosVibeBOT itself went wrong.
    pub const INTERNAL: &str = "internal";
}

/// Who carries a method out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// NosVibeBOT itself. Most of these work for a client it is not connected to.
    NosVibeBOT,
    /// The game client, through the DLL in it: the client must be connected.
    Game,
}

/// Something the player allows a tool, or does not. A tool asks for the ones it needs when
/// it registers, and each method says which one it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Permission {
    /// Read what a character carries and can do, and what stands on its map.
    #[serde(rename = "game.read")]
    GameRead,
    /// Act as the character: walk, use skills and items, pick up, have companions act.
    #[serde(rename = "game.act")]
    GameAct,
    /// See the packets of a client as they pass.
    #[serde(rename = "packets.read")]
    PacketsRead,
    /// Add packets to the traffic of a client.
    #[serde(rename = "packets.send")]
    PacketsSend,
    /// Read and replace the rules by which a client drops packets.
    #[serde(rename = "packets.block")]
    PacketsBlock,
    /// The login screens: choose a server and a character, log out.
    #[serde(rename = "login")]
    Login,
    /// See what the bot of a client is doing.
    #[serde(rename = "bot.read")]
    BotRead,
    /// Start and stop the bot of a client.
    #[serde(rename = "bot.control")]
    BotControl,
    /// Connect NosVibeBOT to a game client: its DLL is loaded into the game.
    #[serde(rename = "clients.inject")]
    ClientsInject,
    /// Show a page of its own inside NosVibeBOT's window ([`Register::ui`]).
    #[serde(rename = "ui.embed")]
    UiEmbed,
}

impl Permission {
    pub const ALL: [Self; 10] = [
        Self::GameRead,
        Self::GameAct,
        Self::PacketsRead,
        Self::PacketsSend,
        Self::PacketsBlock,
        Self::Login,
        Self::BotRead,
        Self::BotControl,
        Self::ClientsInject,
        Self::UiEmbed,
    ];

    /// Its name on the wire.
    pub fn name(self) -> &'static str {
        match self {
            Self::GameRead => "game.read",
            Self::GameAct => "game.act",
            Self::PacketsRead => "packets.read",
            Self::PacketsSend => "packets.send",
            Self::PacketsBlock => "packets.block",
            Self::Login => "login",
            Self::BotRead => "bot.read",
            Self::BotControl => "bot.control",
            Self::ClientsInject => "clients.inject",
            Self::UiEmbed => "ui.embed",
        }
    }

    /// The permission of a name, if there is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|permission| permission.name() == name)
    }
}

/// What a tool must be allowed for a method to answer it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    /// Nothing: answered before the tool said who it is.
    Nothing,
    /// To be registered, with whatever permissions: the game clients and what the tool
    /// itself subscribed to.
    Registered,
    /// To be registered with this permission.
    Permission(Permission),
}

/// A method of the API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Method {
    /// What a [`Call`] names it, e.g. `player.walk`. Case matters.
    pub name: &'static str,
    pub by: By,
    pub needs: Needs,
}

impl Method {
    /// The method of a name, if there is one.
    pub fn named(name: &str) -> Option<&'static Self> {
        METHODS.iter().find(|method| method.name == name)
    }
}

const fn open(name: &'static str) -> Method {
    Method { name, by: By::NosVibeBOT, needs: Needs::Nothing }
}

const fn registered(name: &'static str) -> Method {
    Method { name, by: By::NosVibeBOT, needs: Needs::Registered }
}

const fn nosvibebot(name: &'static str, permission: Permission) -> Method {
    Method { name, by: By::NosVibeBOT, needs: Needs::Permission(permission) }
}

const fn game(name: &'static str, permission: Permission) -> Method {
    Method { name, by: By::Game, needs: Needs::Permission(permission) }
}

/// Every method of the API, in the order docs/TOOL_API.md describes them.
pub const METHODS: &[Method] = &[
    open("api.version"),
    open("api.methods"),
    open("tool.register"),
    registered("clients.list"),
    registered("clients.get"),
    nosvibebot("clients.inject", Permission::ClientsInject),
    registered("clients.ping"),
    nosvibebot("game.get", Permission::GameRead),
    game("player.get", Permission::GameRead),
    game("player.walk", Permission::GameAct),
    game("player.stop", Permission::GameAct),
    game("player.pickUp", Permission::GameAct),
    game("player.collect", Permission::GameAct),
    game("player.target", Permission::GameAct),
    game("player.rest", Permission::GameAct),
    game("map.get", Permission::GameRead),
    game("entities.list", Permission::GameRead),
    game("entities.players", Permission::GameRead),
    game("entities.monsters", Permission::GameRead),
    game("entities.npcs", Permission::GameRead),
    game("entities.items", Permission::GameRead),
    game("entities.get", Permission::GameRead),
    game("inventory.get", Permission::GameRead),
    game("inventory.use", Permission::GameAct),
    game("skills.list", Permission::GameRead),
    game("skills.use", Permission::GameAct),
    game("companions.list", Permission::GameRead),
    game("companions.walk", Permission::GameAct),
    game("companions.attack", Permission::GameAct),
    game("companions.useSkill", Permission::GameAct),
    game("login.screen", Permission::Login),
    game("login.servers", Permission::Login),
    game("login.selectServer", Permission::Login),
    game("login.characters", Permission::Login),
    game("login.selectCharacter", Permission::Login),
    game("login.logout", Permission::Login),
    game("friends.list", Permission::GameRead),
    game("friends.joinMiniland", Permission::GameAct),
    nosvibebot("packets.send", Permission::PacketsSend),
    nosvibebot("packets.blocked", Permission::PacketsBlock),
    nosvibebot("packets.block", Permission::PacketsBlock),
    nosvibebot("catalog.search", Permission::GameRead),
    nosvibebot("images.get", Permission::GameRead),
    nosvibebot("bot.get", Permission::BotRead),
    nosvibebot("bot.start", Permission::BotControl),
    nosvibebot("bot.stop", Permission::BotControl),
    registered("subscribe"),
    registered("unsubscribe"),
    registered("subscriptions"),
];

/// What `tool.register` takes: who the tool says it is, and what it wants to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Register {
    /// The id of the tool: small letters, digits and dashes, starting with a letter.
    /// What the player allowed is kept under it.
    pub id: String,
    /// What the player is shown.
    pub name: String,
    /// The version of the tool, as its author counts them.
    #[serde(default)]
    pub version: String,
    /// What it wants to do. The player allows all of it, or none.
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// The token NosVibeBOT gave it when the player allowed it, if that happened before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// The page the tool shows inside NosVibeBOT's window, with the permission
    /// [`Permission::UiEmbed`]: `http://127.0.0.1:<port>/…`, served by the very process
    /// that registers. See docs/EMBEDDING.md.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<String>,
}

/// What `tool.register` answers once the tool is let in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registered {
    /// What the tool may do on this connection.
    pub permissions: Vec<Permission>,
    /// A new token, when the player was asked just now: the tool keeps it and sends it
    /// the next time. It is told this once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

/// What `api.version` answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    /// The version of NosVibeBOT.
    pub app: String,
    /// The version of the API it speaks: [`API_VERSION`].
    pub api: u32,
}

/// What `subscribe` answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscribed {
    /// The id the events of the subscription carry, and `unsubscribe` takes.
    pub subscription: u64,
}

/// One of a connection's subscriptions, as `subscriptions` lists them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscriptionInfo {
    pub subscription: u64,
    pub topic: Topic,
    /// The client it is about; `null` for one that covers every client.
    pub client: Option<String>,
}

/// What `images.get` answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Png {
    /// The image as a base64 PNG; `null` if the game has none.
    pub png: Option<String>,
}

/// What a subscription is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    /// The packets of a client.
    Packets,
    /// What stands on a client's map: all of it once, then what changes.
    Entities,
    /// The list of game clients, whenever anything in it changes.
    Clients,
    /// What a client's bot is doing.
    Bot,
}

impl Topic {
    pub const ALL: [Self; 4] = [Self::Packets, Self::Entities, Self::Clients, Self::Bot];

    /// Its name on the wire.
    pub fn name(self) -> &'static str {
        match self {
            Self::Packets => "packets",
            Self::Entities => "entities",
            Self::Clients => "clients",
            Self::Bot => "bot",
        }
    }

    /// The topic of a name, if there is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|topic| topic.name() == name)
    }

    /// What a tool must be allowed to subscribe to it; nothing for the list of clients,
    /// which every registered tool may read.
    pub fn needs(self) -> Option<Permission> {
        match self {
            Self::Packets => Some(Permission::PacketsRead),
            Self::Entities => Some(Permission::GameRead),
            Self::Clients => None,
            Self::Bot => Some(Permission::BotRead),
        }
    }
}

/// One event of a subscription.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event<'a, T> {
    /// Always `"event"`.
    #[serde(rename = "type")]
    pub kind: Cow<'a, str>,
    /// The subscription it belongs to, as `subscribe` answered it.
    pub subscription: u64,
    pub topic: Topic,
    /// The client it is about; absent for what is about all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<Cow<'a, str>>,
    pub data: T,
    /// Events lost before this one, because the tool read too slowly.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub lost: u64,
}

impl<'a, T> Event<'a, T> {
    /// What a frame of this kind says its `type` is.
    pub const KIND: &'static str = "event";

    pub fn new(subscription: u64, topic: Topic, client: Option<&'a str>, data: T, lost: u64) -> Self {
        Self { kind: Cow::Borrowed(Self::KIND), subscription, topic, client: client.map(Cow::Borrowed), data, lost }
    }
}

/// A value that is there, `null` included: a call that answers nothing still has a result.
fn present<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_response_carries_a_result_or_an_error() {
        let ok = serde_json::to_value(Response::new(json!(7), Ok(json!({ "a": 1 })))).unwrap();
        assert_eq!(ok, json!({ "type": "response", "id": 7, "result": { "a": 1 } }));
        // A call that answers nothing still has a result.
        let nothing = serde_json::to_value(Response::new(json!("x"), Ok(Value::Null))).unwrap();
        assert_eq!(nothing, json!({ "type": "response", "id": "x", "result": null }));
        // And a tool reading it can tell it from a failure.
        let read: Response = serde_json::from_value(nothing).unwrap();
        assert_eq!((read.result, read.error), (Some(Value::Null), None));
        let failed = serde_json::to_value(Response::new(Value::Null, Err(ApiError::invalid("`text` is empty")))).unwrap();
        assert_eq!(failed, json!({ "type": "response", "id": null, "error": { "code": "invalid_params", "message": "`text` is empty" } }));
    }

    #[test]
    fn an_event_says_what_it_is_about() {
        let event = serde_json::to_value(Event::new(3, Topic::Packets, Some("12-34"), json!([1]), 0)).unwrap();
        assert_eq!(event, json!({ "type": "event", "subscription": 3, "topic": "packets", "client": "12-34", "data": [1] }));
        let all = serde_json::to_value(Event::new(4, Topic::Clients, None, json!([]), 2)).unwrap();
        assert_eq!(all, json!({ "type": "event", "subscription": 4, "topic": "clients", "data": [], "lost": 2 }));
        let read: Event<'_, Value> = serde_json::from_value(event).unwrap();
        assert_eq!((read.topic, read.client.as_deref(), read.lost), (Topic::Packets, Some("12-34"), 0));
    }

    #[test]
    fn the_welcome_names_both_versions() {
        let welcome = serde_json::to_value(Welcome::new("0.2.0")).unwrap();
        assert_eq!(welcome, json!({ "type": "welcome", "app": "0.2.0", "api": API_VERSION }));
    }

    #[test]
    fn a_call_needs_only_its_method() {
        let call: Call = serde_json::from_str(r#"{"method":"clients.list"}"#).unwrap();
        assert_eq!(call, Call { id: Value::Null, method: "clients.list".into(), params: Value::Null });
    }

    /// The names in the first column of the tables of methods in the docs.
    fn documented_methods() -> Vec<String> {
        let docs = include_str!("../../../docs/TOOL_API.md");
        let mut methods = Vec::new();
        let mut in_methods = false;
        for line in docs.lines() {
            if !line.starts_with('|') {
                in_methods = false;
            } else if line.starts_with("| Method") {
                in_methods = true;
            } else if in_methods && let Some(name) = line.strip_prefix("| `").and_then(|rest| rest.split('`').next()) {
                methods.push(name.to_owned());
            }
        }
        methods
    }

    #[test]
    fn the_docs_describe_every_method_and_no_other() {
        let listed: Vec<&str> = METHODS.iter().map(|method| method.name).collect();
        assert_eq!(documented_methods(), listed, "docs/TOOL_API.md and METHODS list the methods in the same order");
    }

    #[test]
    fn the_docs_name_every_topic() {
        let docs = include_str!("../../../docs/TOOL_API.md");
        for topic in Topic::ALL {
            assert!(docs.contains(&format!("### Topic `{}`", topic.name())), "{}", topic.name());
        }
        assert_eq!(docs.matches("### Topic `").count(), Topic::ALL.len());
    }

    #[test]
    fn methods_are_found_by_name() {
        assert_eq!(Method::named("player.walk").map(|method| method.by), Some(By::Game));
        assert_eq!(Method::named("clients.list").map(|method| method.by), Some(By::NosVibeBOT));
        assert_eq!(Method::named("Player.Walk"), None);
        assert_eq!(Method::named("packets.send").map(|method| method.needs), Some(Needs::Permission(Permission::PacketsSend)));
        assert_eq!(Method::named("tool.register").map(|method| method.needs), Some(Needs::Nothing));
        let mut names: Vec<&str> = METHODS.iter().map(|method| method.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), METHODS.len(), "no method is listed twice");
    }

    #[test]
    fn permissions_are_found_by_name() {
        for permission in Permission::ALL {
            assert_eq!(Permission::named(permission.name()), Some(permission));
            assert_eq!(serde_json::to_value(permission).unwrap(), json!(permission.name()));
        }
        assert_eq!(Permission::named("files.read"), None);
    }

    #[test]
    fn the_docs_name_every_permission() {
        let docs = include_str!("../../../docs/TOOL_API.md");
        for permission in Permission::ALL {
            // A row of the table of permissions, whatever its padding.
            let row = format!("| `{}`", permission.name());
            let named = docs.lines().any(|line| line.strip_prefix(row.as_str()).is_some_and(|rest| rest.trim_start().starts_with('|')));
            assert!(named, "{}", permission.name());
        }
    }

    #[test]
    fn topics_are_found_by_name() {
        for topic in Topic::ALL {
            assert_eq!(Topic::named(topic.name()), Some(topic));
            assert_eq!(serde_json::to_value(topic).unwrap(), json!(topic.name()));
        }
        assert_eq!(Topic::named("weather"), None);
    }
}
