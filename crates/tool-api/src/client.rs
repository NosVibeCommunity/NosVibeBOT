//! A client of the tool API for tools written in Rust (the feature `client`): it connects,
//! registers, makes calls and hands out the events of what was subscribed to. On tokio.
//!
//! ```no_run
//! use nosvibebot_tool_api::{Permission, client::{Client, Tool}};
//!
//! # async fn example() -> Result<(), nosvibebot_tool_api::client::Error> {
//! let (client, mut events) = Client::connect(nosvibebot_tool_api::client::DEFAULT_URL).await?;
//! // The token of last time, if there is one: without it the player is asked.
//! let token = std::fs::read_to_string("my-tool.token").ok();
//! let tool = Tool { id: "my-tool", name: "My tool", version: "1.0", permissions: &[Permission::GameRead], ui: None };
//! let registered = client.register(&tool, token.as_deref()).await?;
//! if let Some(token) = &registered.token {
//!     std::fs::write("my-tool.token", token).ok();
//! }
//! let clients: serde_json::Value = client.call("clients.list", ()).await?;
//! client.subscribe(nosvibebot_tool_api::Topic::Entities, serde_json::json!({})).await?;
//! while let Some(event) = events.next().await {
//!     println!("{:?} {}", event.topic, event.data);
//! }
//! # Ok(()) }
//! ```

use std::{
    collections::HashMap,
    fmt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use futures_util::{SinkExt, StreamExt, stream::SplitSink};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::{
    net::TcpStream,
    sync::{mpsc, oneshot},
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

use crate::{ApiError, Call, Event, Permission, Register, Registered, Response, Subscribed, Topic, Welcome};

/// Where NosVibeBOT listens unless it was started with [`crate::ADDR_ENV`].
pub const DEFAULT_URL: &str = "ws://127.0.0.1:47800";

/// How many events wait to be taken from [`Events`]; those that come while it is full are
/// thrown away, and counted in the `lost` of the next one.
const EVENTS: usize = 4096;

/// Why something asked of NosVibeBOT did not work.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// NosVibeBOT is not there, or the connection ended.
    Connection(String),
    /// NosVibeBOT answered the call with an error.
    Api(ApiError),
    /// NosVibeBOT answered something else than the caller said it would.
    Shape(serde_json::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connection(why) => write!(f, "no connection to NosVibeBOT: {why}"),
            Self::Api(error) => write!(f, "{}: {}", error.code, error.message),
            Self::Shape(error) => write!(f, "NosVibeBOT answered something unexpected: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl Error {
    /// The code of [`crate::code`] NosVibeBOT answered with, if it answered.
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Api(error) => Some(&error.code),
            _ => None,
        }
    }
}

fn gone(why: impl fmt::Display) -> Error {
    Error::Connection(why.to_string())
}

/// Who a tool says it is, and what it wants to do.
#[derive(Debug, Clone, Copy)]
pub struct Tool<'a> {
    /// Small letters, digits and dashes, starting with a letter.
    pub id: &'a str,
    /// What the player is shown.
    pub name: &'a str,
    pub version: &'a str,
    /// Ask for what the tool uses and no more: the player sees the list.
    pub permissions: &'a [Permission],
    /// The page it shows inside NosVibeBOT's window, with [`Permission::UiEmbed`]:
    /// `http://127.0.0.1:<port>/…`, served by this very process (docs/EMBEDDING.md).
    pub ui: Option<&'a str>,
}

/// The calls that wait for their answer; none once the connection ended, and then no call
/// is added either: it fails at once instead of waiting for an answer that cannot come.
type Waiting = Arc<Mutex<Option<HashMap<u64, oneshot::Sender<Result<Value, ApiError>>>>>>;
type Sink = SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>;

/// A connection to NosVibeBOT. Calls may be made side by side, from several tasks; it ends
/// when the client is dropped.
pub struct Client {
    welcome: Welcome,
    sink: tokio::sync::Mutex<Sink>,
    waiting: Waiting,
    next: AtomicU64,
    reader: tokio::task::JoinHandle<()>,
}

/// The events of everything a [`Client`] subscribed to, in the order they came.
pub struct Events(mpsc::Receiver<Event<'static, Value>>);

impl Events {
    /// The next event; none once the connection ended.
    pub async fn next(&mut self) -> Option<Event<'static, Value>> {
        self.0.recv().await
    }
}

