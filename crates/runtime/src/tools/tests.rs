//! The API as tools see it: every method of the table is carried out, and what the methods
//! answer keeps its shape.

use nosvibebot_configs::bot::BotStatus;
use nosvibebot_game::{
    Bag, ClientInfo, Companion, Entity, EntityChanges, GameState, Map, Player, Skill,
    login::{CharacterSlot, Friend, Screen, Server},
    packets::{Packet, PacketRule},
};
use nosvibebot_gamefiles::CatalogEntry;
use std::sync::Arc;

use nosvibebot_clients::peer::Peer;
use nosvibebot_tool_api::{By, METHODS, Needs, Permission, Png, Registered, Subscribed, SubscriptionInfo, Topic, Version, code};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::{Caller, hub::Granted, methods};
use crate::{
    runtime::Runtime,
    testing::{Folder, runtime},
    views::{BotView, ClientPing, Update},
};

/// A connection of this very program, which has not said who it is.
fn stranger(runtime: &Runtime) -> Caller {
    let (outbox, _) = mpsc::channel(16);
    let peer = Peer { pid: std::process::id(), path: std::env::current_exe().unwrap() };
    Caller { connection: runtime.tools.connect(outbox), peer }
}

/// A connection of a tool the player allowed these permissions.
fn tool(runtime: &Runtime, permissions: &[Permission]) -> Caller {
    let caller = stranger(runtime);
    runtime.tools.grant(caller.connection, Granted { tool: "test".into(), permissions: permissions.to_vec(), page: None });
    caller
}

/// A connection of a tool that may do everything.
fn trusted(runtime: &Runtime) -> Caller {
    tool(runtime, &Permission::ALL)
}

#[tokio::test]
async fn every_method_of_the_table_is_carried_out() {
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let caller = trusted(&runtime);
    for method in METHODS {
        // Without a game client most of them fail, but each for a reason of its own.
        let outcome = methods::call(&runtime, &caller, method.name, Value::Null).await;
        let code = outcome.as_ref().err().map(|error| error.code.as_ref());
        assert!(!matches!(code, Some(code::UNKNOWN_METHOD | code::INTERNAL)), "{}: {outcome:?}", method.name);
        if method.by == By::Game {
            assert_eq!(code, Some(code::NOT_CONNECTED), "{} needs a connected client", method.name);
        }
    }
}

#[tokio::test]
async fn a_method_that_is_not_in_the_table_is_unknown() {
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let caller = trusted(&runtime);
    for name in ["player.fly", "Player.Walk", ""] {
        let error = methods::call(&runtime, &caller, name, Value::Null).await.unwrap_err();
        assert_eq!(error.code, code::UNKNOWN_METHOD, "{name}");
    }
}

#[tokio::test]
async fn the_api_lists_its_methods_and_its_version() {
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let caller = trusted(&runtime);
    let listed: Vec<String> = serde_json::from_value(methods::call(&runtime, &caller, "api.methods", Value::Null).await.unwrap()).unwrap();
    let mut expected: Vec<&str> = METHODS.iter().map(|method| method.name).collect();
    expected.sort_unstable();
    assert_eq!(listed, expected);

    let version = methods::call(&runtime, &caller, "api.version", json!({})).await.unwrap();
    assert_eq!(version, json!({ "app": crate::VERSION, "api": nosvibebot_tool_api::API_VERSION }));
    assert_eq!(methods::call(&runtime, &caller, "clients.list", Value::Null).await.unwrap(), json!([]));
}

#[tokio::test]
async fn a_tool_that_did_not_say_who_it_is_is_answered_nothing_of_the_game() {
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let caller = stranger(&runtime);
    for method in METHODS {
        let outcome = methods::call(&runtime, &caller, method.name, Value::Null).await;
        let code = outcome.as_ref().err().map(|error| error.code.to_string());
        match method.needs {
            Needs::Nothing => assert_ne!(code.as_deref(), Some(code::UNREGISTERED), "{}", method.name),
            _ => assert_eq!(code.as_deref(), Some(code::UNREGISTERED), "{}", method.name),
        }
    }
}

