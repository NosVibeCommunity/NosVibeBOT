//! The tool API: a websocket on this machine through which programs of the user's own (their
//! "tools") use NosVibeBOT — list the game clients, read the game, act in it, and follow its
//! packets. Every message is one JSON text frame. docs/TOOL_API.md describes all of it.
//!
//! * [`hub`] keeps the connected tools and their subscriptions, and fans events out.
//! * [`book`] keeps which tools the player allowed, and asks about those that are new.
//! * [`methods`] carries out the calls, each for a tool that was allowed what it takes.

pub mod book;
pub mod hub;
pub(crate) mod methods;
#[cfg(test)]
mod tests;

use std::{net::SocketAddr, sync::Arc, time::Duration};

use anyhow::{Context, Result, ensure};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::{
    net::{TcpListener, TcpStream, lookup_host},
    sync::{Semaphore, mpsc},
};
use tokio_tungstenite::{
    accept_hdr_async,
    tungstenite::{
        Message,
        handshake::server::{ErrorResponse, Request as Handshake, Response},
        http::StatusCode,
    },
};

use nosvibebot_clients::peer::{self, Peer};
use nosvibebot_tool_api::{self as wire, ADDR_ENV, ApiError, Call, DEFAULT_ADDR, MAX_MESSAGE_BYTES, Welcome, code};

use crate::runtime::Runtime;

pub use book::ToolBook;
pub use hub::ToolHub;

/// How long a connection has to become a websocket.
const HANDSHAKE: Duration = Duration::from_secs(10);
/// How many calls of one connection run at once; the next is read once one of them is done.
const CALLS_AT_ONCE: usize = 64;

/// Who a call comes from: a connection, and the process at its other end as Windows names it.
pub(crate) struct Caller {
    pub connection: u64,
    pub peer: Peer,
}

/// The address the tool API listens on.
pub fn address() -> String {
    std::env::var(ADDR_ENV).unwrap_or_else(|_| DEFAULT_ADDR.into())
}

/// Accepts tools forever, each connection on a task of its own.
pub async fn serve(runtime: Arc<Runtime>) -> Result<()> {
    let address = address();
    let addresses: Vec<SocketAddr> =
        lookup_host(&address).await.with_context(|| format!("{address} is not an address to listen on"))?.collect();
    loopback_only(&address, &addresses)?;
    let listener = TcpListener::bind(addresses.as_slice()).await.with_context(|| format!("cannot listen on {address}"))?;
    tracing::info!("tool API listening on ws://{address}");
    serve_on(runtime, listener).await
}

/// Accepts the tools that connect to a listener, which listens on this machine only.
pub(crate) async fn serve_on(runtime: Arc<Runtime>, listener: TcpListener) -> Result<()> {
    loop {
        let (stream, peer) = listener.accept().await?;
        let runtime = runtime.clone();
        tokio::spawn(async move {
            if let Err(e) = connection(runtime, stream, peer).await {
                tracing::warn!("tool {peer}: {e:#}");
            }
        });
    }
}

/// The API acts in the game for whoever connects, and NosVibeBOT runs as administrator: it is
/// never to be reached from another machine. Refuses an address that is not this machine's
/// own (`127.0.0.1`, `[::1]`, `localhost`).
fn loopback_only(address: &str, resolved: &[SocketAddr]) -> Result<()> {
    ensure!(!resolved.is_empty(), "{address} is not an address to listen on");
    ensure!(
        resolved.iter().all(|resolved| resolved.ip().is_loopback()),
        "the tool API only listens on this machine (127.0.0.1, [::1] or localhost), not on {address}"
    );
    Ok(())
}

/// A web page may not drive the game: browsers name the page in `Origin`, and only pages
/// served from this machine are let in — `localhost` and its subdomains (which always lead
/// to this machine) and the loopback addresses.
/// Programs send no `Origin` at all.
fn allowed(handshake: &Handshake) -> bool {
    let Some(origin) = handshake.headers().get("origin") else { return true };
    origin.to_str().is_ok_and(is_local_origin)
}

pub(crate) fn is_local_origin(origin: &str) -> bool {
    let Some(authority) = origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://")) else {
        return false;
    };
    // Without the port, which follows the last `:` unless that one is inside `[::1]`.
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => host,
        _ => authority,
    };
    let host = host.to_ascii_lowercase();
    host == "localhost" || host.ends_with(".localhost") || host == "127.0.0.1" || host == "[::1]"
}

