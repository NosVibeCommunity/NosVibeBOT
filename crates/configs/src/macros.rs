//! Macros: a player's own workflows, run by the NosVibeBOT app next to (or instead of) the bot.
//!
//! A macro is a config of its own ([`crate::config::ConfigBody::Macro`]). What it does is a
//! [`Program`]: **steps**, a list of cards a player puts together in the UI. The app
//! runs them on a Luau engine: `nosvibebot-macros` turns them into the Luau they run. Players never
//! write Luau themselves.
//!
//! With the `test-scripts` feature, a [`Program`] may also be a script of raw Luau. Only the
//! tests of the app's engine use it, to reach every function of its API.
//!
//! The UI's TypeScript types are made from these (`pnpm gen:types`).

use serde::{Deserialize, Serialize};

use nosvibebot_game::{BagType, Position, packets::PacketDirection};

use crate::bot::MonsterKind;

/// Version of the macro API a macro was written for. Raised only when the API changes in a
/// way that breaks existing macros, which then can be told apart.
pub const MACRO_API: u32 = 1;

/// A macro: when it runs, and what each character it plays does.
///
/// Most macros play one character. A macro of several characters (a party on the same PC)
/// has a column of steps for each of them; the columns run at the same time, each on its
/// own character, and meet at [`Step::Sync`] steps of the same name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", try_from = "MacroConfigWire")]
pub struct MacroConfig {
    /// [`MACRO_API`] when it was written.
    pub api: u32,
    pub trigger: Trigger,
    /// The characters it plays, in order; never empty once read.
    pub characters: Vec<MacroCharacter>,
}

/// One character of a macro: what the player calls it, how the bot helps it, and what it
/// does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct MacroCharacter {
    /// "Character", "Tank", "Healer": shown to the player. Scripts know it by
    /// [`character_key`] of it (`party.tank`).
    pub name: String,
    #[serde(default)]
    pub bot: BotHelp,
    /// The configs the bot plays while the macro has it, instead of the character's own.
    #[serde(default, skip_serializing_if = "MacroBotConfigs::is_empty")]
    pub configs: MacroBotConfigs,
    pub program: Program,
}

impl MacroCharacter {
    pub fn new(name: &str, program: Program) -> Self {
        Self { name: name.into(), bot: BotHelp::default(), configs: MacroBotConfigs::default(), program }
    }

    /// The name scripts know it by.
    pub fn key(&self) -> String {
        character_key(&self.name)
    }
}

/// What the bot of a character does for it while a macro plays it. With `route`, the macro
/// leaves the bot as it is (playing its route, or stopped) and runs alongside; without, the
/// macro moves the character, and the bot only does what is switched on here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default, rename_all = "camelCase")]
pub struct BotHelp {
    /// Uses its items: potions, food, buffs.
    pub items: bool,
    /// Fights the monsters around the character.
    pub fight: bool,
    /// Picks up the drops around the character.
    pub pick_up: bool,
    /// Follows its own route, as without the macro.
    pub route: bool,
}

impl Default for BotHelp {
    fn default() -> Self {
        Self { items: true, fight: false, pick_up: false, route: false }
    }
}

impl BotHelp {
    /// Whether the bot has anything to do.
    pub fn any(self) -> bool {
        self.items || self.fight || self.pick_up || self.route
    }
}

/// The configs (by id) a macro has the bot play while it has the bot; each one that is
/// absent is the character's own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct MacroBotConfigs {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub combat: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub skills: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub items: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub drops: Option<String>,
}

impl MacroBotConfigs {
    pub fn is_empty(&self) -> bool {
        self.ids().next().is_none()
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        [&self.combat, &self.skills, &self.items, &self.drops].into_iter().flatten().map(String::as_str)
    }
}

/// A macro as it is read: as it is now, or as macros were before they had characters (one
/// program, the bot "taken over" or "alongside").
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MacroConfigWire {
    #[serde(default = "api_version")]
    api: u32,
    #[serde(default)]
    trigger: Trigger,
    #[serde(default)]
    characters: Vec<MacroCharacter>,
    #[serde(default)]
    control: Option<String>,
    #[serde(default)]
    bot: MacroBotConfigs,
    #[serde(default)]
    program: Option<Program>,
    /// Set on macros an AI assistant wrote, until the player approved them, back when
    /// assistants could write macros. Such a macro is not read: it would run as approved.
    #[serde(default)]
    by_assistant: bool,
}

