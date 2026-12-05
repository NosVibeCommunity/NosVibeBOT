//! Settings of the window and of what it shows: whether closing the window keeps NosVibeBOT
//! in the notification area, and the names the characters are shown under.
//!
//! Other names are given by the DLL of each game client (see `names.configure`), so the game
//! shows them as much as NosVibeBOT, and all that reads the game: plugins and tools included.

use std::collections::BTreeMap;

use nosvibebot_game::GameState;
use nosvibebot_link::api::names::ConfigureParams;

use super::Runtime;
use crate::{
    config::{NameSettings, Settings},
    views::SettingsView,
};

/// How long a name the player chooses may be.
const MAX_NAME_CHARS: usize = 24;

impl Runtime {
    /// Whether closing the window hides it in the notification area instead of quitting.
    pub fn minimize_to_tray(&self) -> bool {
        self.settings.lock().unwrap().minimize_to_tray
    }

    pub fn set_minimize_to_tray(&self, on: bool) -> Result<SettingsView, String> {
        self.change_settings(|settings| {
            settings.minimize_to_tray = on;
            Ok(())
        })
    }

    /// Turns the other names on or off. The first time they are turned on, they get a seed
    /// of their own.
    pub fn set_anonymous_names(&self, on: bool) -> Result<SettingsView, String> {
        self.change_settings(|settings| {
            if on && settings.names.seed == 0 {
                settings.names.seed = new_seed()?;
            }
            settings.names.enabled = on;
            Ok(())
        })
    }

    /// Makes up other names for everyone whose name was not chosen.
    pub fn shuffle_names(&self) -> Result<SettingsView, String> {
        self.change_settings(|settings| {
            settings.names.seed = new_seed()?;
            Ok(())
        })
    }

    /// Sets the names the player chose, by character id, replacing those chosen before; an
    /// empty one is no choice.
    pub fn choose_names(&self, chosen: BTreeMap<u32, String>) -> Result<SettingsView, String> {
        let mut names = BTreeMap::new();
        for (id, name) in chosen {
            let name = name.trim();
            if name.is_empty() {
                continue;
            }
            check_name(name)?;
            // A name is how a whisper finds its character: two of them cannot share one.
            if names.values().any(|other: &String| other.eq_ignore_ascii_case(name)) {
                return Err(format!("{name} is chosen for two characters: give each a name of its own"));
            }
            names.insert(id, name.to_owned());
        }
        self.change_settings(|settings| {
            settings.names.chosen = names;
            Ok(())
        })
    }

    /// Tells the game clients the names they are to show.
    pub(crate) fn tell_names(&self) {
        let names = self.settings.lock().unwrap().names.clone();
        self.sessions.set_names(ConfigureParams { enabled: names.enabled, seed: names.seed, chosen: names.chosen });
        // Clients without a DLL show the names NosVibeBOT gives them itself.
        self.publish(&mut self.state.lock().unwrap());
    }

    /// What NosVibeBOT read of a client without a DLL, with the name its DLL would give.
    pub(super) fn hide_name(&self, mut game: GameState) -> GameState {
        let names = self.settings.lock().unwrap().names.clone();
        let player = &mut game.player;
        player.name = shown(&names, player.id, &player.name);
        game
    }

    /// Changes the settings and keeps them; the game clients are told the names as they are then.
    pub(super) fn change_settings(&self, change: impl FnOnce(&mut Settings) -> Result<(), String>) -> Result<SettingsView, String> {
        {
            let mut settings = self.settings.lock().unwrap();
            let mut changed = settings.clone();
            change(&mut changed)?;
            changed.save(&self.data).map_err(|e| format!("cannot keep the settings: {e:#}"))?;
            *settings = changed;
        }
        self.tell_names();
        Ok(self.settings())
    }
}

/// A name the game can show: one word of a packet.
fn check_name(name: &str) -> Result<(), String> {
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("{name} is too long: a name has at most {MAX_NAME_CHARS} characters"));
    }
    if name.chars().any(|c| c.is_whitespace() || c.is_control() || c == '|' || c == '^') {
        return Err(format!("{name} cannot be a name: it is one word, without `|` or `^`"));
    }
    Ok(())
}

