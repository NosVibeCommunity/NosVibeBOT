//! What each method of the tool API does. The methods there are, are those of
//! `nosvibebot_tool_api::METHODS`, which docs/TOOL_API.md describes for tool authors.
//!
//! Every call is held to what the player allowed the tool that makes it, here and nowhere
//! else: a method is answered only once [`allowed`] let it pass.
//!
//! No method takes a path, a file or a command, and none ever may: the API lets a program
//! without rights use one that runs as administrator, for the game and for nothing else.

use std::{collections::HashSet, sync::Arc};

use base64::{Engine, prelude::BASE64_STANDARD};
use nosvibebot_game::{
    ClientInfo, ClientStatus,
    packets::{PacketDirection, PacketRule},
};
use nosvibebot_gamefiles::{CatalogKind, ImageRef};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use nosvibebot_tool_api::{
    self as wire, API_VERSION, ApiError, By, METHODS, Method, Needs, Permission, Png, Register, Subscribed, SubscriptionInfo, Version, code,
};

use super::{
    Caller,
    hub::{Granted, Subscription, Topic, for_tool},
};
use crate::runtime::{Runtime, Wanted, players_blocked};
use nosvibebot_link::{CallFailure, ErrorCode, Session};

/// Shorthands for `entities.list` with one type.
const ENTITY_LISTS: &[(&str, &str)] =
    &[("entities.players", "player"), ("entities.monsters", "monster"), ("entities.npcs", "npc"), ("entities.items", "item")];

pub async fn call(runtime: &Arc<Runtime>, caller: &Caller, method: &str, params: Value) -> Result<Value, ApiError> {
    let connection = caller.connection;
    let mut params = match params {
        Value::Object(params) => params,
        Value::Null => Map::new(),
        _ => return Err(ApiError::invalid("`params` must be an object")),
    };

    let Some(known) = Method::named(method) else {
        return Err(ApiError::new(code::UNKNOWN_METHOD, format!("there is no method `{method}`; `api.methods` lists them")));
    };
    let granted = runtime.tools.granted(connection);
    allowed(known, granted.as_ref())?;
    // The game carries these out under the same name: the tool's params (without `client`)
    // go in, what the DLL answers comes out.
    if known.by == By::Game {
        let session = connected(runtime, &mut params)?;
        let (method, params) = match ENTITY_LISTS.iter().find(|(name, _)| *name == known.name) {
            Some((_, kind)) => ("entities.list", json!({ "types": [kind] })),
            None => (known.name, Value::Object(params)),
        };
        return session.call_raw(method, params).await.map_err(from_dll);
    }

    match known.name {
        "api.version" => Ok(json!(Version { app: env!("CARGO_PKG_VERSION").to_owned(), api: API_VERSION })),
        "api.methods" => {
            let mut names: Vec<&str> = METHODS.iter().map(|method| method.name).collect();
            names.sort_unstable();
            Ok(json!(names))
        }

        "tool.register" => {
            let register: Register = serde_json::from_value(Value::Object(params)).map_err(|e| ApiError::invalid(format!("{e}")))?;
            Ok(json!(runtime.register_tool(connection, &caller.peer, register).await?))
        }

        "clients.list" => Ok(json!(seen(runtime.clients(), &granted))),
        "clients.get" => {
            let id = client(runtime, &mut params, false)?;
            Ok(json!(seen(vec![find_info(runtime, &id)?], &granted).pop()))
        }
        "clients.inject" => {
            let id = client(runtime, &mut params, false)?;
            if runtime.session(&id).is_ok() {
                return Ok(json!(seen(vec![find_info(runtime, &id)?], &granted).pop()));
            }
            // A tool cannot take the risk of a client that is not the official one for the player.
            runtime.inject(&id, false).await.map_err(failed)?;
            if runtime.session(&id).is_err() {
                let why = runtime.injection_error(&id).unwrap_or_else(|| "the DLL did not connect".into());
                return Err(ApiError::new(code::FAILED, why));
            }
            Ok(json!(seen(vec![find_info(runtime, &id)?], &granted).pop()))
        }
        "clients.ping" => {
            let id = client(runtime, &mut params, true)?;
            Ok(json!(runtime.ping_client(&id).await.map_err(failed)?))
        }
        "game.get" => {
            let id = client(runtime, &mut params, false)?;
            Ok(json!(find_info(runtime, &id)?.game))
        }

        "packets.send" => {
            let session = connected(runtime, &mut params)?;
            let direction: PacketDirection = required(&params, "direction")?;
            let text: String = required(&params, "text")?;
            if text.trim().is_empty() {
                return Err(ApiError::invalid("`text` is empty"));
            }
            session.inject_packet(direction, text).await.map_err(from_dll)?;
            Ok(Value::Null)
        }
        "packets.blocked" => Ok(json!(players_blocked(&*connected(runtime, &mut params)?))),
        "packets.block" => {
            let id = client(runtime, &mut params, true)?;
            let rules: Vec<PacketRule> = required(&params, "rules")?;
            runtime.block_packets(&id, rules).await.map_err(failed)?;
            Ok(Value::Null)
        }

        "catalog.search" => {
            let id = client(runtime, &mut params, false)?;
            let kind: CatalogKind = required(&params, "kind")?;
            let query: String = required(&params, "query")?;
            Ok(json!(runtime.search(&id, kind, query).await.map_err(failed)?))
        }
        "images.get" => {
            let id = client(runtime, &mut params, false)?;
            let image: ImageRef = serde_json::from_value(Value::Object(params.clone()))
                .map_err(|_| ApiError::invalid("`kind` (\"icon\" or \"map\") and `id` are required"))?;
            let png = runtime.image(&id, image).await.map_err(failed)?;
            Ok(json!(Png { png: png.map(|png| BASE64_STANDARD.encode(png)) }))
        }

        "bot.get" => {
            let id = client(runtime, &mut params, true)?;
            Ok(json!(runtime.bot(&id).map_err(failed)?))
        }
        "bot.start" => {
            let id = client(runtime, &mut params, true)?;
            if runtime.bot_running(&id) {
                return Err(ApiError::new(code::FAILED, "the bot of this client is already running"));
            }
            runtime.start_bot(&id).map_err(failed)?;
            Ok(Value::Null)
        }
        "bot.stop" => {
            let id = client(runtime, &mut params, true)?;
            let stopped = runtime.stop_bot(&id).await.map_err(failed)?;
            Ok(json!(stopped))
        }

        // `allowed` let only a registered connection get here.
        "subscribe" => subscribe(runtime, connection, granted.as_ref().ok_or_else(unregistered)?, &mut params),
        "unsubscribe" => {
            let subscription: u64 = required(&params, "subscription")?;
            Ok(json!(runtime.tools.unsubscribe(connection, subscription)))
        }
        "subscriptions" => {
            let list: Vec<SubscriptionInfo> = runtime
                .tools
                .subscriptions(connection)
                .into_iter()
                .map(|(id, sub)| SubscriptionInfo { subscription: id, topic: sub.topic.wire(), client: sub.client })
                .collect();
            Ok(json!(list))
        }

        // A method of the table that nothing here carries out; a test sees to it that there is none.
        _ => Err(ApiError::new(code::INTERNAL, format!("`{method}` is not carried out"))),
    }
}

