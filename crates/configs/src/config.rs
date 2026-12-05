//! Configs: what a bot is told to do, cut into pieces that are kept, shared and combined
//! on their own.
//!
//! A [`Config`] is one piece: how to fight, which skills to cast, which items to use, the
//! route on one map, or what to do with packets. A player's collection of them is `.yaml`
//! files in the data folder, in the very shape defined here, which is also what the
//! Configs page downloads and takes back. A [`Loadout`] says which configs a character plays.
//!
//! The UI's TypeScript types are made from these (`pnpm gen:types`).

use serde::{Deserialize, Serialize};

use crate::{
    bot::{BotConfig, CombatConfig, DropConfig, ItemRule, Route, SkillRule},
    macros::MacroConfig,
};
use nosvibebot_game::packets::PacketRule;

/// Version of the shape of a [`Config`], written into every file as `nosvibebot`.
pub const FORMAT: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ConfigKind {
    Combat,
    Skills,
    Items,
    Route,
    Drops,
    Packets,
    Macro,
}

impl ConfigKind {
    pub const ALL: [Self; 7] = [Self::Combat, Self::Skills, Self::Items, Self::Route, Self::Drops, Self::Packets, Self::Macro];

    /// As it is written in files and addresses.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Combat => "combat",
            Self::Skills => "skills",
            Self::Items => "items",
            Self::Route => "route",
            Self::Drops => "drops",
            Self::Packets => "packets",
            Self::Macro => "macro",
        }
    }
}

/// The skills the bot casts in a fight. For every cast it takes the first rule in this
/// order whose skill is ready and whose conditions hold.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct SkillsConfig {
    pub rules: Vec<SkillRule>,
}

/// The items the bot uses, in and out of fights.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct ItemsConfig {
    pub rules: Vec<ItemRule>,
}

/// What is done with the packets of the game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct PacketsConfig {
    /// Packets that are dropped instead of reaching the server or the game.
    pub blocked: Vec<PacketRule>,
}

/// What a config says, by its kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", content = "config", rename_all = "snake_case")]
pub enum ConfigBody {
    Combat(CombatConfig),
    Skills(SkillsConfig),
    Items(ItemsConfig),
    /// The route on one map.
    Route(Route),
    Drops(DropConfig),
    Packets(PacketsConfig),
    /// A workflow of the player's own; see [`crate::macros`].
    Macro(MacroConfig),
}

impl ConfigBody {
    pub fn kind(&self) -> ConfigKind {
        match self {
            Self::Combat(_) => ConfigKind::Combat,
            Self::Skills(_) => ConfigKind::Skills,
            Self::Items(_) => ConfigKind::Items,
            Self::Route(_) => ConfigKind::Route,
            Self::Drops(_) => ConfigKind::Drops,
            Self::Packets(_) => ConfigKind::Packets,
            Self::Macro(_) => ConfigKind::Macro,
        }
    }

    /// The config of a kind that says nothing yet.
    pub fn empty(kind: ConfigKind, map_id: u32) -> Self {
        match kind {
            ConfigKind::Combat => Self::Combat(CombatConfig::default()),
            ConfigKind::Skills => Self::Skills(SkillsConfig::default()),
            ConfigKind::Items => Self::Items(ItemsConfig::default()),
            ConfigKind::Route => Self::Route(Route::new(map_id)),
            ConfigKind::Drops => Self::Drops(DropConfig::default()),
            ConfigKind::Packets => Self::Packets(PacketsConfig::default()),
            ConfigKind::Macro => Self::Macro(MacroConfig::default()),
        }
    }
}

/// One config of a collection. As a file:
///
/// ```yaml
/// nosvibebot: 1
/// id: 6f1c…
/// name: Archer, single target
/// description: Head Shot first, Triple Arrow on groups.
/// kind: skills
/// config:
///   rules: […]
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Config {
    /// [`FORMAT`] when it was written.
    #[serde(default = "format")]
    pub nosvibebot: u32,
    /// A UUID: the name of its file, and what loadouts and routes call it by.
    pub id: String,
    pub name: String,
    /// What it is about, in the words of whoever made it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(flatten)]
    pub body: ConfigBody,
}

fn format() -> u32 {
    FORMAT
}

/// The configs a character plays, by their ids. A kind without a config is played as an
/// empty one: nothing is cast, nothing is used, nothing is picked up, every monster is fought.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Loadout {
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
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub packets: Option<String>,
    /// Any number of routes; of two for the same map the first one counts.
    pub routes: Vec<String>,
    /// The macros the character has at hand: to start by hand, by their triggers, or from
    /// a point of a route.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macros: Vec<String>,
}

