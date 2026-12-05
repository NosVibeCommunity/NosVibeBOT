//! The character of one connected game client: what it carries and can do, its packets
//! and its bot.

use nosvibebot_configs::config::Loadout;
use nosvibebot_game::{
    Bag, Position,
    packets::{PacketDirection, PacketRule},
};
use nosvibebot_gamefiles::{CatalogEntry, CatalogKind};
use nosvibebot_runtime::views::{BotView, SkillsView};

use super::{Answer, Shared, on_tokio, said};

#[tauri::command]
pub async fn inventory(runtime: Shared<'_>, client_id: String) -> Answer<Vec<Bag>> {
    said(runtime.inventory(&client_id).await)
}

#[tauri::command]
pub async fn skills(runtime: Shared<'_>, client_id: String) -> Answer<SkillsView> {
    said(runtime.skills(&client_id).await)
}

/// The packets the client drops for its session, apart from what a packets config drops.
#[tauri::command]
pub async fn session_packets(runtime: Shared<'_>, client_id: String) -> Answer<Vec<PacketRule>> {
    said(runtime.session_packets(&client_id))
}

/// Adds packets to those the client drops for its session and takes others away, as they
/// are by then; nothing else changes, and a packets config keeps its own (it is changed by
/// saving it). Answers what the session drops now.
#[tauri::command]
pub async fn change_session_packets(
    runtime: Shared<'_>,
    client_id: String,
    block: Vec<PacketRule>,
    unblock: Vec<PacketRule>,
) -> Answer<Vec<PacketRule>> {
    said(runtime.change_session_packets(&client_id, block, &unblock).await)
}

/// Adds a packet to the client's traffic.
#[tauri::command]
pub async fn send_packet(runtime: Shared<'_>, client_id: String, direction: PacketDirection, text: String) -> Answer<()> {
    said(runtime.send_packet(&client_id, direction, text).await)
}

/// Looks through every kind of monster, item or skill the game knows, by name (any part of
/// it, ignoring case) or by vnum, named in the client's language: the closest matches
/// first, a few dozen at most.
#[tauri::command]
pub async fn search_catalog(runtime: Shared<'_>, client_id: String, kind: CatalogKind, query: String) -> Answer<Vec<CatalogEntry>> {
    said(runtime.search(&client_id, kind, query).await)
}

/// How the bot walks a route of a map, around its walls: for each point, the cells where
/// the way to the next one turns (`None` if there is no way); `None` if the game files have
/// no grid of the map. See `Runtime::route_ways`.
#[tauri::command]
pub async fn route_ways(
    runtime: Shared<'_>,
    client_id: String,
    map_id: u32,
    points: Vec<Position>,
    closed: bool,
) -> Answer<Option<Vec<Option<Vec<Position>>>>> {
    said(runtime.route_ways(&client_id, map_id, points, closed).await)
}

/// The configs a character plays, and what its bot is doing. The player looks at the
/// character: from here on the client drops the packets its loadout says to drop. Fails
/// if another character is in the game on that client by now.
#[tauri::command]
pub async fn bot(runtime: Shared<'_>, client_id: String, character_id: u32) -> Answer<BotView> {
    said(runtime.expect_character(&client_id, character_id))?;
    // What the character plays is shown whether or not the client took the rules: it is
    // where a config that cannot be followed is taken off again.
    if let Err(e) = runtime.follow_loadout(&client_id).await {
        tracing::warn!("game client {client_id}: cannot drop the packets its loadout says to drop: {e:#}");
    }
    // The wait may have outlasted the character: another one's bot is not the answer.
    said(runtime.expect_character(&client_id, character_id).and_then(|()| runtime.bot(&client_id)))
}

/// The configs a character plays, and nothing else: for what only needs to know them.
/// Fails if another character is in the game on that client by now.
#[tauri::command]
pub async fn loadout(runtime: Shared<'_>, client_id: String, character_id: u32) -> Answer<Loadout> {
    said(runtime.expect_character(&client_id, character_id).and_then(|()| runtime.bot(&client_id)).map(|bot| bot.loadout))
}

/// Says which configs of the library a character plays. A running bot follows. Fails if
/// another character is in the game on that client by now.
#[tauri::command]
pub async fn equip(runtime: Shared<'_>, client_id: String, character_id: u32, loadout: Loadout) -> Answer<BotView> {
    said(runtime.equip(&client_id, character_id, loadout).await)
}

/// Starts the bot of a character. Fails if another character is in the game on that
/// client by now.
#[tauri::command]
pub fn start_bot(runtime: Shared<'_>, client_id: String, character_id: u32) -> Answer<()> {
    on_tokio(|| said(runtime.expect_character(&client_id, character_id).and_then(|()| runtime.start_bot(&client_id))))
}

/// Stops the bot; answers whether it was running.
#[tauri::command]
pub async fn stop_bot(runtime: Shared<'_>, client_id: String) -> Answer<bool> {
    said(runtime.stop_bot(&client_id).await)
}