impl TryFrom<MacroConfigWire> for MacroConfig {
    type Error = &'static str;

    fn try_from(wire: MacroConfigWire) -> Result<Self, Self::Error> {
        if wire.by_assistant {
            return Err("an AI assistant wrote this macro and it was never approved");
        }
        let mut characters = wire.characters;
        if characters.is_empty() {
            let mut character = MacroCharacter::new("Character", wire.program.unwrap_or(Program::Steps { steps: Vec::new() }));
            character.configs = wire.bot;
            if wire.control.as_deref() == Some("alongside") {
                character.bot = BotHelp { items: true, fight: true, pick_up: true, route: true };
            }
            characters.push(character);
        }
        Ok(Self { api: wire.api, trigger: wire.trigger, characters })
    }
}

fn api_version() -> u32 {
    MACRO_API
}

impl Default for MacroConfig {
    fn default() -> Self {
        Self::of_steps(Vec::new())
    }
}

impl MacroConfig {
    /// A macro of one character doing these steps.
    pub fn of_steps(steps: Vec<Step>) -> Self {
        Self { api: MACRO_API, trigger: Trigger::default(), characters: vec![MacroCharacter::new("Character", Program::Steps { steps })] }
    }

    /// A macro of one character running this script.
    #[cfg(feature = "test-scripts")]
    pub fn of_script(source: &str) -> Self {
        Self {
            api: MACRO_API,
            trigger: Trigger::default(),
            characters: vec![MacroCharacter::new("Character", Program::Script { source: source.into() })],
        }
    }

    /// What the macro does beyond playing the characters, found in its steps. It is all the
    /// macro may do: anything else is refused when it runs.
    pub fn permissions(&self) -> Vec<Permission> {
        let mut all = Vec::new();
        for character in &self.characters {
            match &character.program {
                #[cfg(feature = "test-scripts")]
                Program::Script { source } => all.extend(permissions_of_lua(source)),
                Program::Steps { steps } => visit(steps, &mut |step| match step {
                    // Each of these sends packets of its own (see the timespace and dialogs API).
                    Step::SendPacket { .. }
                    | Step::SkipDialogs { .. }
                    | Step::EnterTimeSpace { .. }
                    | Step::StartTimeSpace { .. }
                    | Step::PullLevers { .. }
                    | Step::FinishTimeSpace { .. } => all.push(Permission::Packets),
                    _ => {}
                }),
            }
        }
        all.sort();
        all.dedup();
        all
    }

    /// What is wrong with the characters of the macro, if anything.
    pub fn character_problem(&self) -> Option<String> {
        if self.characters.is_empty() {
            return Some("the macro plays no character".into());
        }
        let keys: Vec<String> = self.characters.iter().map(MacroCharacter::key).collect();
        for (index, key) in keys.iter().enumerate() {
            if keys[..index].contains(key) {
                return Some(format!("two characters of the macro are called '{}'", self.characters[index].name));
            }
        }
        None
    }

    /// The names of the [`Step::Sync`] steps of each character.
    pub fn syncs(&self) -> Vec<Vec<String>> {
        self.characters
            .iter()
            .map(|character| {
                let mut names = Vec::new();
                match &character.program {
                    Program::Steps { steps } => visit(steps, &mut |step| {
                        if let Step::Sync { name } = step {
                            names.push(name.clone());
                        }
                    }),
                    #[cfg(feature = "test-scripts")]
                    Program::Script { source } => names.extend(syncs_of_lua(source)),
                }
                names.sort();
                names.dedup();
                names
            })
            .collect()
    }
}