impl Loadout {
    /// The ids of every config the loadout names.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        [&self.combat, &self.skills, &self.items, &self.drops, &self.packets]
            .into_iter()
            .flatten()
            .chain(&self.routes)
            .chain(&self.macros)
            .map(String::as_str)
    }

    /// What a bot plays when it is given this loadout. `find` looks a config up by its id;
    /// a config that is missing or of another kind than its place counts as not chosen.
    pub fn assemble<'a>(&self, find: impl Fn(&str) -> Option<&'a Config>) -> (BotConfig, PacketsConfig) {
        let body = |id: &Option<String>| id.as_deref().and_then(&find).map(|config| &config.body);
        let mut bot = BotConfig::default();
        if let Some(ConfigBody::Combat(combat)) = body(&self.combat) {
            bot.combat = combat.clone();
        }
        if let Some(ConfigBody::Skills(skills)) = body(&self.skills) {
            bot.skills = skills.rules.clone();
        }
        if let Some(ConfigBody::Items(items)) = body(&self.items) {
            bot.items = items.rules.clone();
        }
        if let Some(ConfigBody::Drops(drops)) = body(&self.drops) {
            bot.drops = Some(drops.clone());
        }
        for id in &self.routes {
            if let Some(Config { body: ConfigBody::Route(route), .. }) = find(id)
                && !bot.routes.iter().any(|known| known.map_id == route.map_id)
            {
                bot.routes.push(route.clone());
            }
        }
        let packets = match body(&self.packets) {
            Some(ConfigBody::Packets(packets)) => packets.clone(),
            _ => PacketsConfig::default(),
        };
        (bot, packets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(id: &str, body: ConfigBody) -> Config {
        Config { nosvibebot: FORMAT, id: id.into(), name: id.into(), description: String::new(), body }
    }

    #[test]
    fn a_config_names_its_kind_next_to_what_it_says() {
        let json = serde_json::to_value(config("a", ConfigBody::Skills(SkillsConfig::default()))).unwrap();
        assert_eq!(json, serde_json::json!({ "nosvibebot": 1, "id": "a", "name": "a", "kind": "skills", "config": { "rules": [] } }));
        let back: Config = serde_json::from_value(json).unwrap();
        assert_eq!(back.body.kind(), ConfigKind::Skills);
    }

    #[test]
    fn a_config_survives_being_a_yaml_file() {
        use crate::bot::{Condition, PointKind, RoutePoint, SkillRule};

        let rule = SkillRule {
            vnum: 835,
            caster: None,
            name: "Head Shot".into(),
            icon: 12,
            enabled: true,
            conditions: vec![Condition::TargetHpAbove(50)],
            matching: Default::default(),
        };
        let pet = SkillRule { vnum: 1500, caster: Some(nosvibebot_game::CompanionKind::Pet), ..rule.clone() };
        let route = Route { points: vec![RoutePoint::new(3, 4, PointKind::Portal)], ..Route::new(2) };
        for body in [ConfigBody::Skills(SkillsConfig { rules: vec![pet, rule] }), ConfigBody::Route(route)] {
            let config = config("6f1c0c1e-0000-4000-8000-000000000000", body);
            let yaml = serde_yaml::to_string(&config).unwrap();
            assert_eq!(serde_yaml::from_str::<Config>(&yaml).unwrap(), config, "{yaml}");
        }
    }

    #[test]
    fn a_loadout_takes_one_route_per_map_and_skips_what_is_missing() {
        let configs = [
            config("r1", ConfigBody::Route(Route::new(2))),
            config("r2", ConfigBody::Route(Route { repeat: false, ..Route::new(2) })),
            config("c", ConfigBody::Combat(CombatConfig { radius: 4, ..CombatConfig::default() })),
        ];
        let loadout = Loadout {
            combat: Some("c".into()),
            skills: Some("gone".into()),
            routes: vec!["r1".into(), "r2".into(), "c".into()],
            ..Loadout::default()
        };
        let (bot, packets) = loadout.assemble(|id| configs.iter().find(|config| config.id == id));
        assert_eq!(bot.combat.radius, 4);
        assert!(bot.skills.is_empty());
        assert_eq!(bot.routes, vec![Route::new(2)]);
        assert!(packets.blocked.is_empty());
    }
}
