//! The game data model of NosVibeBOT: what it knows about a game client.
//!
//! Types only, and serde: no logic, nothing of Windows. The DLL produces these shapes, the
//! app passes them on, the UI shows them, and tools get them over the tool API.
//!
//! * the root holds what is in the game: the character, the map, what stands on it, bags and skills.
//! * [`packets`] is the game's network traffic.
//! * [`login`] is what the game shows before a character is in it.
//! * [`ClientInfo`] is a game client itself, as NosVibeBOT sees it.

#![forbid(unsafe_code)]

mod client;
pub mod login;
pub mod packets;
mod world;

pub use client::{ClientInfo, ClientLayout, ClientStatus, Integrity};
pub use world::*;
