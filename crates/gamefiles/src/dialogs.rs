//! The NPC dialogs of the game (`npctalk.dat` in `NSgtdData.NOS`), as far as a macro needs
//! them: which dialogs have nothing to choose, and what pressing their one button sends.
//!
//! The server opens a dialog with `npc_req <entity type> <entity id> <dialog id>`. A dialog
//! is a list of pages:
//!
//! ```text
//! % 3318                    the dialog id
//! s 0                       a page; the first one is shown first
//! c <img ilst=336> zts…e    its text
//! b zts101e  . n_run 6 0    a button: its label, then what it does
//! ```
//!
//! A button's command is either `n_talk <page> …`, which only turns to another page inside
//! the client, or a packet for the server such as `n_run 6 0`, which the client sends with
//! the entity of the dialog appended: `n_run 6 0 1 <entity id>`. (In client 0.9.3.3261 the
//! button handler around `0x0074e0cc` joins the command, the entity type and the entity id
//! with spaces; `npc_req` is handled at `0x0070ed5c`.)

use std::collections::HashMap;

/// How deep a chain of pages with one `n_talk` button each is followed.
const MAX_PAGES: usize = 16;

/// The dialogs whose way through is one button after the other, ending in one that sends
/// something to the server.
#[derive(Debug, Default)]
pub struct Dialogs {
    answers: HashMap<u32, String>,
}

impl Dialogs {
    /// Reads the rows of `npctalk.dat`.
    pub fn parse(rows: &[Vec<u8>]) -> Self {
        let mut dialogs: HashMap<u32, HashMap<u32, Vec<String>>> = HashMap::new();
        let mut current: Option<(u32, Option<u32>)> = None;
        for row in rows {
            let line = String::from_utf8_lossy(row);
            let line = line.trim_end();
            if let Some(id) = line.strip_prefix("% ").and_then(|rest| rest.trim().parse::<u32>().ok()) {
                // Other lines that start with "%" are comments of the game's writers.
                dialogs.entry(id).or_default();
                current = Some((id, None));
            } else if let Some(page) = line.strip_prefix("s ").and_then(|rest| rest.trim().parse::<u32>().ok()) {
                if let Some((id, slot)) = &mut current {
                    *slot = Some(page);
                    dialogs.entry(*id).or_default().entry(page).or_default();
                }
            } else if let Some(button) = line.strip_prefix("b ")
                && let Some((id, Some(page))) = current
            {
                let command = button.split_once(" . ").map_or("", |(_, command)| command.trim());
                dialogs.entry(id).or_default().entry(page).or_default().push(command.to_owned());
            }
        }
        let answers = dialogs.into_iter().filter_map(|(id, pages)| Some((id, answer(&pages)?))).collect();
        Self { answers }
    }

    /// What pressing the only way through dialog `id` sends to the server, such as
    /// `n_run 6 0` (without the entity the client appends); `None` for a dialog with a
    /// choice to make, one that sends nothing, or one the game files do not have.
    pub fn answer(&self, id: u32) -> Option<&str> {
        self.answers.get(&id).map(String::as_str)
    }

    /// How many dialogs have an answer.
    pub fn len(&self) -> usize {
        self.answers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.answers.is_empty()
    }
}

/// Follows a dialog from its first page while every page has one button: an `n_talk` to a
/// page of the dialog turns to it, an `n_run` ends it with what it sends.
fn answer(pages: &HashMap<u32, Vec<String>>) -> Option<String> {
    let mut page = *pages.keys().min()?;
    for _ in 0..MAX_PAGES {
        let [command] = pages.get(&page)?.as_slice() else { return None };
        let words: Vec<&str> = command.split_whitespace().collect();
        match words.as_slice() {
            ["n_run", rest @ ..] if !rest.is_empty() && rest.iter().all(|word| word.parse::<i64>().is_ok()) => {
                return Some(words.join(" "));
            }
            ["n_talk", next, ..] => page = next.parse().ok().filter(|next| pages.contains_key(next))?,
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialogs(text: &str) -> Dialogs {
        let rows: Vec<Vec<u8>> = text.lines().map(|line| line.as_bytes().to_vec()).collect();
        Dialogs::parse(&rows)
    }

    #[test]
    fn answers_the_dialogs_with_one_way_through() {
        let dialogs = dialogs(
            "# NosTale NPC Talk List\n\
             % 3318\n\
             s 0\n\
             c <img ilst=336> zts20636e\n\
             c <end>\n\
             b zts101e  . n_run 6 0\n\
             % 7\n\
             s 0\n\
             b zts1e  . n_talk 1 0\n\
             s 1\n\
             b zts2e  . n_run 5 0\n\
             % 1\n\
             s 0\n\
             b zts3e  . shopping 3 0\n\
             b zts4e  . n_run 14 0\n\
             % 2\n\
             s 0\n\
             b zts5e  . n_talk 100 0\n\
             % c a comment\n\
             % 3\n\
             s 0\n\
             b zts6e  . n_run 80 0&@ ##condition\n",
        );
        assert_eq!(dialogs.answer(3318), Some("n_run 6 0"));
        // Turned to the next page first.
        assert_eq!(dialogs.answer(7), Some("n_run 5 0"));
        // A choice is the player's to make.
        assert_eq!(dialogs.answer(1), None);
        // Only closes, inside the client.
        assert_eq!(dialogs.answer(2), None);
        // A button with a condition of the client's.
        assert_eq!(dialogs.answer(3), None);
        assert_eq!(dialogs.answer(4), None);
        assert_eq!(dialogs.len(), 2);
    }
}
