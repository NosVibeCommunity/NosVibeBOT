//! NosVibeBOT's community on Discord: where to join it, and how many are there now.

use std::time::{Duration, Instant};

use serde::Deserialize;

use super::Runtime;
use crate::views::DiscordView;

/// The invite to NosVibeBOT's Discord server.
pub const DISCORD_INVITE: &str = "8FB8nFfYD7";
/// How long the counts are kept before Discord is asked again.
const KEEP: Duration = Duration::from_secs(10 * 60);

/// The counts last had from Discord, and when.
pub(super) type Counted = Option<(Instant, Option<(u32, u32)>)>;

impl Runtime {
    /// Where to join the Discord server, with how many members it has and how many of them
    /// are online, if Discord says.
    pub async fn discord(&self) -> DiscordView {
        let known = *self.discord.lock().unwrap();
        let counts = match known {
            Some((at, counts)) if at.elapsed() < KEEP => counts,
            _ => {
                let counts = tokio::task::spawn_blocking(counts).await.ok().flatten();
                // A failure is not asked about again at once either.
                *self.discord.lock().unwrap() = Some((Instant::now(), counts));
                counts
            }
        };
        DiscordView {
            url: format!("https://discord.gg/{DISCORD_INVITE}"),
            members: counts.map(|(members, _)| members),
            online: counts.map(|(_, online)| online),
        }
    }
}

/// Asks Discord how many members the server has, and how many are online. Blocking.
fn counts() -> Option<(u32, u32)> {
    #[derive(Deserialize)]
    struct Invite {
        approximate_member_count: u32,
        approximate_presence_count: u32,
    }
    let path = format!("/api/v10/invites/{DISCORD_INVITE}?with_counts=true");
    match nosvibebot_clients::web::get("discord.com", &path).and_then(|text| Ok(serde_json::from_str::<Invite>(&text)?)) {
        Ok(invite) => Some((invite.approximate_member_count, invite.approximate_presence_count)),
        Err(e) => {
            tracing::debug!("cannot ask Discord how many are there: {e:#}");
            None
        }
    }
}
