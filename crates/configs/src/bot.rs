//! What the bot of a character is told to do, and what it reports back.
//!
//! A [`BotConfig`] is everything one bot plays. It is put together from the configs a
//! character was given (see [`crate::config`]), which is where its parts are kept and
//! edited. The UI's TypeScript types are made from these (`pnpm gen:types`).

use serde::{Deserialize, Serialize};

use nosvibebot_game::CompanionKind;

/// Everything the bot of one character needs to know.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", default)]
pub struct BotConfig {
    /// The skills the bot casts in a fight. For every cast it takes the first one in this
    /// order that is ready and whose conditions hold.
    pub skills: Vec<SkillRule>,
    /// The items the bot uses, in and out of fights.
    pub items: Vec<ItemRule>,
    pub combat: CombatConfig,
    /// The routes the bot walks, at most one per map.
    pub routes: Vec<Route>,
    /// Which items lying on the map the bot picks up; nothing without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub drops: Option<DropConfig>,
}

/// When a skill or an item is used. The conditions of a rule combine as its `ConditionMatch`
/// says; a rule without conditions always applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Condition {
    /// HP and MP are percentages, 0–100.
    PlayerHpAbove(u8),
    PlayerHpBelow(u8),
    PlayerMpAbove(u8),
    PlayerMpBelow(u8),
    PartnerHpBelow(u8),
    PartnerMpBelow(u8),
    PetHpBelow(u8),
    PetMpBelow(u8),
    /// At most once in this many seconds.
    Every(u32),
    /// Skills only: monsters the bot may attack within the skill's reach of the character.
    EnemiesMoreThan(u8),
    EnemiesFewerThan(u8),
    /// Skills only: the HP of the monster being attacked.
    TargetHpAbove(u8),
    TargetHpBelow(u8),
}

/// How the conditions of a rule combine. `Every` is a limit rather than a reason: it must
/// hold either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ConditionMatch {
    /// All of them must hold.
    #[default]
    All,
    /// One of them is enough.
    Any,
}

impl ConditionMatch {
    fn is_all(&self) -> bool {
        *self == Self::All
    }
}

/// A skill in the rotation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SkillRule {
    /// Which skill, in the game's skill data. The caster must have it when it is cast.
    pub vnum: u32,
    /// Who casts it: the pet or the partner on one of its keys; the character when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub caster: Option<CompanionKind>,
    /// For showing the rule while the character's skills are not at hand.
    pub name: String,
    pub icon: u16,
    pub enabled: bool,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    #[serde(default, rename = "match", skip_serializing_if = "ConditionMatch::is_all")]
    pub matching: ConditionMatch,
}

/// An item the bot uses, such as a potion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ItemRule {
    /// Which item, in the game's item data.
    pub vnum: u32,
    pub name: String,
    pub icon: u16,
    pub enabled: bool,
    /// The conditions about enemies and the target never hold for an item.
    #[serde(default)]
    pub conditions: Vec<Condition>,
    #[serde(default, rename = "match", skip_serializing_if = "ConditionMatch::is_all")]
    pub matching: ConditionMatch,
}

/// A kind of monster, as lists of monsters name it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MonsterKind {
    /// Which monster, in the game's monster data.
    pub vnum: u16,
    /// Its face in the game's icon archive, as the game picks it; 0 if it is not known.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub icon: u16,
    /// For showing the entry while no such monster is around.
    pub name: String,
}

/// Which monsters the bot fights, and how.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", default)]
pub struct CombatConfig {
    pub filter: MonsterFilter,
    /// The kinds of monster `filter` is about.
    pub monsters: Vec<MonsterKind>,
    /// Kinds of monster to attack before any other, the first of them first. Monsters
    /// that are not listed come last, the nearest first.
    pub priority: Vec<MonsterKind>,
    /// How far from a kill point, in cells, the bot looks for monsters. Without a route
    /// it looks this far from the character.
    pub radius: u8,
    /// Whether the bot makes a monster the game's target before attacking it, as a player
    /// would by clicking on it.
    pub select_target: bool,
    /// Whether the pets and the partner are ordered to attack the same monster.
    pub attack_with_companions: bool,
    /// Whether bosses are left alone, whatever `filter` says.
    pub ignore_bosses: bool,
}