/// The names `sync("…")` is called with in a piece of Luau, where they are plain strings.
#[cfg(feature = "test-scripts")]
fn syncs_of_lua(source: &str) -> Vec<String> {
    let mut names = Vec::new();
    for (at, _) in source.match_indices("sync") {
        let whole = source[..at].chars().next_back().is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'));
        let Some(rest) = source[at + 4..].trim_start().strip_prefix('(') else { continue };
        let rest = rest.trim_start();
        let Some(quote) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') else { continue };
        if let Some(end) = rest[1..].find(quote)
            && whole
        {
            names.push(rest[1..1 + end].to_owned());
        }
    }
    names
}

/// The name scripts know a character of a macro by: its name in lowercase, with `_` for
/// what is not a letter or a digit ("Tank 2" is `tank_2`), as `party.<key>` names it.
pub fn character_key(name: &str) -> String {
    let mut key = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        match c {
            'a'..='z' | '0'..='9' => key.push(c),
            _ if !key.ends_with('_') => key.push('_'),
            _ => {}
        }
    }
    let key = key.trim_matches('_').trim_start_matches(|c: char| c.is_ascii_digit()).chars().take(24).collect::<String>();
    let key = key.trim_matches('_').to_owned();
    match key.as_str() {
        "" => "character".into(),
        "all" | "each" | "member" | "self" | "and" | "or" | "not" | "end" | "for" | "if" | "in" | "do" | "nil" | "true" | "false" => {
            format!("{key}_")
        }
        _ => key,
    }
}

/// The permissions the calls of a piece of Luau need.
#[cfg(feature = "test-scripts")]
fn permissions_of_lua(source: &str) -> Vec<Permission> {
    let calls = |table: &str, functions: &[&str]| {
        source.match_indices(table).any(|(at, _)| {
            // The name itself, not the end of a longer one.
            let whole = source[..at].chars().next_back().is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
            let rest = source[at + table.len()..].trim_start();
            whole
                && rest
                    .strip_prefix('.')
                    .map(str::trim_start)
                    .is_some_and(|rest| functions.iter().any(|function| rest.starts_with(function)))
        })
    };
    let mut found = Vec::new();
    if calls("packets", &["send", "fake_receive"])
        || calls("dialogs", &["skip"])
        || calls("timespace", &["enter", "start", "pull_levers", "reward", "leave"])
    {
        found.push(Permission::Packets);
    }
    if calls("login", &["select_server", "select_character", "logout"]) {
        found.push(Permission::Login);
    }
    let words = source.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
    if words.into_iter().any(|word| word == "client" || word == "clients") {
        found.push(Permission::Party);
    }
    found
}

/// The character of this NosVibeBOT that plays a character of a macro, named by its key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct MacroMember {
    pub character: String,
    pub client_id: String,
}

/// A macro whose trigger is armed, with the characters it then runs with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ArmedMacro {
    pub macro_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<MacroMember>,
}

/// What a character of a macro does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Program {
    /// Cards put together in the UI, run one after the other.
    Steps { steps: Vec<Step> },
    /// Raw Luau, for the tests of the app's engine only.
    #[cfg(feature = "test-scripts")]
    #[cfg_attr(feature = "ts", ts(skip))]
    Script { source: String },
}

impl Program {
    /// Its steps; none for a script.
    pub fn steps(&self) -> &[Step] {
        match self {
            Self::Steps { steps } => steps,
            #[cfg(feature = "test-scripts")]
            Self::Script { .. } => &[],
        }
    }

    /// The Luau it is written in, if it is a script: in the tests of the engine only.
    pub fn script(&self) -> Option<&str> {
        match self {
            Self::Steps { .. } => None,
            #[cfg(feature = "test-scripts")]
            Self::Script { source } => Some(source),
        }
    }
}

/// Something a macro may only do if it says so, because it is more than playing the
/// character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// Send packets to the server, or make the game handle packets, of its own: anything
    /// the game allows, including what gets an account banned.
    Packets,
    /// Leave the game, pick a server and a character.
    Login,
    /// Control the other characters of this NosVibeBOT.
    Party,
}

impl Permission {
    pub const ALL: [Self; 3] = [Self::Packets, Self::Login, Self::Party];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Packets => "packets",
            Self::Login => "login",
            Self::Party => "party",
        }
    }
}