#[tokio::test]
async fn a_tool_does_what_it_was_allowed_and_no_more() {
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let caller = tool(&runtime, &[Permission::GameRead]);
    let code_of = |outcome: Result<Value, nosvibebot_tool_api::ApiError>| outcome.err().map(|error| error.code.to_string());

    // What it was allowed is tried (and fails for want of a game); the rest is refused before that.
    let read = methods::call(&runtime, &caller, "player.get", Value::Null).await;
    assert_eq!(code_of(read).as_deref(), Some(code::NOT_CONNECTED));
    for method in ["packets.send", "player.walk", "clients.inject", "bot.start", "login.logout", "packets.block"] {
        let refused = methods::call(&runtime, &caller, method, json!({ "direction": "sent", "text": "say hi" })).await;
        assert_eq!(code_of(refused).as_deref(), Some(code::FORBIDDEN), "{method}");
    }
    // Every method that takes a permission is refused a tool without it.
    let nothing = tool(&runtime, &[]);
    for method in METHODS {
        if let Needs::Permission(_) = method.needs {
            let refused = methods::call(&runtime, &nothing, method.name, Value::Null).await;
            assert_eq!(code_of(refused).as_deref(), Some(code::FORBIDDEN), "{}", method.name);
        }
    }

    // A topic takes the permission of what it tells.
    let packets = methods::call(&runtime, &caller, "subscribe", json!({ "topic": "packets" })).await;
    assert_eq!(code_of(packets).as_deref(), Some(code::FORBIDDEN));
    let bot = methods::call(&runtime, &caller, "subscribe", json!({ "topic": "bot" })).await;
    assert_eq!(code_of(bot).as_deref(), Some(code::FORBIDDEN));
    methods::call(&runtime, &caller, "subscribe", json!({ "topic": "entities" })).await.unwrap();
    methods::call(&runtime, &nothing, "subscribe", json!({ "topic": "clients" })).await.unwrap();
}

#[tokio::test]
async fn a_subscription_checked_before_the_player_took_it_back_is_not_added_after() {
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let caller = tool(&runtime, &[Permission::PacketsRead]);
    let checked = runtime.tools.granted(caller.connection).unwrap();
    let subscription = || super::hub::Subscription { topic: super::hub::Topic::Clients, client: None };

    // Another tool, or this one with less, while the subscription was on its way.
    let other = tool(&runtime, &[]);
    let less = runtime.tools.granted(other.connection).unwrap();
    assert_eq!(runtime.tools.subscribe(caller.connection, &less, subscription(), None), None);
    assert!(runtime.tools.subscribe(caller.connection, &checked, subscription(), None).is_some());

    // Taken back while the subscription was on its way: it is not added, and the
    // connection is done. It is not let in again, and is told to close.
    runtime.tools.revoke("test");
    assert_eq!(runtime.tools.subscribe(caller.connection, &checked, subscription(), None), None);
    assert!(runtime.tools.subscriptions(caller.connection).is_empty());
    assert!(!runtime.tools.grant(caller.connection, checked.clone()));
    assert!(runtime.tools.closing(caller.connection).unwrap().revoked());
}

#[tokio::test]
async fn a_tool_is_told_of_a_change_to_the_clients_only_when_it_sees_it() {
    use nosvibebot_game::{
        ClientInfo, ClientStatus,
        packets::{PacketDirection, PacketRule},
    };
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let (outbox, mut inbox) = mpsc::channel(16);
    let connection = runtime.tools.connect(outbox);
    let granted = Granted { tool: "test".into(), permissions: vec![], page: None };
    runtime.tools.grant(connection, granted.clone());
    let subscription = super::hub::Subscription { topic: super::hub::Topic::Clients, client: None };
    let id = runtime.tools.subscribe(connection, &granted, subscription, None).unwrap();

    let mut client = ClientInfo {
        id: "1-2".into(),
        pid: 1,
        title: "NosTale".into(),
        status: ClientStatus::Ready,
        error: None,
        game: None,
        bot_running: false,
        blocked_packets: vec![],
        layout: Default::default(),
        integrity: Default::default(),
    };
    runtime.tools.first_clients(connection, id, std::slice::from_ref(&client));
    assert!(inbox.try_recv().is_ok(), "the list as it is, at once");
    // What it may not see changes: it is told nothing, not even that something did.
    client.bot_running = true;
    client.blocked_packets.push(PacketRule { direction: PacketDirection::Received, header: "spk".into() });
    runtime.tools.clients(std::slice::from_ref(&client));
    assert!(inbox.try_recv().is_err());
    // What it sees changes: it is told.
    client.status = ClientStatus::Connected;
    runtime.tools.clients(std::slice::from_ref(&client));
    let told: Value = serde_json::from_str(&inbox.try_recv().unwrap()).unwrap();
    assert_eq!(told["data"][0]["status"], json!("connected"));
    assert_eq!(told["data"][0].get("botRunning"), None);

    // A second subscription sees a change before it is published: the first is told all the same.
    let again = super::hub::Subscription { topic: super::hub::Topic::Clients, client: None };
    let second = runtime.tools.subscribe(connection, &granted, again, None).unwrap();
    client.status = ClientStatus::Ready;
    runtime.tools.first_clients(connection, second, std::slice::from_ref(&client));
    let first: Value = serde_json::from_str(&inbox.try_recv().unwrap()).unwrap();
    assert_eq!(first["subscription"], json!(second));
    runtime.tools.clients(std::slice::from_ref(&client));
    let told: Value = serde_json::from_str(&inbox.try_recv().unwrap()).unwrap();
    assert_eq!((&told["subscription"], &told["data"][0]["status"]), (&json!(id), &json!("ready")));
    assert!(inbox.try_recv().is_err(), "the second is not told again");
}