/// The name a character is shown under, as the DLL gives it (apps/dll/src/game/names.cpp):
/// the one chosen for it, or one made up from its real name.
fn shown(names: &NameSettings, id: u32, real: &str) -> String {
    if !names.enabled || real.is_empty() {
        return real.to_owned();
    }
    if let Some(chosen) = names.chosen.get(&id) {
        return chosen.clone();
    }
    let mut name = made_up(names.seed, real);
    let mut salt = 1u32;
    while names.chosen.values().any(|chosen| *chosen == name) {
        name = made_up(names.seed.wrapping_add(salt), real);
        salt += 1;
    }
    name
}

/// A made-up name for a real one, from the seed: byte for byte what the DLL makes.
fn made_up(seed: u32, real: &str) -> String {
    const ONSETS: [&str; 22] =
        ["b", "d", "f", "g", "h", "k", "l", "m", "n", "p", "r", "s", "t", "v", "z", "br", "dr", "kr", "th", "sh", "ch", "gr"];
    const VOWELS: [&str; 9] = ["a", "e", "i", "o", "u", "ai", "ei", "ou", "ia"];
    const CODAS: [&str; 8] = ["", "", "", "n", "r", "s", "l", "th"];
    // FNV-1a over the seed and the name, then xorshift for each choice.
    let mut state: u32 = 2_166_136_261;
    for byte in seed.to_le_bytes().into_iter().chain(ansi(real)) {
        state ^= u32::from(byte);
        state = state.wrapping_mul(16_777_619);
    }
    if state == 0 {
        state = 1;
    }
    let mut next = |count: usize| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize % count
    };
    let mut name = String::new();
    let syllables = 2 + next(2);
    for i in 0..syllables {
        name += ONSETS[next(ONSETS.len())];
        name += VOWELS[next(VOWELS.len())];
        if i + 1 == syllables {
            name += CODAS[next(CODAS.len())];
        }
    }
    name[..1].to_ascii_uppercase() + &name[1..]
}

/// A name in the game's encoding (Windows' ANSI code page), which the DLL makes names from.
#[allow(unsafe_code)]
fn ansi(text: &str) -> Vec<u8> {
    use windows::Win32::Globalization::{CP_ACP, WideCharToMultiByte};
    if text.is_ascii() {
        return text.as_bytes().to_vec();
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: both buffers are slices of the length passed; nothing else is pointed to.
    unsafe {
        let size = WideCharToMultiByte(CP_ACP, 0, &wide, None, windows::core::PCSTR::null(), None);
        let mut bytes = vec![0; usize::try_from(size).unwrap_or_default()];
        let written = WideCharToMultiByte(CP_ACP, 0, &wide, Some(&mut bytes), windows::core::PCSTR::null(), None);
        bytes.truncate(usize::try_from(written).unwrap_or_default());
        bytes
    }
}

fn new_seed() -> Result<u32, String> {
    let mut bytes = [0; 4];
    getrandom::fill(&mut bytes).map_err(|e| format!("the system gave no random number: {e}"))?;
    // 0 means "none yet".
    Ok(u32::from_le_bytes(bytes).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_up_as_the_dll_makes_them() {
        // What apps/dll/src/game/names.cpp makes of the same.
        assert_eq!(made_up(7, "Other"), "Krubribroth");
        let made: Vec<String> = (0..8).map(|i| made_up(1234, &i.to_string())).collect();
        assert_eq!(made, ["Loshas", "Menoubos", "Chaidirain", "Biagrainal", "Bikreith", "Kradriath", "Broshor", "Zagath"]);
        let mut names = NameSettings { enabled: true, seed: 7, chosen: BTreeMap::from([(42, "Mine".to_owned())]) };
        assert_eq!(shown(&names, 42, "Hero"), "Mine");
        assert_eq!(shown(&names, 43, "Other"), "Krubribroth");
        // Never the name chosen for another character.
        names.chosen.insert(44, "Krubribroth".to_owned());
        assert_ne!(shown(&names, 43, "Other"), "Krubribroth");
        names.enabled = false;
        assert_eq!(shown(&names, 42, "Hero"), "Hero");
    }

    #[test]
    fn a_name_is_one_word_the_game_can_show() {
        assert!(check_name("Hero").is_ok());
        assert!(check_name("Łucznik_2").is_ok());
        assert!(check_name("Two words").is_err());
        assert!(check_name("pipe|name").is_err());
        assert!(check_name(&"x".repeat(MAX_NAME_CHARS + 1)).is_err());
    }
}