/// When a macro starts by itself. Triggers only fire while the player has armed the
/// macros of a character; a macro can always be started by hand too.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Trigger {
    /// Only when started by hand, or by a point of a route.
    #[default]
    Manual,
    /// Again and again: this long after it last ended (and after arming, the first time).
    #[serde(rename_all = "camelCase")]
    Interval { seconds: u32 },
    /// Whenever all (or any) of the checks hold, at most once per `cooldown_seconds` after
    /// it last ended.
    #[serde(rename_all = "camelCase")]
    Condition {
        checks: Vec<Check>,
        #[serde(default)]
        any: bool,
        #[serde(default = "default_cooldown")]
        cooldown_seconds: u32,
    },
    /// When the character arrives on a map: on this one, or on any.
    #[serde(rename_all = "camelCase")]
    MapEntered {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        map_id: Option<u32>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        map_name: String,
    },
    /// When a packet with this header passes, and contains `contains` if that is not empty.
    Packet {
        direction: PacketDirection,
        header: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        contains: String,
    },
}

fn default_cooldown() -> u32 {
    10
}

/// How long a fight waits for the area to stay clear, as `bot.fight()` does by default.
pub const CLEAR_SECONDS: u32 = 3;

fn default_clear_seconds() -> u32 {
    CLEAR_SECONDS
}

/// How long a map waits for its first monsters, as `map.arrive()` does by default.
pub const SPAWN_SECONDS: u32 = 3;

fn default_spawn_seconds() -> u32 {
    SPAWN_SECONDS
}

/// A kind of item or skill a step or a check is about. `name` and `icon` are for people.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct GameRef {
    pub vnum: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub icon: u16,
}

fn is_zero(value: &u16) -> bool {
    *value == 0
}

/// Whom a skill of a step is cast on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum CastTarget {
    /// The character itself (a buff), or the skill's own target.
    #[default]
    Character,
    /// The nearest monster the bot may attack.
    NearestEnemy,
    /// Another character of the macro (`member` of the step): a heal, a buff.
    Member,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum BotAction {
    Start,
    Stop,
    /// The bot only uses its items (potions); it does not fight, pick up or walk. What a
    /// macro that takes over the bot starts with.
    Standby,
    /// The bot follows its route again, while the macro still has it.
    Route,
    /// The same as `Standby`; kept for macros made before it.
    Pause,
    /// Lets go of the bot: it does what it did before the macro.
    Resume,
}

/// A point of a [`Step::WalkPath`]: a cell walked through, or a portal gone through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct PathPoint {
    pub x: u16,
    pub y: u16,
    /// A portal: the character goes through it, and the path goes on on the map behind.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub portal: bool,
    /// The map behind the portal, if known: where the editor draws the points after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub to: Option<u32>,
}

impl PathPoint {
    pub fn cell(x: u16, y: u16) -> Self {
        Self { x, y, portal: false, to: None }
    }
}