impl Client {
    /// Connects to NosVibeBOT at a URL such as [`DEFAULT_URL`] and reads its welcome.
    pub async fn connect(url: &str) -> Result<(Self, Events), Error> {
        let (socket, _) = connect_async(url).await.map_err(gone)?;
        let (sink, mut source) = socket.split();
        let welcome = loop {
            match source.next().await {
                Some(Ok(Message::Text(text))) => break serde_json::from_str::<Welcome>(&text).map_err(Error::Shape)?,
                Some(Ok(_)) => continue,
                Some(Err(e)) => return Err(gone(e)),
                None => return Err(gone("it closed the connection")),
            }
        };

        let waiting: Waiting = Arc::new(Mutex::new(Some(HashMap::new())));
        let (events, taken) = mpsc::channel(EVENTS);
        let reader = tokio::spawn({
            let waiting = waiting.clone();
            async move {
                let mut lost = 0u64;
                while let Some(Ok(message)) = source.next().await {
                    let text = match message {
                        Message::Text(text) => text,
                        Message::Close(_) => break,
                        _ => continue,
                    };
                    let Ok(frame) = serde_json::from_str::<Value>(&text) else { continue };
                    match frame.get("type").and_then(Value::as_str) {
                        Some(Response::KIND) => {
                            let Ok(response) = serde_json::from_value::<Response>(frame) else { continue };
                            let Some(id) = response.id.as_u64() else { continue };
                            let Some(caller) = waiting.lock().unwrap().as_mut().and_then(|waiting| waiting.remove(&id)) else { continue };
                            let outcome = match response.error {
                                Some(error) => Err(error),
                                None => Ok(response.result.unwrap_or(Value::Null)),
                            };
                            let _ = caller.send(outcome);
                        }
                        Some(kind) if kind == Event::<Value>::KIND => {
                            let Ok(mut event) = serde_json::from_value::<Event<'static, Value>>(frame) else { continue };
                            event.lost += std::mem::take(&mut lost);
                            match events.try_send(event) {
                                Ok(()) => {}
                                Err(mpsc::error::TrySendError::Full(event)) => lost += event.lost + 1,
                                // Nobody takes events: the calls go on all the same.
                                Err(mpsc::error::TrySendError::Closed(_)) => {}
                            }
                        }
                        _ => {}
                    }
                }
                // Whoever still waits is told the connection ended: its sender is dropped.
                waiting.lock().unwrap().take();
            }
        });
        Ok((Self { welcome, sink: tokio::sync::Mutex::new(sink), waiting, next: AtomicU64::new(1), reader }, Events(taken)))
    }

    /// What NosVibeBOT said first: its version, and that of the API it speaks.
    pub fn welcome(&self) -> &Welcome {
        &self.welcome
    }

    /// Says who this tool is, with the token of an earlier time if there is one. Without a
    /// token that still stands, NosVibeBOT asks the player, and this waits for the answer
    /// (up to two minutes). Keep the token the answer carries, if it carries one.
    pub async fn register(&self, tool: &Tool<'_>, token: Option<&str>) -> Result<Registered, Error> {
        let register = Register {
            id: tool.id.to_owned(),
            name: tool.name.to_owned(),
            version: tool.version.to_owned(),
            permissions: tool.permissions.to_vec(),
            token: token.map(str::trim).filter(|token| !token.is_empty()).map(str::to_owned),
            ui: tool.ui.map(str::to_owned),
        };
        self.call("tool.register", register).await
    }

    /// Calls a method of docs/TOOL_API.md. `params` is anything that becomes a JSON object,
    /// or `()` for none.
    pub async fn call<T: DeserializeOwned>(&self, method: &str, params: impl Serialize) -> Result<T, Error> {
        let params = serde_json::to_value(params).map_err(Error::Shape)?;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let call = Call { id: json!(id), method: method.to_owned(), params };
        let text = serde_json::to_string(&call).map_err(Error::Shape)?;
        let (answer, answered) = oneshot::channel();
        self.waiting.lock().unwrap().as_mut().ok_or_else(|| gone("it ended"))?.insert(id, answer);
        // Whether the call is answered, fails, or is given up on (its future dropped), it
        // waits no more.
        let _waits = Waits { waiting: &self.waiting, id };
        self.sink.lock().await.send(Message::text(text)).await.map_err(gone)?;
        let result = answered.await.map_err(|_| gone("it ended before the answer came"))?.map_err(Error::Api)?;
        serde_json::from_value(result).map_err(Error::Shape)
    }

    /// Subscribes to a topic; its events come through [`Events`], carrying the id this
    /// answers. `filters` is the rest of the params (`client`, `direction`, `headers`).
    pub async fn subscribe(&self, topic: Topic, filters: Value) -> Result<u64, Error> {
        let mut params = match filters {
            Value::Object(params) => params,
            Value::Null => serde_json::Map::new(),
            other => return Err(Error::Api(ApiError::invalid(format!("the filters of a subscription are an object, not {other}")))),
        };
        params.insert("topic".into(), json!(topic));
        Ok(self.call::<Subscribed>("subscribe", params).await?.subscription)
    }

    /// Ends a subscription; false if there was none of that id.
    pub async fn unsubscribe(&self, subscription: u64) -> Result<bool, Error> {
        self.call("unsubscribe", json!({ "subscription": subscription })).await
    }
}

/// A call that waits for its answer, until it is dropped.
struct Waits<'a> {
    waiting: &'a Waiting,
    id: u64,
}

impl Drop for Waits<'_> {
    fn drop(&mut self) {
        if let Some(waiting) = self.waiting.lock().unwrap().as_mut() {
            waiting.remove(&self.id);
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.reader.abort();
    }
}
