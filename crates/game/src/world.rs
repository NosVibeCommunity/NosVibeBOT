//! The game data model: what NosVibeBOT knows about a game client.
//!
//! These types are the vocabulary shared by every layer — the DLL produces them, the app
//! passes them on, the UI shows them — and they are what a future public SDK will
//! expose. Keep them about the *game*, grouped per entity, never about how they were read.
//! The UI's TypeScript types are made from these (`pnpm gen:types`).
//! apps/dll/DATA.md documents every field and where the game keeps it.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// Anything that stands on a map. Serialized with a `type` field naming the kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Entity {
    Player(Player),
    Monster(Monster),
    Npc(Npc),
    Item(Item),
}

impl Entity {
    /// What tells this entity apart from every other one on its map.
    pub fn key(&self) -> EntityKey {
        let (kind, id) = match self {
            Self::Player(player) => (EntityType::Player, player.id),
            Self::Monster(monster) => (EntityType::Monster, monster.id),
            Self::Npc(npc) => (EntityType::Npc, npc.id),
            Self::Item(item) => (EntityType::Item, item.id),
        };
        EntityKey { kind, id }
    }

    pub fn position(&self) -> Position {
        match self {
            Self::Player(player) => player.position,
            Self::Monster(monster) => monster.position,
            Self::Npc(npc) => npc.position,
            Self::Item(item) => item.position,
        }
    }

    /// Where it faces; items face nowhere.
    pub fn direction(&self) -> Option<u8> {
        match self {
            Self::Player(player) => Some(player.direction),
            Self::Monster(monster) => Some(monster.direction),
            Self::Npc(npc) => Some(npc.direction),
            Self::Item(_) => None,
        }
    }

    /// This entity, standing where `other` stands and facing the way it faces.
    pub fn placed_like(mut self, other: &Entity) -> Self {
        let position = other.position();
        let direction = other.direction().unwrap_or_default();
        match &mut self {
            Self::Player(player) => (player.position, player.direction) = (position, direction),
            Self::Monster(monster) => (monster.position, monster.direction) = (position, direction),
            Self::Npc(npc) => (npc.position, npc.direction) = (position, direction),
            Self::Item(item) => item.position = position,
        }
        self
    }
}

/// Identifies an entity on a map: ids are unique per kind, not across kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct EntityKey {
    #[serde(rename = "type")]
    pub kind: EntityType,
    pub id: u32,
}

/// An entity that went somewhere else, and changed in no other way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct EntityMove {
    #[serde(rename = "type")]
    pub kind: EntityType,
    pub id: u32,
    pub x: u16,
    pub y: u16,
    /// Where it faces now; absent for items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub direction: Option<u8>,
}

/// What happened on a map since its entities were last reported.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct EntityChanges {
    /// Entities that appeared, or changed in some other way than by moving; in full.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub updated: Vec<Entity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<EntityMove>,
    /// Entities that are no longer on the map.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<EntityKey>,
}

impl EntityChanges {
    /// What happened on a map between two looks at it.
    pub fn between(before: &[Entity], after: &[Entity]) -> Self {
        let mut previous: HashMap<EntityKey, &Entity> = before.iter().map(|entity| (entity.key(), entity)).collect();
        let mut changes = Self::default();

        for entity in after {
            let EntityKey { kind, id } = entity.key();
            match previous.remove(&entity.key()) {
                Some(old) if old == entity => {}
                // Walking is by far the most common change, and the cheapest to describe.
                Some(old) if old.clone().placed_like(entity) == *entity => {
                    let Position { x, y } = entity.position();
                    changes.moved.push(EntityMove { kind, id, x, y, direction: entity.direction() });
                }
                _ => changes.updated.push(entity.clone()),
            }
        }
        // Whatever was not seen again is gone.
        changes.removed = before.iter().map(Entity::key).filter(|key| previous.contains_key(key)).collect();
        changes
    }

    pub fn is_empty(&self) -> bool {
        self.updated.is_empty() && self.moved.is_empty() && self.removed.is_empty()
    }
}

/// The kinds of [`Entity`], for asking about some of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum EntityType {
    Player,
    Monster,
    Npc,
    Item,
}

/// A character: the one the client is logged in with, or another one on the same map.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Player {
    /// Character id, unique per server.
    pub id: u32,
    pub name: String,
    pub class: PlayerClass,
    pub level: u8,
    /// 0 for characters without hero levels.
    pub hero_level: u8,
    /// Absolute amounts are known only for the client's own character.
    pub hp: Gauge,
    pub mp: Gauge,
    pub position: Position,
    /// Where the entity faces: a number from 0 to 7, as the game sends it.
    pub direction: u8,
    /// Movement speed, in the game's own unit.
    pub speed: u8,
    /// The title shown above the character.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub title: Option<Title>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub family: Option<Family>,
    /// Whether the game shows this character as a game master.
    pub is_gm: bool,
    /// Id of the portrait the game shows for this character, in the game's icon archive: as
    /// itself, in its specialist, or as the monster it looks like.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub portrait_icon: Option<u16>,
    /// Whether the character sits.
    #[serde(default)]
    pub is_resting: bool,
    /// The gold the character carries. Known only for the client's own character, once the
    /// game has its inventory window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub gold: Option<u32>,
    /// The cell the character is walking to; absent while it stands still. Known only for the
    /// client's own character.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub destination: Option<Position>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum PlayerClass {
    Adventurer,
    Swordsman,
    Archer,
    Magician,
    MartialArtist,
    /// A class this version does not know yet.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Title {
    /// The item the title comes from.
    pub vnum: u32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Family {
    pub id: u32,
    /// As shown above the character, which includes the member's rank for officers.
    pub name: String,
}