/// One card of a macro made of steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Step {
    /// Walks to a cell and waits until the character is there. The macro fails if the
    /// game finds no way.
    WalkTo {
        x: u16,
        y: u16,
    },
    /// Walks onto the portal at a cell and waits until the game has changed the map.
    UsePortal {
        x: u16,
        y: u16,
    },
    /// Waits until the character is on a map, at most `timeout_seconds` (0: forever).
    #[serde(rename_all = "camelCase")]
    WaitForMap {
        map_id: u32,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        map_name: String,
        #[serde(default)]
        timeout_seconds: u32,
    },
    /// Waits `ms`; with `max_ms` (above `ms`), a random time between the two.
    #[serde(rename_all = "camelCase")]
    Wait {
        ms: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        max_ms: Option<u32>,
    },
    /// The steps to do on one map (a room of a time-space, say): waits until the character
    /// is on `map_id` (any map without one), then up to `spawn_seconds` for the first
    /// monsters there to show up, then does them.
    #[serde(rename_all = "camelCase")]
    MapSteps {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        map_id: Option<u32>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        map_name: String,
        #[serde(default = "default_spawn_seconds")]
        spawn_seconds: u32,
        steps: Vec<Step>,
    },
    /// Uses an item of the main or etc bag.
    UseItem {
        item: GameRef,
    },
    CastSkill {
        skill: GameRef,
        #[serde(default)]
        target: CastTarget,
        /// The character of the macro it is cast on, by its name, for [`CastTarget::Member`].
        #[serde(default, skip_serializing_if = "String::is_empty")]
        member: String,
    },
    /// Fights the monsters around the character until none is left: those the bot's combat
    /// config lets it attack, or only the listed ones.
    #[serde(rename_all = "camelCase")]
    KillMonsters {
        radius: u8,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        monsters: Vec<MonsterKind>,
        #[serde(default)]
        timeout_seconds: u32,
    },
    /// Picks up the items lying around the character that are its to take.
    PickUpItems {
        radius: u8,
    },
    /// Walks through cells one after the other without stopping between them, through the
    /// portals among them onto the next maps, and waits until the character is at the last.
    #[serde(rename_all = "camelCase")]
    WalkPath {
        /// The map it starts on.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        map_id: Option<u32>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        map_name: String,
        points: Vec<PathPoint>,
    },
    /// Walks up to another character of the macro, if it is on the same map.
    GoTo {
        character: String,
    },
    /// Waits until every other character of the macro that has a step of this name has come
    /// to it too (or ended); then they all go on.
    Sync {
        name: String,
    },
    /// What the bot does for the character from now on.
    BotHelp {
        help: BotHelp,
    },
    /// The bot fights where the character is, with its combat, skills, items and drop
    /// configs, until nothing has been left to fight or pick up for `clear_seconds` (so
    /// that monsters that spawn late, or in waves, are fought too); then it stands by again.
    #[serde(rename_all = "camelCase")]
    Fight {
        /// Cells around the character; 0 is the radius of the combat config.
        #[serde(default)]
        radius: u8,
        #[serde(default)]
        timeout_seconds: u32,
        #[serde(default = "default_clear_seconds")]
        clear_seconds: u32,
    },
    /// Walks up to the nearest NPC of a kind and talks to it.
    TalkToNpc {
        npc: GameRef,
    },
    /// Sits down (`true`) or stands up.
    Rest {
        rest: bool,
    },
    Bot {
        action: BotAction,
    },
    SendPacket {
        direction: PacketDirection,
        text: String,
    },
    /// Waits for a packet with this header, at most `timeout_seconds` (0: forever).
    #[serde(rename_all = "camelCase")]
    WaitForPacket {
        direction: PacketDirection,
        header: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        contains: String,
        #[serde(default)]
        timeout_seconds: u32,
    },
    /// A line in the macro's log.
    Log {
        text: String,
    },
    /// A line in the log that the UI brings to the player's attention.
    Notify {
        text: String,
    },
    If {
        checks: Vec<Check>,
        #[serde(default)]
        any: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        then: Vec<Step>,
        #[serde(default, rename = "else", skip_serializing_if = "Vec::is_empty")]
        otherwise: Vec<Step>,
    },
    /// Does the steps this many times; 0 means forever.
    Repeat {
        times: u32,
        steps: Vec<Step>,
    },
    /// Does the steps again and again for as long as the checks hold.
    While {
        checks: Vec<Check>,
        #[serde(default)]
        any: bool,
        steps: Vec<Step>,
    },
    /// Waits until the checks hold, at most `timeout_seconds` (0: forever). The macro fails
    /// if they never do.
    #[serde(rename_all = "camelCase")]
    WaitUntil {
        checks: Vec<Check>,
        #[serde(default)]
        any: bool,
        #[serde(default)]
        timeout_seconds: u32,
    },
    /// Ends the macro here.
    Stop,
    /// From here on, NPC dialogs with nothing to choose (story lines, the mentor of a
    /// time-space) are answered without being shown; with `skip: false`, they are shown
    /// again. Lasts until the macro ends.
    SkipDialogs {
        skip: bool,
    },
    /// Enters a time-space from its stone: walks onto `stone` (or stays where the character
    /// is), waits for the window of the time-space and enters. With `start`, the offer to
    /// start it is answered whenever it comes from then on (on entering, or on the portal out
    /// of the first room).
    #[serde(rename_all = "camelCase")]
    EnterTimeSpace {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        stone: Option<Position>,
        #[serde(default = "yes")]
        start: bool,
        /// How long the window may take to come; 0 is the default (30 s).
        #[serde(default)]
        timeout_seconds: u32,
    },
    /// From here on, answers the offer to start the time-space whenever it comes; waits up
    /// to `timeout_seconds` for it (0: goes on at once). The macro fails if it waited in vain.
    #[serde(rename_all = "camelCase")]
    StartTimeSpace {
        #[serde(default)]
        timeout_seconds: u32,
    },
    /// Pulls the levers lying within `radius` cells (0: on the whole map), the nearest first.
    PullLevers {
        #[serde(default)]
        radius: u8,
    },
    /// Takes the reward of a finished time-space and leaves it.
    #[serde(rename_all = "camelCase")]
    FinishTimeSpace {
        /// Only leaves, without taking the reward.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        leave_only: bool,
    },
}

