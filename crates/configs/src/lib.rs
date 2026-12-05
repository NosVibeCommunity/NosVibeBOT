//! The configs of NosVibeBOT: what a player tells it to do, as files they can copy, share
//! and edit by hand.
//!
//! * [`config`] is the file format: a config with a name, and the loadout of a character.
//! * [`bot`] is what a bot is told to do, and what it says it is doing.
//! * [`macros`] is a player's own workflow: the steps it is made of, and how a run of it goes.
//! * [`library`] keeps all of it in the data folder.
//!
//! The format is a contract with every file players already have. Nothing here runs a
//! config: the bot and the macro engine do.

#![forbid(unsafe_code)]

pub mod bot;
pub mod config;
pub mod library;
pub mod macros;