async fn connection(runtime: Arc<Runtime>, stream: TcpStream, peer: SocketAddr) -> Result<()> {
    // Which program this is, is asked of Windows while the connection stands, and before a
    // word of the tool's is read. One that cannot be told is not let in.
    let process = peer::of_connection(peer, stream.local_addr()?).context("cannot tell which program connects")?;
    // A page inside NosVibeBOT's own window runs in a process NosVibeBOT started (its webview):
    // a tool's page talks to its own program, never to the API, and asking the player
    // about "msedgewebview2.exe" would only confuse them. Unknown is refused too.
    if peer::descends_from_this_process(process.pid).unwrap_or(true) {
        anyhow::bail!(
            "{} (process {}) is part of NosVibeBOT's window: a page in it cannot use the tool API",
            process.path.display(),
            process.pid
        );
    }
    #[expect(clippy::result_large_err, reason = "the websocket library decides the shape of the callback")]
    let check = |request: &Handshake, response: Response| -> Result<Response, ErrorResponse> {
        if allowed(request) {
            return Ok(response);
        }
        let mut refusal = ErrorResponse::new(Some("only pages served from this machine may use the tool API".into()));
        *refusal.status_mut() = StatusCode::FORBIDDEN;
        Err(refusal)
    };
    // A connection that does not say it is a websocket in time holds nothing for long.
    let socket = tokio::time::timeout(HANDSHAKE, accept_hdr_async(stream, check))
        .await
        .context("the websocket handshake took too long")?
        .context("websocket handshake failed")?;
    let (mut sink, mut source) = socket.split();

    let (outbox, mut queue) = mpsc::channel::<String>(hub::OUTBOX);
    let id = runtime.tools.connect(outbox.clone());
    // However the connection ends from here on, even before its welcome is sent.
    let _gone = Gone { runtime: &runtime, connection: id };
    tracing::info!("tool {peer} connected: {} (process {})", process.path.display(), process.pid);
    let caller = Arc::new(Caller { connection: id, peer: process });
    let closing = runtime.tools.closing(id).context("the connection ended at once")?;
    // How many of its calls run at once: the next waits, and so does the tool behind it.
    let running = Arc::new(Semaphore::new(CALLS_AT_ONCE));

    let welcome = serde_json::to_string(&Welcome::new(env!("CARGO_PKG_VERSION")))?;
    sink.send(Message::text(welcome)).await?;

    let writer = async {
        while let Some(text) = queue.recv().await {
            // Whatever waited in the outbox when the player took the tool back stays there.
            if closing.revoked() {
                break;
            }
            sink.send(Message::text(text)).await?;
        }
        anyhow::Ok(())
    };
    let reader = async {
        while let Some(message) = source.next().await {
            let text = match message? {
                Message::Text(text) => text,
                Message::Close(_) => break,
                _ => continue, // pings are answered by the library; binary frames mean nothing
            };
            if text.len() > MAX_MESSAGE_BYTES {
                respond(&outbox, Value::Null, Err(ApiError::new(code::TOO_LARGE, "the message is larger than 1 MiB"))).await;
                continue;
            }
            let call: Call = match serde_json::from_str(&text) {
                Ok(call) => call,
                Err(e) => {
                    let error = ApiError::new(code::PARSE_ERROR, format!("not a call: {e}"));
                    respond(&outbox, Value::Null, Err(error)).await;
                    continue;
                }
            };
            // Calls run side by side: a slow one (an injection, say) holds up no other.
            let turn = running.clone().acquire_owned().await?;
            let (runtime, outbox, caller) = (runtime.clone(), outbox.clone(), caller.clone());
            tokio::spawn(async move {
                let result = methods::call(&runtime, &caller, &call.method, call.params).await;
                respond(&outbox, call.id, result).await;
                drop(turn);
            });
        }
        anyhow::Ok(())
    };
    let result = tokio::select! {
        biased;
        () = closing.notify.notified() => {
            tracing::info!("tool {peer}: the player took back what it was allowed");
            Ok(())
        }
        result = writer => result,
        result = reader => result,
    };

    tracing::info!("tool {peer} disconnected");
    result
}

/// A connection of the hub, until this is dropped.
struct Gone<'a> {
    runtime: &'a Runtime,
    connection: u64,
}

impl Drop for Gone<'_> {
    fn drop(&mut self) {
        self.runtime.tool_gone(self.connection);
    }
}

async fn respond(outbox: &mpsc::Sender<String>, id: Value, result: Result<Value, ApiError>) {
    let Ok(message) = serde_json::to_string(&wire::Response::new(id, result)) else { return };
    // Fails only once the connection is gone, and then nobody waits for the answer.
    let _ = outbox.send(message).await;
}