fn yes() -> bool {
    true
}

/// How a number compares with the value of a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Cmp {
    Below,
    AtMost,
    Equal,
    AtLeast,
    Above,
}

impl Cmp {
    pub fn lua(self) -> &'static str {
        match self {
            Self::Below => "<",
            Self::AtMost => "<=",
            Self::Equal => "==",
            Self::AtLeast => ">=",
            Self::Above => ">",
        }
    }
}

/// Something about the game that holds or not, for `If`, `While`, `WaitUntil` and triggers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Check {
    /// Percent.
    PlayerHp {
        cmp: Cmp,
        value: u32,
    },
    PlayerMp {
        cmp: Cmp,
        value: u32,
    },
    PlayerLevel {
        cmp: Cmp,
        value: u32,
    },
    Gold {
        cmp: Cmp,
        value: u32,
    },
    /// Percent; never holds without a pet.
    PetHp {
        cmp: Cmp,
        value: u32,
    },
    PartnerHp {
        cmp: Cmp,
        value: u32,
    },
    /// Free slots of a bag.
    FreeSlots {
        bag: BagType,
        cmp: Cmp,
        value: u32,
    },
    /// How many of an item the character carries.
    ItemCount {
        item: GameRef,
        cmp: Cmp,
        value: u32,
    },
    /// Living monsters within `radius` cells of the character: any, or the listed kinds.
    MonstersAround {
        radius: u8,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        monsters: Vec<MonsterKind>,
        cmp: Cmp,
        value: u32,
    },
    /// Other players within `radius` cells of the character.
    PlayersAround {
        radius: u8,
        cmp: Cmp,
        value: u32,
    },
    /// Items lying within `radius` cells of the character.
    ItemsAround {
        radius: u8,
        cmp: Cmp,
        value: u32,
    },
    #[serde(rename_all = "camelCase")]
    OnMap {
        map_id: u32,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        map_name: String,
        #[serde(default)]
        not: bool,
    },
    SkillReady {
        skill: GameRef,
        #[serde(default)]
        not: bool,
    },
    BotRunning {
        #[serde(default)]
        not: bool,
    },
    Resting {
        #[serde(default)]
        not: bool,
    },
    Dead {
        #[serde(default)]
        not: bool,
    },
    /// A check about another character of the macro, by its name.
    Of {
        character: String,
        check: Box<Check>,
    },
}

/// Calls `visit` with every step, the nested ones too, in the order they are numbered.
pub fn visit(steps: &[Step], visit_step: &mut impl FnMut(&Step)) {
    for step in steps {
        visit_step(step);
        match step {
            Step::If { then, otherwise, .. } => {
                self::visit(then, visit_step);
                self::visit(otherwise, visit_step);
            }
            Step::Repeat { steps, .. } | Step::While { steps, .. } | Step::MapSteps { steps, .. } => self::visit(steps, visit_step),
            _ => {}
        }
    }
}

// ---- what a NosVibeBOT tells a UI about macros --------------------------------

/// How a run of a macro is going.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Running,
    /// It came to its end, or to `stop()`.
    Finished,
    /// The player, or the end of the client, stopped it.
    Stopped,
    /// It ran into an error, or `fail()`.
    Failed,
}