/// Fails unless the tool of a connection may call a method.
fn allowed(method: &Method, granted: Option<&Granted>) -> Result<(), ApiError> {
    let permission = match method.needs {
        Needs::Nothing => return Ok(()),
        Needs::Registered => None,
        Needs::Permission(permission) => Some(permission),
    };
    let Some(granted) = granted else {
        let why = format!("`{}` is for a tool that said who it is: call `tool.register` first", method.name);
        return Err(ApiError::new(code::UNREGISTERED, why));
    };
    match permission {
        Some(permission) => has(granted, permission, &format!("the method {}", method.name)),
        None => Ok(()),
    }
}

/// Clients as the tool of a connection may see them.
fn seen(clients: Vec<ClientInfo>, granted: &Option<Granted>) -> Vec<ClientInfo> {
    match granted {
        Some(granted) => for_tool(&clients, &granted.permissions),
        None => Vec::new(),
    }
}

fn unregistered() -> ApiError {
    ApiError::new(code::UNREGISTERED, "this connection is not registered (any more): call `tool.register`")
}

/// Fails unless a tool was allowed a permission; `what` is what it wanted it for.
fn has(granted: &Granted, permission: Permission, what: &str) -> Result<(), ApiError> {
    if granted.permissions.contains(&permission) {
        return Ok(());
    }
    let why = format!("{what} takes the permission {}, which this tool was not allowed", permission.name());
    Err(ApiError::new(code::FORBIDDEN, why))
}

fn subscribe(runtime: &Arc<Runtime>, connection: u64, granted: &Granted, params: &mut Map<String, Value>) -> Result<Value, ApiError> {
    let topic_name: String = required(params, "topic")?;
    // Each topic takes a permission of its own: what is subscribed to is what is read.
    if let Some(topic) = wire::Topic::named(&topic_name)
        && let Some(permission) = topic.needs()
    {
        has(granted, permission, &format!("the topic {}", topic.name()))?;
    }
    let topic = match wire::Topic::named(&topic_name) {
        Some(wire::Topic::Packets) => {
            let direction: Option<PacketDirection> = optional(params, "direction")?;
            let headers: Option<Vec<String>> = optional(params, "headers")?;
            Topic::Packets { direction, headers: headers.map(|headers| headers.into_iter().collect::<HashSet<_>>()) }
        }
        Some(wire::Topic::Entities) => Topic::Entities,
        Some(wire::Topic::Clients) => Topic::Clients,
        Some(wire::Topic::Bot) => Topic::Bot,
        None => {
            return Err(ApiError::invalid(format!("there is no topic `{topic_name}`: it is one of packets, entities, clients, bot")));
        }
    };
    // A subscription to one client names it; without `client`, it covers every client,
    // including those that come later.
    let client = match (&topic, params.contains_key("client")) {
        (Topic::Clients, _) | (_, false) => None,
        (_, true) => Some(client(runtime, params, false)?),
    };

    // The packets are captured and the maps watched for as long as the tool is subscribed.
    let interest = match topic {
        Topic::Packets { .. } => Some(runtime.interest(Wanted::Packets, client.clone())),
        Topic::Entities => Some(runtime.interest(Wanted::Entities, client.clone())),
        Topic::Clients | Topic::Bot => None,
    };
    let subscription = Subscription { topic: topic.clone(), client: client.clone() };
    let id = runtime.tools.subscribe(connection, granted, subscription, interest).ok_or_else(unregistered)?;

    // What would otherwise only come with the next change.
    match topic {
        Topic::Clients => runtime.tools.first_clients(connection, id, &runtime.clients()),
        Topic::Entities => runtime.report_all_entities(client.as_deref()),
        _ => {}
    }
    Ok(json!(Subscribed { subscription: id }))
}