/// A monster on the map.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Monster {
    /// Unique among the monsters of the map.
    pub id: u32,
    /// Which monster this is, in the game's monster data.
    pub vnum: u16,
    /// In the game's language.
    pub name: String,
    pub level: u8,
    /// 0 until the game has been told otherwise, which happens when the monster is targeted.
    pub hero_level: u8,
    /// The race number from the game's monster data.
    pub race: u8,
    /// Its face in the game's icon archive, as the game picks it; 0 if it has none. The archive
    /// lacks a picture for some of these ids.
    #[serde(default)]
    pub icon: u16,
    /// A boss: the game's monster data marks its kind as one, or the server shows its HP in
    /// the boss bar of a raid, time-space or dungeon.
    #[serde(default)]
    pub is_boss: bool,
    pub hp: Gauge,
    pub mp: Gauge,
    pub position: Position,
    /// Where the entity faces: a number from 0 to 7, as the game sends it.
    pub direction: u8,
    pub speed: u8,
}

/// A non-player character: a shopkeeper or quest giver, or somebody's pet or partner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Npc {
    /// Unique among the NPCs of the map.
    pub id: u32,
    pub vnum: u16,
    pub name: String,
    pub level: u8,
    pub hero_level: u8,
    pub race: u8,
    /// Its face in the game's icon archive, as the game picks it; 0 if it has none.
    #[serde(default)]
    pub icon: u16,
    pub hp: Gauge,
    pub mp: Gauge,
    pub position: Position,
    /// Where the entity faces: a number from 0 to 7, as the game sends it.
    pub direction: u8,
    pub speed: u8,
    /// Character id of the player this pet or partner belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub owner_id: Option<u32>,
    /// Whether this is a player's partner.
    pub is_partner: bool,
    /// Whether this is a player's pet.
    pub is_pet: bool,
}

/// An item lying on the map.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Unique among the items lying on the map.
    pub id: u32,
    /// Which item this is, in the game's item data.
    pub vnum: u16,
    pub name: String,
    /// Id of its icon in the game's icon archive, as the inventory shows it.
    #[serde(default)]
    pub icon: u16,
    pub quantity: u32,
    /// Character id of the player the item was dropped for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub owner_id: Option<u32>,
    pub is_quest_item: bool,
    pub position: Position,
}

/// A depletable resource such as HP or MP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Gauge {
    /// 0–100. Always known.
    pub percent: u8,
    /// Absolute amounts. The game only knows them for the client's own character, and only
    /// while its status bar is available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub current: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub max: Option<u32>,
}

/// A cell on the current map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Position {
    pub x: u16,
    pub y: u16,
}

/// The map the player is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Map {
    pub id: u32,
    /// As shown in the game, in the game's language; empty if it could not be read.
    pub name: String,
    /// Size in cells.
    pub width: u16,
    pub height: u16,
    /// The ways out of the map the game knows; those the server reports as disabled are not among them.
    #[serde(default)]
    pub portals: Vec<Portal>,
}

/// A way from a map to another one. The game goes through it by itself when the character
/// ends a walk on one of the cells of its `area`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Portal {
    /// The cell the game draws it on.
    pub position: Position,
    /// The cells that lead through it: usually the cell itself and the eight around it.
    pub area: Area,
    /// The map behind it; absent if the server named none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub target_map: Option<u32>,
    /// The number the server gives its kind, unchanged; it picks how the game draws the portal.
    #[serde(rename = "type")]
    pub portal_type: i16,
    /// The number the server gives it, unchanged.
    pub id: i16,
}

/// A rectangle of cells; both corners belong to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Area {
    pub from: Position,
    pub to: Position,
}

impl Area {
    pub fn contains(&self, cell: Position) -> bool {
        (self.from.x..=self.to.x).contains(&cell.x) && (self.from.y..=self.to.y).contains(&cell.y)
    }
}

/// A bag of a character, as the game's inventory window divides them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Bag {
    #[serde(rename = "type")]
    pub bag_type: BagType,
    /// How many slots the character may use; the game limits only the first three bags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub slots: Option<u8>,
    /// The filled slots, in slot order.
    pub items: Vec<InventoryItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum BagType {
    Equipment,
    Main,
    Etc,
    Specialists,
    Costumes,
}

