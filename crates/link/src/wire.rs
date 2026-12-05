//! Wire protocol of the local pipe between NosVibeBOT (the runtime) and an injected DLL.
//!
//! Each message is one frame: a little-endian `u32` byte length followed by that many bytes
//! of UTF-8 JSON. The runtime calls methods (see [`super::api`]); the DLL answers each call,
//! and sends events on its own once a method asked for them.
//! The DLL mirrors all of this in apps/dll/src/ipc/protocol.hpp — keep both in sync, and
//! bump [`PROTOCOL_VERSION`] on any incompatible change.

use std::io;

use futures_util::{
    Sink, SinkExt, Stream, StreamExt,
    stream::{SplitSink, SplitStream},
};
use nosvibebot_game::packets::Packet;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio_util::{
    bytes::{Bytes, BytesMut},
    codec::{Framed, LengthDelimitedCodec},
};

/// One well-known pipe: the runtime serves it, every DLL connects to it.
pub const PIPE_NAME: &str = r"\\.\pipe\NosVibeBOT.Brain";
pub const PROTOCOL_VERSION: u32 = 5;
const MAX_FRAME_BYTES: usize = 1024 * 1024;

/// runtime -> DLL
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RuntimeMessage {
    /// Answered by exactly one [`SessionMessage::Response`] carrying the same `id`.
    Request { id: u64, method: &'static str, params: Value },
}

/// DLL -> runtime
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionMessage {
    /// Always the first frame of a connection.
    Hello {
        protocol: u32,
        version: String,
        /// Where the DLL keeps its own log; older DLLs do not say.
        #[serde(default)]
        log: Option<String>,
    },
    /// Carries either `result` or `error`.
    Response {
        id: u64,
        #[serde(default)]
        result: Option<Value>,
        #[serde(default)]
        error: Option<CallError>,
    },
    /// Something the DLL reports unprompted; `event` names it (see [`EVENT_PACKETS`]).
    Event {
        event: String,
        #[serde(default)]
        data: Value,
    },
}

/// Packets that passed through the game, sent while `packets.configure` asks for them.
pub const EVENT_PACKETS: &str = "packets";

/// A call that keeps the DLL busy for long, with where its threads are; see [`Stall`].
pub const EVENT_STALL: &str = "stall";

/// The `data` of an [`EVENT_STALL`] event: sent a few seconds into a call that does not end,
/// again while it lasts, and once more (`finished`) when it is over.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stall {
    /// The DLL thread that carries out the call: `reader` or `worker`.
    pub thread: String,
    pub method: String,
    pub id: u64,
    pub elapsed_ms: u64,
    pub finished: bool,
    /// Where the threads involved are, innermost first; empty once it is finished.
    #[serde(default)]
    pub threads: Vec<StallThread>,
}

#[derive(Debug, Deserialize)]
pub struct StallThread {
    pub name: String,
    pub frames: Vec<String>,
}

/// The `data` of an [`EVENT_PACKETS`] event.
#[derive(Debug, Deserialize)]
pub struct PacketBatch {
    pub packets: Vec<Packet>,
    /// Packets before these that the DLL had to throw away because they piled up.
    pub dropped: u32,
}

/// Why the DLL could not carry out a call.
#[derive(Debug, Clone, Deserialize)]
pub struct CallError {
    pub code: ErrorCode,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The DLL does not know the method (it is older than this app).
    UnknownMethod,
    /// The call's params are missing or of the wrong shape.
    InvalidParams,
    /// The data does not exist right now, e.g. no character is in the game yet.
    Unavailable,
    /// This build of the game client does not match the layout the DLL was given.
    UnsupportedClient,
    /// The DLL has not been given a layout yet (`layout.load`).
    LayoutMissing,
    #[serde(other)]
    Internal,
}

pub type Connection = Framed<NamedPipeServer, LengthDelimitedCodec>;

pub fn framed(pipe: NamedPipeServer) -> Connection {
    LengthDelimitedCodec::builder().little_endian().length_field_length(4).max_frame_length(MAX_FRAME_BYTES).new_framed(pipe)
}

/// The receiving half of a [`Connection`] (see `StreamExt::split`).
pub type Incoming = SplitStream<Connection>;
/// The sending half of a [`Connection`].
pub type Outgoing = SplitSink<Connection, Bytes>;

/// Next message, or `None` once the DLL has gone away. Cancel-safe.
pub async fn recv<T, S>(incoming: &mut S) -> io::Result<Option<T>>
where
    T: DeserializeOwned,
    S: Stream<Item = io::Result<BytesMut>> + Unpin,
{
    match incoming.next().await {
        Some(Ok(frame)) => Ok(Some(serde_json::from_slice(&frame)?)),
        // A closed pipe surfaces as an error on Windows, not as a clean end of stream.
        Some(Err(e)) if e.kind() == io::ErrorKind::BrokenPipe => Ok(None),
        Some(Err(e)) => Err(e),
        None => Ok(None),
    }
}

/// Writes a message. Waits while the pipe is full, so keep receiving meanwhile (from another
/// future): the DLL may itself be waiting for its answers to be read before it reads again.
pub async fn send<S>(outgoing: &mut S, message: &RuntimeMessage) -> io::Result<()>
where
    S: Sink<Bytes, Error = io::Error> + Unpin,
{
    outgoing.send(Bytes::from(serde_json::to_vec(message)?)).await
}
