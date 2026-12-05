//! Skipping the NPC dialogs that have nothing to choose (`dialogs.skip()`): the story lines
//! of quests and the mentor of time-spaces, which stop the character until they are clicked
//! away.
//!
//! The server opens a dialog with `npc_req <entity type> <entity id> <dialog id>`; the
//! client then shows it, and its one button sends `<command> <entity type> <entity id>`,
//! where the command comes from the game files (`n_run 6 0` for the time-space mentor; see
//! `nosvibebot_gamefiles::Dialogs`). While a macro skips dialogs, the DLL drops every
//! `npc_req` before the game sees it, and NosVibeBOT answers in the game's place those whose
//! answer the game files know. The others (a shop, a choice, closing a dialog) are handed
//! to the game after all, so it shows them as it would have.
//!
//! One skipper serves a client, whichever runs want it; it stops with the last of them.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use nosvibebot_configs::macros::LogLevel;
use nosvibebot_game::packets::{Packet, PacketDirection, PacketRule};
use tokio::{sync::broadcast::error::RecvError, task::AbortHandle, time::Instant};

use super::{ClientShared, PacketListener, hold::PacketHold, host::Host};
use nosvibebot_link::{api, call};

/// The header of the packet that opens (or, with entity id -1, closes) an NPC dialog.
const NPC_REQ: &str = "npc_req";

/// Who skips the dialogs of a client.
#[derive(Default)]
pub(super) struct Skipping {
    /// The runs whose [`DialogSkip`]s live, by the order they asked; the skipper logs what
    /// it does in the latest one's log.
    users: Vec<User>,
    /// Tells the users apart.
    last_user: u64,
    task: Option<AbortHandle>,
}

struct User {
    id: u64,
    /// The macros of the client its run belongs to (another one than the client whose
    /// dialogs are skipped, for the other characters of a party): where its log is.
    log: Arc<ClientShared>,
    run_id: String,
    name: String,
}

impl Skipping {
    /// The log to write in, and the run id and name to log under.
    fn log_as(&self) -> Option<(Arc<ClientShared>, String, String)> {
        self.users.last().map(|user| (user.log.clone(), user.run_id.clone(), user.name.clone()))
    }
}

/// The dialogs of a client are skipped for as long as one of these lives.
pub struct DialogSkip {
    client: Arc<ClientShared>,
    user: u64,
}

impl Drop for DialogSkip {
    fn drop(&mut self) {
        let (task, user) = {
            let mut skipping = self.client.skipping.lock().unwrap();
            let Some(at) = skipping.users.iter().position(|user| user.id == self.user) else { return };
            let user = skipping.users.remove(at);
            if !skipping.users.is_empty() {
                return;
            }
            (skipping.task.take(), user)
        };
        // The task holds the rule that drops the dialogs; ending it lets them through.
        if let Some(task) = task {
            task.abort();
        }
        self.client.dialog_log_in(
            &user.log,
            &user.run_id,
            &user.name,
            LogLevel::Info,
            "Stopped skipping NPC dialogs: the game shows them again".into(),
        );
    }
}

impl ClientShared {
    /// Writes in the log of the latest run that skips dialogs, and on the console.
    fn dialog_log(&self, level: LogLevel, text: String) {
        let user = self.skipping.lock().unwrap().log_as();
        match user {
            Some((log, run_id, name)) => self.dialog_log_in(&log, &run_id, &name, level, text),
            None => self.dialog_log_in(self, "", "Dialogs", level, text),
        }
    }

    /// Writes about the dialogs of this client in `log`, under a run.
    fn dialog_log_in(&self, log: &ClientShared, run_id: &str, name: &str, level: LogLevel, text: String) {
        tracing::info!("game client {}: dialogs ({name}): {text}", self.client_id);
        log.log(level, run_id.to_owned(), name.to_owned(), text);
    }
}

