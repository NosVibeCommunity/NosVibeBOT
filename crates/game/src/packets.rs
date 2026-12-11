//! The game's traffic with its server, as the plain text packets the game itself works with.
//!
//! These shapes travel both over the local pipe (DLL -> NosVibeBOT app) and inside the
//! messages the runtime sends the UI. The UI's
//! TypeScript types are made from them (`pnpm gen:types`); the DLL mirrors them in
//! apps/dll/src/api/json.cpp.

pub mod combat;

use serde::{Deserialize, Serialize};

/// Which way a packet travels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum PacketDirection {
    /// From the game to the server.
    Sent,
    /// From the server to the game.
    Received,
}

/// One packet that passed through a game client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Packet {
    /// Counts up for the lifetime of the injected DLL; a gap means packets were lost.
    pub seq: u64,
    /// When it passed, in Unix milliseconds.
    pub time: u64,
    pub direction: PacketDirection,
    /// The whole packet; its first word (the header) names its kind.
    pub text: String,
    /// Dropped by a [`PacketRule`]: it never reached its destination.
    #[serde(default, skip_serializing_if = "is_false")]
    pub blocked: bool,
    /// Put there by NosVibeBOT, not by the game or the server.
    #[serde(default, skip_serializing_if = "is_false")]
    pub injected: bool,
}

/// Drops every packet of one direction whose header is `header`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PacketRule {
    pub direction: PacketDirection,
    pub header: String,
}

fn is_false(value: &bool) -> bool {
    !*value
}