#[tokio::test]
async fn after_a_no_the_program_is_refused_for_a_while_whatever_id_it_asks_as() {
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let _window = runtime.answer_tools();
    let caller = stranger(&runtime);
    let answer = async { runtime.answer_tool(asked(&runtime).await.request, false).unwrap() };
    let (outcome, ()) = tokio::join!(methods::call(&runtime, &caller, "tool.register", json!({ "id": "first", "name": "First" })), answer);
    assert_eq!(outcome.unwrap_err().code, code::DENIED);

    // Another id, the same program: no question.
    let other = methods::call(&runtime, &caller, "tool.register", json!({ "id": "second", "name": "Second" })).await.unwrap_err();
    assert_eq!(other.code, code::DENIED);
    assert!(other.message.contains("a moment ago"), "{}", other.message);
    assert!(matches!(runtime.tools_update(), Update::Tools { requests, .. } if requests.is_empty()));
}

#[tokio::test]
async fn a_removal_that_could_not_be_kept_closes_the_tool_and_can_be_tried_again() {
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let _window = runtime.answer_tools();
    let plotter = |token: Option<&str>| json!({ "id": "plotter", "name": "Plotter", "permissions": ["game.read"], "token": token });
    let (first, outcome, _) = register(&runtime, plotter(None), true).await;
    let token = outcome.unwrap().token.unwrap();

    // tools.json cannot be written: its draft is a folder.
    let draft = folder.0.join("tools.json.tmp");
    std::fs::create_dir(&draft).unwrap();
    assert!(runtime.forget_tool("plotter").is_err());
    // It ends at once all the same, and its token lets nobody in.
    assert_eq!(methods::call(&runtime, &first, "clients.list", Value::Null).await.unwrap_err().code, code::UNREGISTERED);
    let (_, _, request) = register(&runtime, plotter(Some(&token)), false).await;
    assert_eq!(request.again.as_deref(), Some("It does not have the token it was given."));
    // It is still listed, as it is still in the file: the player can remove it again.
    assert!(matches!(runtime.tools_update(), Update::Tools { tools, .. } if tools.len() == 1));

    std::fs::remove_dir(&draft).unwrap();
    runtime.forget_tool("plotter").unwrap();
    assert!(matches!(runtime.tools_update(), Update::Tools { tools, .. } if tools.is_empty()));
    assert!(!std::fs::read_to_string(folder.0.join("tools.json")).unwrap().contains("plotter"));
}

#[tokio::test]
async fn an_approval_the_player_gave_before_removing_a_tool_is_not_kept_after() {
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let _window = runtime.answer_tools();
    let (_, outcome, _) = register(&runtime, json!({ "id": "first", "name": "First" }), true).await;
    outcome.unwrap();

    let caller = stranger(&runtime);
    let answer = async {
        let request = asked(&runtime).await;
        // Allowed, and then another tool removed, before the approval was kept.
        runtime.answer_tool(request.request, true).unwrap();
        runtime.forget_tool("first").unwrap();
    };
    let (outcome, ()) =
        tokio::join!(methods::call(&runtime, &caller, "tool.register", json!({ "id": "second", "name": "Second" })), answer);
    assert_eq!(outcome.unwrap_err().code, code::DENIED);
    assert!(matches!(runtime.tools_update(), Update::Tools { tools, requests } if tools.is_empty() && requests.is_empty()));
}

/// The request of the one tool that asks right now, once it does.
async fn asked(runtime: &Runtime) -> crate::views::ToolRequest {
    for _ in 0..500 {
        if let Update::Tools { mut requests, .. } = runtime.tools_update()
            && let Some(request) = requests.pop()
        {
            return request;
        }
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    }
    panic!("no tool asked")
}

/// Registers as `plotter` on a connection of its own while the player answers `allow`.
async fn register(runtime: &Arc<Runtime>, params: Value, allow: bool) -> (Caller, Result<Registered, String>, crate::views::ToolRequest) {
    let caller = stranger(runtime);
    let answer = async {
        let request = asked(runtime).await;
        runtime.answer_tool(request.request, allow).unwrap();
        request
    };
    let (outcome, request) = tokio::join!(methods::call(runtime, &caller, "tool.register", params), answer);
    let outcome = outcome.map(|value| serde_json::from_value(value).unwrap()).map_err(|error| error.code.to_string());
    // As if a minute had passed: what follows asks anew.
    runtime.tool_book.forgive();
    (caller, outcome, request)
}