impl ClientShared {
    /// Skips the dialogs of the client from now on, until the answer is dropped (and every
    /// other one), logging what it does in `log`, the log of the run `run_id` (`name`).
    /// Fails if the DLL does not take the rule that drops them.
    pub async fn skip_dialogs(
        self: &Arc<Self>,
        host: Arc<dyn Host>,
        log: Arc<ClientShared>,
        run_id: String,
        name: String,
    ) -> anyhow::Result<DialogSkip> {
        let (first, id) = {
            let mut skipping = self.skipping.lock().unwrap();
            skipping.last_user += 1;
            let id = skipping.last_user;
            skipping.users.push(User { id, log, run_id, name });
            (skipping.users.len() == 1, id)
        };
        // Made before anything can fail, so that a failure gives its place back.
        let skip = DialogSkip { client: self.clone(), user: id };
        if first {
            // Listening first: a dialog dropped before the skipper listens would be lost.
            let listener = self.listen(host.clone());
            let hold = self.hold(host.clone(), PacketRule { direction: PacketDirection::Received, header: NPC_REQ.into() }).await?;
            let task = tokio::spawn(answer_dialogs(listener, hold, host, self.clone()));
            let mut skipping = self.skipping.lock().unwrap();
            match skipping.users.is_empty() {
                // Every user went away meanwhile.
                true => task.abort(),
                false => skipping.task = Some(task.abort_handle()),
            }
        }
        self.dialog_log(LogLevel::Info, format!("Skipping NPC dialogs: the DLL drops every '{NPC_REQ}' before the game sees it"));
        Ok(skip)
    }
}

/// The words of an `npc_req`: the entity type, the entity id and the dialog id, if the
/// packet opens a dialog for an entity.
fn opened(text: &str) -> Option<(&str, &str, u32)> {
    match text.trim_end().split(' ').collect::<Vec<_>>().as_slice() {
        [NPC_REQ, kind, id, dialog, ..] if *id != "-1" && id.parse::<i64>().is_ok() => Some((kind, id, dialog.parse().ok()?)),
        _ => None,
    }
}

/// How long the packets after a reply are written in the log, to see what the server made of it.
const FOLLOW_UP: Duration = Duration::from_millis(1500);
/// At most this many of them.
const FOLLOW_UP_PACKETS: usize = 15;
/// What comes too often to tell anything.
const NOISE: [&str; 9] = ["mv", "cond", "st", "ncif", "walk", "pulse", "eff", "rest", "ptctl"];
/// Packets are cut to this many characters in the log.
const SHOWN_CHARACTERS: usize = 160;

/// The packets that came after a reply.
struct FollowUp {
    reply: String,
    until: Instant,
    lines: Vec<String>,
    /// How many more there were.
    more: usize,
}

fn shown(packet: &Packet) -> String {
    let arrow = if packet.direction == PacketDirection::Sent { ">>" } else { "<<" };
    let mut text: String = packet.text.chars().take(SHOWN_CHARACTERS).collect();
    if text.len() < packet.text.len() {
        text.push('…');
    }
    let flags = match (packet.blocked, packet.injected) {
        (true, _) => " [dropped]",
        (_, true) => " [NosVibeBOT]",
        _ => "",
    };
    format!("{arrow} {text}{flags}")
}