/// The client a call is about, taken out of its params: `client` is a client id (as
/// `clients.list` gives it) or the process id of the game. Without it, the only client there
/// is (the only connected one, if `connected`).
fn client(runtime: &Runtime, params: &mut Map<String, Value>, connected: bool) -> Result<String, ApiError> {
    let clients = runtime.clients();
    match params.remove("client") {
        Some(Value::String(id)) => {
            clients.iter().find(|client| client.id == id).map(|client| client.id.clone()).ok_or_else(|| no_client(&id))
        }
        Some(Value::Number(pid)) => {
            let pid = pid.as_u64().unwrap_or(u64::MAX);
            let found = clients.iter().find(|client| u64::from(client.pid) == pid);
            found.map(|client| client.id.clone()).ok_or_else(|| no_client(&pid.to_string()))
        }
        Some(_) => Err(ApiError::invalid("`client` is a client id (a string) or a process id (a number)")),
        None => {
            let candidates: Vec<&ClientInfo> =
                clients.iter().filter(|client| !connected || client.status == ClientStatus::Connected).collect();
            match candidates.as_slice() {
                [only] => Ok(only.id.clone()),
                [] if connected => Err(ApiError::new(code::NOT_CONNECTED, "no game client is connected to NosVibeBOT")),
                [] => Err(ApiError::new(code::NO_CLIENT, "no game client is running")),
                _ => Err(ApiError::invalid("several game clients are there: say which one with `client`")),
            }
        }
    }
}

/// The DLL session of the client a call is about.
fn connected(runtime: &Runtime, params: &mut Map<String, Value>) -> Result<Arc<Session>, ApiError> {
    let id = client(runtime, params, true)?;
    runtime.session(&id).map_err(|_| ApiError::new(code::NOT_CONNECTED, "the game client is not connected; `clients.inject` connects it"))
}

fn find_info(runtime: &Runtime, id: &str) -> Result<ClientInfo, ApiError> {
    runtime.clients().into_iter().find(|client| client.id == id).ok_or_else(|| no_client(id))
}

fn no_client(id: &str) -> ApiError {
    ApiError::new(code::NO_CLIENT, format!("there is no game client `{id}`; `clients.list` lists them"))
}

fn required<T: DeserializeOwned>(params: &Map<String, Value>, name: &str) -> Result<T, ApiError> {
    let value = params.get(name).ok_or_else(|| ApiError::invalid(format!("`{name}` is required")))?;
    serde_json::from_value(value.clone()).map_err(|e| ApiError::invalid(format!("`{name}`: {e}")))
}

fn optional<T: DeserializeOwned>(params: &Map<String, Value>, name: &str) -> Result<Option<T>, ApiError> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => serde_json::from_value(value.clone()).map(Some).map_err(|e| ApiError::invalid(format!("`{name}`: {e}"))),
    }
}

fn from_dll(failure: CallFailure) -> ApiError {
    let message = failure.to_string();
    match failure {
        CallFailure::Rejected(error) => ApiError::new(
            match error.code {
                ErrorCode::UnknownMethod => code::UNKNOWN_METHOD,
                ErrorCode::InvalidParams => code::INVALID_PARAMS,
                ErrorCode::Unavailable => code::UNAVAILABLE,
                ErrorCode::UnsupportedClient => code::UNSUPPORTED_CLIENT,
                ErrorCode::LayoutMissing => code::LAYOUT_MISSING,
                ErrorCode::Internal => code::INTERNAL,
            },
            message,
        ),
        CallFailure::Closed => ApiError::new(code::NOT_CONNECTED, message),
        CallFailure::TimedOut => ApiError::new(code::TIMEOUT, message),
        CallFailure::Malformed(_) => ApiError::new(code::INTERNAL, message),
    }
}

fn failed(error: anyhow::Error) -> ApiError {
    match error.downcast::<CallFailure>() {
        Ok(failure) => from_dll(failure),
        Err(error) => ApiError::new(code::FAILED, format!("{error:#}")),
    }
}