#[tokio::test]
async fn the_player_allows_a_tool_once_and_its_token_lets_it_in_after() {
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let plotter = |permissions: Value, token: Option<&str>| json!({ "id": "plotter", "name": "Plotter", "version": "1.0", "permissions": permissions, "token": token });

    // Nobody is there to be asked: it is refused, and told why.
    let nobody = stranger(&runtime);
    let refused = methods::call(&runtime, &nobody, "tool.register", plotter(json!(["game.read"]), None)).await.unwrap_err();
    assert_eq!(refused.code, code::DENIED);

    let _window = runtime.answer_tools();
    // The player says no: nothing is kept, and it may do nothing.
    let (denied, outcome, request) = register(&runtime, plotter(json!(["game.read"]), None), false).await;
    assert_eq!(outcome, Err(code::DENIED.to_owned()));
    assert_eq!((request.name.as_str(), request.pid, &request.again), ("Plotter", std::process::id(), &None));
    assert_eq!(request.path, std::env::current_exe().unwrap().display().to_string());
    assert_eq!(request.permissions, ["game.read"]);
    assert!(methods::call(&runtime, &denied, "clients.list", Value::Null).await.is_err());

    // A program the player just said no to does not get to ask again at once.
    {
        let (pushy, answer) = (stranger(&runtime), async {
            let request = asked(&runtime).await;
            runtime.answer_tool(request.request, false).unwrap();
        });
        let (first, ()) = tokio::join!(methods::call(&runtime, &pushy, "tool.register", plotter(json!([]), None)), answer);
        assert_eq!(first.unwrap_err().code, code::DENIED);
        let again = methods::call(&runtime, &stranger(&runtime), "tool.register", plotter(json!([]), None)).await.unwrap_err();
        assert!(again.code == code::DENIED && again.message.contains("a moment ago"), "{again:?}");
        assert!(matches!(runtime.tools_update(), Update::Tools { requests, .. } if requests.is_empty()));
        runtime.tool_book.forgive();
    }

    // The player says yes: it is given a token, and is let in.
    let (first, outcome, _) = register(&runtime, plotter(json!(["packets.read", "game.read", "game.read"]), None), true).await;
    let registered = outcome.unwrap();
    assert_eq!(registered.permissions, [Permission::GameRead, Permission::PacketsRead]);
    let token = registered.token.expect("a new token");
    methods::call(&runtime, &first, "clients.list", Value::Null).await.unwrap();
    assert!(!std::fs::read_to_string(folder.0.join("tools.json")).unwrap().contains(&token), "only a hash of the token is kept");
    assert!(matches!(runtime.tools_update(), Update::Tools { tools, .. } if tools.len() == 1 && tools[0].connected));

    // With the token it is let in without a question, here and after a restart, with what it asks for.
    let again = stranger(&runtime);
    let quiet = methods::call(&runtime, &again, "tool.register", plotter(json!(["game.read"]), Some(&token))).await.unwrap();
    assert_eq!(quiet, json!({ "permissions": ["game.read"] }));
    assert_eq!(methods::call(&runtime, &again, "subscribe", json!({ "topic": "packets" })).await.unwrap_err().code, code::FORBIDDEN);
    let restarted = crate::testing::runtime(&folder);
    let later = stranger(&restarted);
    methods::call(&restarted, &later, "tool.register", plotter(json!(["game.read", "packets.read"]), Some(&token))).await.unwrap();

    // More than it was allowed, or a token that is not its own: the player is asked again.
    let (_, outcome, request) = register(&runtime, plotter(json!(["game.read", "packets.send"]), Some(&token)), false).await;
    assert_eq!(outcome, Err(code::DENIED.to_owned()));
    assert_eq!(request.again.as_deref(), Some("It asks for more than it was allowed."));
    let (_, _, request) = register(&runtime, plotter(json!(["game.read"]), Some("guessed")), false).await;
    assert_eq!(request.again.as_deref(), Some("It does not have the token it was given."));
    // Refusing that took nothing from what was allowed before.
    methods::call(&runtime, &first, "clients.list", Value::Null).await.unwrap();

    // What the player takes back ends at once, and the token with it; the connection is told to close.
    let closing = runtime.tools.closing(first.connection).unwrap();
    runtime.forget_tool("plotter").unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(1), closing.notify.notified()).await.expect("told to close");
    assert!(closing.revoked());
    assert_eq!(methods::call(&runtime, &first, "clients.list", Value::Null).await.unwrap_err().code, code::UNREGISTERED);
    let (_, outcome, request) = register(&runtime, plotter(json!(["game.read"]), Some(&token)), false).await;
    assert_eq!((outcome, request.again), (Err(code::DENIED.to_owned()), None));
    assert!(runtime.forget_tool("plotter").is_err());
}