/// Answers or shows the dialogs the hold drops, for as long as the task runs, and writes in
/// the log each step of it.
async fn answer_dialogs(mut listener: PacketListener, _hold: PacketHold, host: Arc<dyn Host>, client: Arc<ClientShared>) {
    let mut follow_up: Option<FollowUp> = None;
    loop {
        let next = match &follow_up {
            Some(follow) => tokio::time::timeout_at(follow.until, listener.recv()).await,
            None => Ok(listener.recv().await),
        };
        if follow_up.as_ref().is_some_and(|follow| Instant::now() >= follow.until)
            && let Some(follow) = follow_up.take()
        {
            client.dialog_log(LogLevel::Info, follow.summary());
        }
        let packet = match next {
            Err(_) => continue,
            Ok(Ok(packet)) => packet,
            Ok(Err(RecvError::Lagged(missed))) => {
                client.dialog_log(LogLevel::Warn, format!("Missed {missed} packets (too many at once): a dialog among them was lost"));
                continue;
            }
            Ok(Err(RecvError::Closed)) => return,
        };
        if let Some(follow) = &mut follow_up
            && !NOISE.contains(&packet.text.split(' ').next().unwrap_or(""))
        {
            match follow.lines.len() < FOLLOW_UP_PACKETS {
                true => follow.lines.push(shown(&packet)),
                false => follow.more += 1,
            }
        }
        if packet.direction != PacketDirection::Received || packet.text.split(' ').next() != Some(NPC_REQ) {
            continue;
        }
        // What is handed back to the game comes by again, injected.
        if packet.injected {
            continue;
        }
        if !packet.blocked {
            client.dialog_log(LogLevel::Warn, format!("'{}' reached the game: the DLL did not drop it", packet.text));
            continue;
        }
        let came = Instant::now();
        if let Some(follow) = follow_up.take() {
            client.dialog_log(LogLevel::Info, follow.summary());
        }
        client.dialog_log(LogLevel::Info, format!("Dropped '{}' before the game showed it", packet.text));
        let (direction, text) = match opened(&packet.text) {
            None => {
                client.dialog_log(LogLevel::Info, "It opens no dialog (it closes one, or names no dialog): handing it to the game".into());
                (PacketDirection::Received, packet.text.clone())
            }
            Some((kind, id, dialog)) => match host.dialog_answer(&client.client_id, dialog).await {
                Some(command) => {
                    client.dialog_log(LogLevel::Info, format!("Dialog {dialog}: the game files answer '{command}'"));
                    (PacketDirection::Sent, format!("{command} {kind} {id}"))
                }
                None => {
                    let reason = "the game files give it no single answer, or could not be read (see the console)";
                    client.dialog_log(LogLevel::Info, format!("Dialog {dialog}: {reason}; handing it to the game"));
                    (PacketDirection::Received, packet.text.clone())
                }
            },
        };
        let Some(link) = host.link(&client.client_id) else {
            client.dialog_log(LogLevel::Warn, format!("Lost '{}': the game client is gone", packet.text));
            continue;
        };
        let sent = call::<api::packets::Inject>(&*link, api::packets::InjectParams { direction, text: text.clone() }).await;
        let took = came.elapsed().as_millis();
        match (sent, direction) {
            (Ok(()), PacketDirection::Sent) => {
                client.dialog_log(LogLevel::Info, format!("Sent '{text}' to the server, {took} ms after the dialog came"));
                follow_up = Some(FollowUp { reply: text, until: Instant::now() + FOLLOW_UP, lines: Vec::new(), more: 0 });
            }
            (Ok(()), PacketDirection::Received) => client.dialog_log(LogLevel::Info, format!("Handed '{text}' to the game")),
            (Err(e), PacketDirection::Sent) => client.dialog_log(LogLevel::Warn, format!("Could not send '{text}': {e}")),
            (Err(e), PacketDirection::Received) => {
                client.dialog_log(LogLevel::Warn, format!("Could not hand '{text}' to the game, so it is lost: {e}"))
            }
        }
    }
}

impl FollowUp {
    fn summary(&self) -> String {
        if self.lines.is_empty() {
            return format!("Nothing came within {} s after '{}'", FOLLOW_UP.as_secs_f32(), self.reply);
        }
        let more = match self.more {
            0 => String::new(),
            more => format!("\n(and {more} more)"),
        };
        format!("Within {} s after '{}':\n{}{more}", FOLLOW_UP.as_secs_f32(), self.reply, self.lines.join("\n"))
    }
}

/// Keeps a run's [`DialogSkip`]; `None` while the run does not skip dialogs.
pub type SkipSlot = Mutex<Option<DialogSkip>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_which_dialog_opens_for_whom() {
        assert_eq!(opened("npc_req 1 8126030 3318"), Some(("1", "8126030", 3318)));
        assert_eq!(opened("npc_req 2 1234 77 extra"), Some(("2", "1234", 77)));
        // As the game hands it on, with the line break that ended it.
        assert_eq!(opened("npc_req 1 8126030 8004\n"), Some(("1", "8126030", 8004)));
        // Closes the dialog that is open.
        assert_eq!(opened("npc_req 1 -1"), None);
        assert_eq!(opened("npc_req 1 -1 5"), None);
        // No dialog named.
        assert_eq!(opened("npc_req 1 8126030"), None);
        assert_eq!(opened("npc_reqx 1 2 3"), None);
    }
}