impl Default for CombatConfig {
    fn default() -> Self {
        Self {
            filter: MonsterFilter::default(),
            monsters: Vec::new(),
            priority: Vec::new(),
            radius: 10,
            select_target: true,
            attack_with_companions: false,
            ignore_bosses: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum MonsterFilter {
    /// Attack everything except the listed monsters.
    #[default]
    Blacklist,
    /// Attack only the listed monsters.
    Whitelist,
}

/// Which of the items lying on the map the bot picks up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", default)]
pub struct DropConfig {
    pub filter: DropFilter,
    /// The kinds of item `filter` is about.
    pub items: Vec<DropItem>,
    /// How far from the character, in cells, the bot goes for an item.
    pub radius: u8,
    /// Whether it also goes for items that were dropped for another player. The game lets
    /// only that player have them for a while.
    pub others: bool,
    /// Whether it picks items up while monsters it may attack are near. Otherwise it waits
    /// until they are dealt with.
    pub during_fight: bool,
}

impl Default for DropConfig {
    fn default() -> Self {
        Self { filter: DropFilter::default(), items: Vec::new(), radius: 8, others: false, during_fight: false }
    }
}

impl DropConfig {
    /// Whether the bot picks up an item of this kind.
    pub fn wants(&self, vnum: u32) -> bool {
        let listed = self.items.iter().any(|item| item.vnum == vnum);
        match self.filter {
            DropFilter::Blacklist => !listed,
            DropFilter::Whitelist => listed,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum DropFilter {
    /// Pick up everything except the listed items.
    #[default]
    Blacklist,
    /// Pick up only the listed items.
    Whitelist,
}

/// A kind of item, as the list of a [`DropConfig`] names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DropItem {
    /// Which item, in the game's item data.
    pub vnum: u32,
    /// Its icon in the game's icon archive; 0 if it is not known.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub icon: u16,
    /// For showing the entry while no such item is around.
    pub name: String,
}

fn is_zero(value: &u16) -> bool {
    *value == 0
}

/// The way the bot goes on one map.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Route {
    pub map_id: u32,
    /// The name of the map as the game showed it when the route was made, for people.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub map_name: String,
    pub points: Vec<RoutePoint>,
    /// Whether the bot starts over after the last point. Otherwise it stops there.
    #[serde(default)]
    pub repeat: bool,
    /// Whether the pets and the partner are sent along to every point.
    #[serde(default)]
    pub walk_with_companions: bool,
    /// Go to a random cell up to this many cells from each point instead of the point itself.
    #[serde(default)]
    pub randomize: u8,
    /// Before each round, wait at the first point until a monster the bot may attack is
    /// within the combat radius of it.
    #[serde(default)]
    pub wait_for_monsters: bool,
    /// How long to stay at each point after reaching it (and clearing it, for a kill point).
    #[serde(default)]
    pub wait_at_point_ms: u32,
    /// How long to stay at the last point before the next round.
    #[serde(default)]
    pub wait_at_end_ms: u32,
    /// After the last point, go back with an Amulet of Return (to where the character saved
    /// its place) instead of walking to the first point; the bot stops there if the route
    /// does not `repeat`.
    #[serde(default)]
    pub return_amulet: bool,
}

impl Route {
    /// A route on a map that has no points yet and starts over when it ends.
    pub fn new(map_id: u32) -> Self {
        Self {
            map_id,
            map_name: String::new(),
            points: Vec::new(),
            repeat: true,
            walk_with_companions: false,
            randomize: 0,
            wait_for_monsters: false,
            wait_at_point_ms: 0,
            wait_at_end_ms: 0,
            return_amulet: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RoutePoint {
    pub x: u16,
    pub y: u16,
    pub kind: PointKind,
    /// For a [`PointKind::Macro`]: the id of the macro config to run there.
    #[serde(default, rename = "macro", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub macro_id: Option<String>,
}

impl RoutePoint {
    pub fn new(x: u16, y: u16, kind: PointKind) -> Self {
        Self { x, y, kind, macro_id: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum PointKind {
    /// Go there, ignoring monsters.
    Walk,
    /// Go there, then fight the monsters around it until none are left.
    Kill,
    /// Go onto a portal there and through it: the route of the map behind it goes on.
    Portal,
    /// Go there, then run a macro (one of the character's macros) and go on once it ended.
    Macro,
}

/// What a bot is doing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct BotStatus {
    pub running: bool,
    /// One line for a person, such as "Walking to point 3 of 8". Empty while it is not running.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub activity: String,
    /// Why the bot stopped by itself, if it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions_carry_their_value_next_to_their_type() {
        let json = serde_json::to_string(&Condition::PlayerHpBelow(40)).unwrap();
        assert_eq!(json, r#"{"type":"player_hp_below","value":40}"#);
    }

    #[test]
    fn a_config_may_leave_out_what_it_does_not_set() {
        let config: BotConfig = serde_json::from_str(r#"{"combat":{"radius":6}}"#).unwrap();
        assert_eq!(config.combat.radius, 6);
        assert!(config.combat.select_target);
        assert!(config.routes.is_empty());
    }
}