#[tokio::test]
async fn a_tool_sees_of_the_clients_what_it_may() {
    use nosvibebot_game::{
        ClientInfo, ClientStatus,
        packets::{PacketDirection, PacketRule},
    };
    let game = serde_json::from_value(json!({
        "player": {
            "id": 7, "name": "Hero", "class": "archer", "level": 50, "heroLevel": 0,
            "hp": { "percent": 80 }, "mp": { "percent": 60 }, "position": { "x": 10, "y": 10 },
            "direction": 0, "speed": 10, "isGm": false, "isResting": false, "gold": 1234
        },
        "map": { "id": 1, "name": "NosVille", "width": 100, "height": 100, "portals": [] }
    }))
    .unwrap();
    let client = ClientInfo {
        id: "1-2".into(),
        pid: 1,
        title: "NosTale".into(),
        status: ClientStatus::Connected,
        error: None,
        game: Some(game),
        bot_running: true,
        blocked_packets: vec![PacketRule { direction: PacketDirection::Received, header: "spk".into() }],
        layout: Default::default(),
        integrity: Default::default(),
    };
    let seen = |permissions: &[Permission]| super::hub::for_tool(std::slice::from_ref(&client), permissions).remove(0);
    let bare = seen(&[]);
    assert!(bare.game.is_none() && !bare.bot_running && bare.blocked_packets.is_empty());
    assert_eq!((bare.id.as_str(), bare.status), ("1-2", ClientStatus::Connected));
    // Each permission shows what is its own, and nothing else.
    let read = seen(&[Permission::GameRead]);
    assert!(read.game.is_some() && !read.bot_running && read.blocked_packets.is_empty());
    let bot = seen(&[Permission::BotRead]);
    assert!(bot.game.is_none() && bot.bot_running && bot.blocked_packets.is_empty());
    let block = seen(&[Permission::PacketsBlock]);
    assert!(block.game.is_none() && !block.bot_running && !block.blocked_packets.is_empty());
    assert_eq!(seen(&Permission::ALL), client);
}

#[tokio::test]
async fn one_tool_asks_once_at_a_time() {
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let _window = runtime.answer_tools();
    let (first, second) = (stranger(&runtime), stranger(&runtime));
    let params = json!({ "id": "plotter", "name": "Plotter" });
    let asking = methods::call(&runtime, &first, "tool.register", params.clone());
    let meanwhile = async {
        let request = asked(&runtime).await;
        // Another connection that says it is the same tool is not asked about while it waits.
        let other = methods::call(&runtime, &second, "tool.register", params.clone()).await.unwrap_err();
        assert_eq!(other.code, code::DENIED);
        runtime.answer_tool(request.request, true).unwrap();
    };
    let (outcome, ()) = tokio::join!(asking, meanwhile);
    outcome.unwrap();
    // A connection is one tool: it does not register again.
    assert_eq!(methods::call(&runtime, &first, "tool.register", params).await.unwrap_err().code, code::INVALID_PARAMS);
}

#[tokio::test]
async fn a_tool_that_leaves_no_longer_asks() {
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let _window = runtime.answer_tools();
    let caller = stranger(&runtime);
    let params = json!({ "id": "plotter", "name": "Plotter" });
    let asking = methods::call(&runtime, &caller, "tool.register", params.clone());
    let leaving = async {
        asked(&runtime).await;
        // It may not ask twice at once.
        assert_eq!(methods::call(&runtime, &caller, "tool.register", params.clone()).await.unwrap_err().code, code::INVALID_PARAMS);
        runtime.tool_gone(caller.connection);
    };
    let (outcome, ()) = tokio::join!(asking, leaving);
    assert_eq!(outcome.unwrap_err().code, code::DENIED);
    assert!(matches!(runtime.tools_update(), Update::Tools { tools, requests } if tools.is_empty() && requests.is_empty()));
}