/// One run of a macro on a client, running or recently ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct MacroRun {
    pub run_id: String,
    pub macro_id: String,
    pub name: String,
    pub state: RunState,
    /// What started it: "by hand", "route point 3", "trigger", …
    pub cause: String,
    /// Unix milliseconds.
    pub started_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ended_at: Option<u64>,
    /// The step each character is at, in the order of the macro's characters (see
    /// [`visit`]); 0 before the first, and for a script.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<u32>,
    /// Why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub error: Option<String>,
    /// Which character of the macro (its place among them) the error is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub character: Option<usize>,
    /// The character that plays each character of the macro.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<MacroMember>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Info,
    Warn,
    Error,
    /// Something the macro wants the player to see.
    Notify,
}

/// A line a macro wrote, or that the app wrote about a macro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct MacroLogLine {
    /// Unix milliseconds.
    pub time: u64,
    pub run_id: String,
    pub name: String,
    pub level: LogLevel,
    pub text: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_macro_may_do_is_found_in_it() {
        assert!(MacroConfig::default().permissions().is_empty());
        let send = Step::SendPacket { direction: PacketDirection::Sent, text: "say hi".into() };
        let mut config = MacroConfig::of_steps(Vec::new());
        config.characters.push(MacroCharacter::new("Healer", Program::Steps { steps: vec![Step::Repeat { times: 0, steps: vec![send] }] }));
        assert_eq!(config.permissions(), vec![Permission::Packets]);
    }

    #[test]
    fn a_macro_survives_json() {
        let mut config = MacroConfig::of_steps(vec![Step::Bot { action: BotAction::Pause }, Step::Stop]);
        config.trigger = Trigger::Condition { checks: vec![Check::Dead { not: false }], any: false, cooldown_seconds: 5 };
        config.characters[0].bot.fight = true;
        let json = serde_json::to_value(&config).unwrap();
        assert_eq!(json["trigger"]["type"], "condition");
        assert_eq!(json["characters"][0]["program"]["steps"][0], serde_json::json!({ "type": "bot", "action": "pause" }));
        assert_eq!(json["characters"][0]["bot"], serde_json::json!({ "items": true, "fight": true, "pickUp": false, "route": false }));
        assert_eq!(serde_json::from_value::<MacroConfig>(json).unwrap(), config);
    }

    #[test]
    fn unapproved_macros_of_an_assistant_are_not_read() {
        let written = r#"{"byAssistant":true,"characters":[{"name":"C","program":{"type":"steps","steps":[]}}]}"#;
        assert!(serde_json::from_str::<MacroConfig>(written).is_err());
        let approved = r#"{"byAssistant":false,"characters":[{"name":"C","program":{"type":"steps","steps":[]}}]}"#;
        assert!(serde_json::from_str::<MacroConfig>(approved).is_ok());
    }

    #[test]
    fn macros_made_before_characters_are_read() {
        let old: MacroConfig =
            serde_json::from_str(r#"{"control":"alongside","bot":{"combat":"c1"},"program":{"type":"steps","steps":[{"type":"stop"}]}}"#)
                .unwrap();
        assert_eq!((old.api, &old.trigger, old.characters.len()), (MACRO_API, &Trigger::Manual, 1));
        let character = &old.characters[0];
        assert_eq!(character.program, Program::Steps { steps: vec![Step::Stop] });
        assert_eq!(character.configs.combat.as_deref(), Some("c1"));
        assert!(character.bot.route);
        let taken: MacroConfig = serde_json::from_str(r#"{"control":"take_over","program":{"type":"steps","steps":[]}}"#).unwrap();
        assert_eq!(taken.characters[0].bot, BotHelp::default());
    }

    #[test]
    fn characters_are_named_for_scripts() {
        assert_eq!(character_key("Tank"), "tank");
        assert_eq!(character_key(" Healer 2 "), "healer_2");
        assert_eq!(character_key("†Crey†"), "crey");
        assert_eq!(character_key("12"), "character");
        assert_eq!(character_key("Each"), "each_");
        let mut config = MacroConfig::default();
        assert!(config.character_problem().is_none());
        config.characters.push(MacroCharacter::new("character", Program::Steps { steps: Vec::new() }));
        assert!(config.character_problem().is_some());
    }
}