/// A stack of items in a bag. (An [`Item`] is one lying on the map.)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct InventoryItem {
    /// Position in its bag, from 0.
    pub slot: u16,
    /// Which item it is, in the game's item data.
    pub vnum: u32,
    /// In the game's language.
    pub name: String,
    /// Id of its icon in the game's icon archive.
    pub icon: u16,
    pub quantity: u16,
    /// Present for the items that restore HP or MP when used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub kind: Option<ItemKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Potion,
    Food,
    Snack,
}

/// A skill the character has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    /// Which skill it is, in the game's skill data.
    pub vnum: u32,
    /// What the packets that use the skill call it.
    pub cast_id: u16,
    /// In the game's language.
    pub name: String,
    /// Id of its icon in the game's icon archive.
    pub icon: u16,
    /// How far it reaches, in cells.
    pub range: u16,
    /// False for what the skill bar lists but the character cannot cast, such as a passive skill.
    pub castable: bool,
    /// What it is cast on; absent if the game says something this version does not know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub target: Option<SkillTarget>,
    /// Present while the skill cannot be used again yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub cooldown: Option<Cooldown>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SkillTarget {
    /// Somebody else, who must be targeted first.
    Entity,
    #[serde(rename = "self")]
    Caster,
    /// The target if there is one, the caster otherwise.
    SelfOrEntity,
    /// A place on the map.
    Cell,
}

/// A cooldown that is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Cooldown {
    pub total_ms: u32,
    /// At the moment the skill was read.
    pub remaining_ms: u32,
}

/// A pet or partner that follows the character.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Companion {
    /// Its id among the NPCs of the map.
    pub id: u32,
    pub kind: CompanionKind,
    /// The skills the game shows for its kind; two companions of one kind would list the same.
    pub skills: Vec<CompanionSkill>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum CompanionKind {
    Pet,
    Partner,
}

/// A skill of a companion, on the key the game puts it on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct CompanionSkill {
    /// The key, 0..2.
    pub slot: u8,
    /// `castable` is false for what the companion's keys do not cast.
    #[serde(flatten)]
    pub skill: Skill,
}

/// Everything known about a client that has a character in the game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct GameState {
    pub player: Player,
    pub map: Map,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u32, x: u16, quantity: u32) -> Entity {
        let position = Position { x, y: 5 };
        Entity::Item(Item { id, vnum: 1, name: "Seed".into(), icon: 0, quantity, owner_id: None, is_quest_item: false, position })
    }

    #[test]
    fn changes_tell_moves_updates_and_removals_apart() {
        let before = [item(1, 10, 1), item(2, 10, 1), item(3, 10, 1), item(4, 10, 1)];
        let after = [item(1, 10, 1), item(2, 11, 1), item(3, 10, 7), item(5, 10, 1)];

        let changes = EntityChanges::between(&before, &after);

        assert_eq!(changes.moved.iter().map(|m| (m.id, m.x)).collect::<Vec<_>>(), [(2, 11)]);
        assert_eq!(changes.updated, [item(3, 10, 7), item(5, 10, 1)]);
        assert_eq!(changes.removed, [EntityKey { kind: EntityType::Item, id: 4 }]);
    }

    #[test]
    fn a_map_is_read_with_or_without_portals() {
        let old: Map = serde_json::from_str(r#"{"id":1,"name":"NosVille","width":160,"height":180}"#).unwrap();
        assert!(old.portals.is_empty());

        let json = r#"{"id":1,"name":"NosVille","width":160,"height":180,"portals":[
            {"position":{"x":79,"y":2},"area":{"from":{"x":78,"y":1},"to":{"x":80,"y":3}},"type":-1,"id":3,"targetMap":2},
            {"position":{"x":0,"y":90},"area":{"from":{"x":0,"y":89},"to":{"x":1,"y":91}},"type":5,"id":4}]}"#;
        let map: Map = serde_json::from_str(json).unwrap();
        assert_eq!(map.portals[0].target_map, Some(2));
        assert_eq!(map.portals[0].portal_type, -1);
        assert!(map.portals[0].area.contains(Position { x: 80, y: 1 }));
        assert!(!map.portals[0].area.contains(Position { x: 81, y: 2 }));
        assert_eq!(map.portals[1].target_map, None);
        assert_eq!(serde_json::from_value::<Map>(serde_json::to_value(&map).unwrap()).unwrap(), map);
    }

    #[test]
    fn a_companion_skill_is_a_skill_with_its_key() {
        let json = r#"{"id":9,"kind":"partner","skills":[{"slot":2,"vnum":1500,"castId":0,"name":"Strike",
            "icon":7,"range":2,"castable":true,"target":"entity","cooldown":{"totalMs":3000,"remainingMs":10}}]}"#;
        let companion: Companion = serde_json::from_str(json).unwrap();
        assert_eq!(companion.kind, CompanionKind::Partner);
        assert_eq!(companion.skills[0].slot, 2);
        assert_eq!(companion.skills[0].skill.vnum, 1500);
        assert_eq!(serde_json::from_value::<Companion>(serde_json::to_value(&companion).unwrap()).unwrap(), companion);
    }

    #[test]
    fn an_unchanged_map_has_no_changes() {
        let map = [item(1, 10, 1)];
        assert!(EntityChanges::between(&map, &map).is_empty());
    }
}