#[tokio::test]
async fn a_tool_says_about_itself_only_what_a_tool_can_say() {
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let _window = runtime.answer_tools();
    let caller = stranger(&runtime);
    for params in [
        json!({ "name": "No id" }),
        json!({ "id": "Plotter", "name": "Capital" }),
        json!({ "id": "9lives", "name": "Digit first" }),
        json!({ "id": "../x", "name": "A path" }),
        json!({ "id": "plotter", "name": "  " }),
        json!({ "id": "plotter", "name": "Two\nlines" }),
        json!({ "id": "plotter", "name": "Reversed \u{202E}rettolp" }),
        json!({ "id": "plotter", "name": "Plotter", "version": "1\u{2028}2" }),
        json!({ "id": "plotter", "name": "Plotter", "permissions": ["files.read"] }),
    ] {
        let error = methods::call(&runtime, &caller, "tool.register", params.clone()).await.unwrap_err();
        assert_eq!(error.code, code::INVALID_PARAMS, "{params}");
    }
}

/// The methods that answer without a game: what they really answer has the shape the
/// golden file is held to.
#[tokio::test]
async fn what_is_answered_without_a_game_has_the_shape_it_is_said_to_have() {
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let caller = trusted(&runtime);
    for method in ["api.version", "api.methods", "clients.list", "subscriptions"] {
        let answer = methods::call(&runtime, &caller, method, Value::Null).await.unwrap_or_else(|error| panic!("{method}: {error:?}"));
        shape_of(method).check(method, &answer);
    }
}

/// What a value must be to be the answer of a method.
enum Shape {
    Null,
    Bool,
    Number,
    /// A value of a type: read as one and written again, it is what it was.
    Of(fn(&Value) -> Result<Value, serde_json::Error>),
}

fn of<T: Serialize + DeserializeOwned>() -> Shape {
    Shape::Of(|value| serde_json::to_value(serde_json::from_value::<T>(value.clone())?))
}

impl Shape {
    fn check(&self, what: &str, value: &Value) {
        match self {
            Self::Null => assert!(value.is_null(), "{what} answers nothing"),
            Self::Bool => assert!(value.is_boolean(), "{what} answers yes or no"),
            Self::Number => assert!(value.is_u64(), "{what} answers a count"),
            Self::Of(through) => {
                let written = through(value).unwrap_or_else(|error| panic!("{what}: {error}"));
                assert_eq!(&written, value, "{what} is no longer written as crates/runtime/src/tools/golden/results.json has it");
            }
        }
    }
}

/// What each method answers.
fn shape_of(method: &str) -> Shape {
    match method {
        "api.version" => of::<Version>(),
        "api.methods" => of::<Vec<String>>(),
        "tool.register" => of::<Registered>(),
        "clients.list" => of::<Vec<ClientInfo>>(),
        "clients.get" | "clients.inject" => of::<ClientInfo>(),
        "clients.ping" => of::<ClientPing>(),
        "game.get" => of::<Option<GameState>>(),
        "player.get" => of::<Player>(),
        "map.get" => of::<Map>(),
        "entities.list" | "entities.players" | "entities.monsters" | "entities.npcs" | "entities.items" => of::<Vec<Entity>>(),
        "entities.get" => of::<Entity>(),
        "inventory.get" => of::<Vec<Bag>>(),
        "skills.list" => of::<Vec<Skill>>(),
        "companions.list" => of::<Vec<Companion>>(),
        "companions.walk" | "companions.attack" => Shape::Number,
        "login.screen" => of::<Screen>(),
        "login.servers" => of::<Vec<Server>>(),
        "login.characters" => of::<Vec<CharacterSlot>>(),
        "friends.list" => of::<Vec<Friend>>(),
        "packets.blocked" => of::<Vec<PacketRule>>(),
        "catalog.search" => of::<Vec<CatalogEntry>>(),
        "images.get" => of::<Png>(),
        "bot.get" => of::<BotView>(),
        "subscribe" => of::<Subscribed>(),
        "subscriptions" => of::<Vec<SubscriptionInfo>>(),
        "player.walk" | "bot.stop" | "unsubscribe" => Shape::Bool,
        "player.stop"
        | "player.pickUp"
        | "player.collect"
        | "player.target"
        | "player.rest"
        | "inventory.use"
        | "skills.use"
        | "companions.useSkill"
        | "login.selectServer"
        | "login.selectCharacter"
        | "login.logout"
        | "friends.joinMiniland"
        | "packets.send"
        | "packets.block"
        | "bot.start" => Shape::Null,
        other => panic!("`{other}` is a method of the table: say here what it answers, and add an answer to the golden file"),
    }
}

/// What the events of each topic carry.
fn event_shape_of(topic: Topic) -> Shape {
    match topic {
        Topic::Packets => of::<Packet>(),
        Topic::Clients => of::<Vec<ClientInfo>>(),
        Topic::Bot => of::<BotStatus>(),
        // `kind` says whether it is the whole map or what changed on it; the rest is that.
        Topic::Entities => Shape::Of(|value| {
            let mut written = serde_json::to_value(serde_json::from_value::<EntityChanges>(value.clone())?)?;
            written["kind"] = value["kind"].clone();
            Ok(written)
        }),
    }
}

/// The golden file holds an answer of every method, with everything such an answer can
/// carry. A type that is renamed, loses a field or writes one differently no longer reads
/// and writes it as it is there: the API changed, which tools notice. If it was meant,
/// change the file with it, docs/TOOL_API.md too, and think of `API_VERSION`.
///
/// What it holds is the types, not the handlers: that a method answers with the type
/// `shape_of` names for it is not checked here, since most of them need a game to answer
/// at all. The dispatch tests above cover those that do not.
#[test]
fn what_the_methods_answer_keeps_its_shape() {
    let golden: Value = serde_json::from_str(include_str!("golden/results.json")).unwrap();
    let results = golden["results"].as_object().unwrap();

    let mut listed: Vec<&str> = METHODS.iter().map(|method| method.name).collect();
    listed.sort_unstable();
    let mut answered: Vec<&str> = results.keys().map(String::as_str).collect();
    answered.sort_unstable();
    assert_eq!(answered, listed, "the golden file has an answer of every method, and of no other");

    for (method, result) in results {
        shape_of(method).check(method, result);
    }

    let events = golden["events"].as_object().unwrap();
    assert_eq!(events.len(), Topic::ALL.len());
    for topic in Topic::ALL {
        event_shape_of(topic).check(&format!("an event of `{}`", topic.name()), &events[topic.name()]);
    }
}

/// The events of `entities` as the hub sends them carry what the golden file says they do.
#[test]
fn entity_events_say_what_kind_they_are() {
    let golden: Value = serde_json::from_str(include_str!("golden/results.json")).unwrap();
    let changes: EntityChanges = serde_json::from_value(golden["events"]["entities"].clone()).unwrap();
    assert_eq!(super::hub::changes_event(&changes), golden["events"]["entities"]);
    let all = super::hub::all_event(&changes.updated);
    assert_eq!(all, json!({ "kind": "all", "entities": golden["events"]["entities"]["updated"] }));
}

/// The whole way: a tool written with the client of the tool API, over a socket.
mod over_a_socket {
    use nosvibebot_tool_api::{
        Permission, Topic,
        client::{Client, Tool},
        code,
    };
    use serde_json::{Value, json};
    use tokio::net::TcpListener;

    use super::asked;
    use crate::testing::{Folder, runtime};

    #[tokio::test(flavor = "multi_thread")]
    async fn a_tool_connects_registers_and_is_held_to_what_it_was_allowed() {
        let folder = Folder::new();
        let runtime = runtime(&folder);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(super::super::serve_on(runtime.clone(), listener));
        let _window = runtime.answer_tools();

        let (client, mut events) = Client::connect(&url).await.unwrap();
        assert_eq!(client.welcome().api, nosvibebot_tool_api::API_VERSION);
        // Before it said who it is, it is answered nothing of the game.
        let early = client.call::<Value>("clients.list", ()).await.unwrap_err();
        assert_eq!(early.code(), Some(code::UNREGISTERED));

        let tool = Tool { id: "watcher", name: "Watcher", version: "0.1", permissions: &[Permission::GameRead], ui: None };
        let answer = async {
            let request = asked(&runtime).await;
            // Windows names the program at the other end: this test.
            assert_eq!(request.pid, std::process::id());
            assert_eq!(request.path, std::env::current_exe().unwrap().display().to_string());
            runtime.answer_tool(request.request, true).unwrap();
        };
        let (registered, ()) = tokio::join!(client.register(&tool, None), answer);
        let token = registered.unwrap().token.expect("a token");

        assert_eq!(client.call::<Value>("clients.list", ()).await.unwrap(), json!([]));
        let refused = client.call::<Value>("packets.send", json!({ "direction": "sent", "text": "say hi" })).await.unwrap_err();
        assert_eq!(refused.code(), Some(code::FORBIDDEN));
        assert_eq!(client.subscribe(Topic::Packets, json!({})).await.unwrap_err().code(), Some(code::FORBIDDEN));

        // What it subscribed to comes as events: the clients, at once.
        let subscription = client.subscribe(Topic::Clients, json!({})).await.unwrap();
        let event = events.next().await.unwrap();
        assert_eq!((event.subscription, event.topic, event.data), (subscription, Topic::Clients, json!([])));
        assert!(client.unsubscribe(subscription).await.unwrap());

        // The next time, the token lets it in without a question.
        let (again, _) = Client::connect(&url).await.unwrap();
        let quiet = again.register(&tool, Some(&token)).await.unwrap();
        assert_eq!((quiet.permissions, quiet.token), (vec![Permission::GameRead], None));

        // What the player takes back closes its connections: a call says so instead of waiting.
        runtime.forget_tool("watcher").unwrap();
        let closed = client.call::<Value>("clients.list", ()).await.unwrap_err();
        assert!(matches!(closed, nosvibebot_tool_api::client::Error::Connection(_)), "{closed:?}");
        assert!(matches!(again.call::<Value>("api.version", ()).await, Err(nosvibebot_tool_api::client::Error::Connection(_))));
        assert!(events.next().await.is_none(), "no event comes after it");
        server.abort();
    }
}

mod listening {
    use super::super::{is_local_origin, loopback_only};

    #[test]
    fn listens_on_this_machine_only() {
        let resolved = |address: &str| vec![address.parse().unwrap()];
        for address in ["127.0.0.1:47800", "[::1]:47800", "127.0.0.2:1"] {
            assert!(loopback_only(address, &resolved(address)).is_ok(), "{address}");
        }
        for address in ["0.0.0.0:47800", "192.168.1.10:47800", "[::]:47800"] {
            assert!(loopback_only(address, &resolved(address)).is_err(), "{address}");
        }
        // A name that leads here and elsewhere is refused as a whole, and so is one that leads nowhere.
        assert!(loopback_only("both:1", &["127.0.0.1:1".parse().unwrap(), "10.0.0.1:1".parse().unwrap()]).is_err());
        assert!(loopback_only("nothing:1", &[]).is_err());
    }

    #[test]
    fn lets_in_pages_of_this_machine_only() {
        for origin in ["http://localhost:5173", "http://tauri.localhost", "http://127.0.0.1:8080", "http://[::1]:3000", "http://[::1]"] {
            assert!(is_local_origin(origin), "{origin}");
        }
        for origin in ["https://example.com", "http://localhost.example.com", "null", "file://", "http://127.0.0.2"] {
            assert!(!is_local_origin(origin), "{origin}");
        }
    }
}

#[tokio::test]
async fn a_tool_shows_a_page_only_of_its_own_on_127_0_0_1() {
    let folder = Folder::new();
    let runtime = runtime(&folder);
    let _window = runtime.answer_tools();
    // This test process stands for the tool: it listens on the port of its page.
    let served = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = served.local_addr().unwrap().port();
    let page = format!("http://127.0.0.1:{port}/tool");
    let painter = |ui: &str, permissions: Value| json!({ "id": "painter", "name": "Painter", "permissions": permissions, "ui": ui });

    // Refused before anybody is asked: no permission for it, not 127.0.0.1, not a port of its own.
    let refused = |params: Value| {
        let runtime = &runtime;
        async move { methods::call(runtime, &stranger(runtime), "tool.register", params).await.unwrap_err() }
    };
    let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    for (ui, permissions) in [
        (page.as_str(), json!([])),
        (&format!("http://localhost:{port}/"), json!(["ui.embed"])),
        (&format!("https://127.0.0.1:{port}/"), json!(["ui.embed"])),
        (&format!("http://user@127.0.0.1:{port}/"), json!(["ui.embed"])),
        ("http://127.0.0.1/", json!(["ui.embed"])),
        (&format!("http://127.0.0.1:{nobody}/"), json!(["ui.embed"])),
        ("not a url", json!(["ui.embed"])),
    ] {
        let error = refused(painter(ui, permissions)).await;
        assert_eq!(error.code, code::INVALID_PARAMS, "{ui}: {}", error.message);
    }
    assert!(matches!(runtime.tools_update(), Update::Tools { requests, .. } if requests.is_empty()));

    // Its own port: the player is asked, and the page is there while the tool is.
    let (caller, outcome, request) = register(&runtime, painter(&page, json!(["ui.embed"])), true).await;
    outcome.unwrap();
    assert_eq!(request.permissions, ["ui.embed"]);
    assert!(matches!(runtime.tools_update(), Update::Tools { tools, .. } if tools[0].page == Some(caller.connection)));
    assert_eq!(runtime.tool_page("painter").unwrap(), (page.clone(), caller.connection));
    // Not served any more: not shown, though the tool is still connected.
    drop(served);
    assert!(runtime.tool_page("painter").is_err());
    // Gone: no page at all.
    runtime.tool_gone(caller.connection);
    assert!(matches!(runtime.tools_update(), Update::Tools { tools, .. } if tools[0].page.is_none()));
    assert!(runtime.tool_page("painter").is_err());
    assert!(runtime.tool_page("nobody").is_err());
}
