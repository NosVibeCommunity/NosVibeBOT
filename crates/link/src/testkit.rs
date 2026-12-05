//! A game that is not there: a [`GameLink`] that answers as a game client would, for the
//! tests of what plays the game. It knows the methods the bot and the macros use, keeps a
//! small world they change, and remembers every call.

use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use nosvibebot_game::{Bag, BagType, Entity, Gauge, InventoryItem, Item, Map, Monster, Player, PlayerClass, Position, Skill, SkillTarget};
use serde_json::{Value as Json, json};

use crate::{CallError, CallFailure, ErrorCode, GameLink};

/// A game with one character on map 1, a few monsters around it and some potions.
pub struct FakeGame {
    pub world: Mutex<World>,
    pub calls: Mutex<Vec<(String, Json)>>,
}

pub struct World {
    pub player: Player,
    pub map: Map,
    pub monsters: Vec<Monster>,
    pub bags: Vec<Bag>,
    /// Lying on the map.
    pub items: Vec<Item>,
    pub portal_arrivals: u32,
    /// Where an Amulet of Return takes the character, and on which map if another one.
    pub saved_place: Position,
    pub saved_map: Option<u32>,
    /// The answer to the server's question whether to go back there, while it asks.
    pub return_asked: Option<String>,
    /// When the dance of an amulet ends and takes the character back, while it dances.
    pub return_due: Option<tokio::time::Instant>,
}

impl World {
    /// The lever `id` becomes a pulled one, as the server has it once its bar's command came.
    pub fn pull(&mut self, id: u32) {
        for item in self.items.iter_mut().filter(|item| item.id == id) {
            item.vnum = match item.vnum {
                1000 => 1045,
                1053 => 1054,
                vnum => vnum,
            };
        }
    }
}

pub fn ground_item(id: u32, vnum: u16, x: u16, y: u16) -> Item {
    Item { id, vnum, name: format!("Item {vnum}"), icon: 0, quantity: 1, owner_id: None, is_quest_item: false, position: Position { x, y } }
}

pub fn gauge(percent: u8) -> Gauge {
    Gauge { percent, current: None, max: None }
}

pub fn monster(id: u32, vnum: u16, x: u16, y: u16) -> Monster {
    Monster {
        id,
        vnum,
        name: format!("Monster {vnum}"),
        level: 1,
        hero_level: 0,
        race: 0,
        icon: 0,
        is_boss: false,
        hp: gauge(100),
        mp: gauge(100),
        position: Position { x, y },
        direction: 0,
        speed: 10,
    }
}

impl FakeGame {
    pub fn new() -> Arc<Self> {
        let player = Player {
            id: 7,
            name: "Hero".into(),
            class: PlayerClass::Archer,
            level: 50,
            hero_level: 0,
            hp: gauge(80),
            mp: gauge(60),
            position: Position { x: 10, y: 10 },
            direction: 0,
            speed: 10,
            title: None,
            family: None,
            is_gm: false,
            portrait_icon: None,
            is_resting: false,
            gold: Some(1234),
            destination: None,
        };
        let map = Map { id: 1, name: "NosVille".into(), width: 100, height: 100, portals: Vec::new() };
        let monsters = vec![monster(1, 333, 12, 10), monster(2, 333, 14, 10), monster(3, 444, 40, 40)];
        let potion = InventoryItem { slot: 0, vnum: 1012, name: "Healing Potion".into(), icon: 1, quantity: 5, kind: None };
        let bags = vec![Bag { bag_type: BagType::Main, slots: Some(48), items: vec![potion] }];
        Arc::new(Self {
            world: Mutex::new(World {
                player,
                map,
                monsters,
                bags,
                items: Vec::new(),
                portal_arrivals: 0,
                saved_place: Position { x: 5, y: 5 },
                saved_map: None,
                return_asked: None,
                return_due: None,
            }),
            calls: Mutex::default(),
        })
    }

    /// The parameters of every call of a method so far.
    pub fn called(&self, method: &str) -> Vec<Json> {
        self.calls.lock().unwrap().iter().filter(|(name, _)| name == method).map(|(_, params)| params.clone()).collect()
    }

    fn answer(&self, method: &str, params: &Json) -> Result<Json, CallFailure> {
        let unavailable = || CallFailure::Rejected(CallError { code: ErrorCode::Unavailable, message: "no".into() });
        let mut world = self.world.lock().unwrap();
        // The dance of an amulet is over: the character is back where it saved its place.
        if world.return_due.is_some_and(|at| tokio::time::Instant::now() >= at) {
            world.return_due = None;
            world.player.position = world.saved_place;
            world.map.id = world.saved_map.unwrap_or(world.map.id);
        }
        Ok(match method {
            "player.get" => serde_json::to_value(&world.player).unwrap(),
            "map.get" => serde_json::to_value(&world.map).unwrap(),
            "entities.list" => {
                let mut entities = vec![Entity::Player(world.player.clone())];
                entities.extend(world.monsters.iter().cloned().map(Entity::Monster));
                entities.extend(world.items.iter().cloned().map(Entity::Item));
                serde_json::to_value(entities).unwrap()
            }
            "inventory.get" => serde_json::to_value(&world.bags).unwrap(),
            "skills.list" => serde_json::to_value(vec![Skill {
                vnum: 220,
                cast_id: 0,
                name: "Shot".into(),
                icon: 0,
                range: 8,
                castable: true,
                target: Some(SkillTarget::Entity),
                cooldown: None,
            }])
            .unwrap(),
            "player.walk" => {
                let (x, y) = (params["x"].as_u64().unwrap() as u16, params["y"].as_u64().unwrap() as u16);
                if x == 999 {
                    return Ok(json!(false));
                }
                world.player.position = Position { x, y };
                if x == 50 && y == 50 {
                    world.map.id = 2;
                }
                // A portal that takes the character only when it arrives on it a second time.
                if x == 60 && y == 60 {
                    world.portal_arrivals += 1;
                    if world.portal_arrivals == 2 {
                        world.map.id = 4;
                    }
                }
                json!(true)
            }
            "skills.use" => {
                let id = params["target"]["id"].as_u64().unwrap_or_default() as u32;
                world.monsters.retain(|monster| monster.id != id);
                Json::Null
            }
            // As in the game (client 0.9.3.3261): its pick-up does nothing when NosVibeBOT calls it.
            "player.pickUp" => Json::Null,
            // The server of a time-space: entering and leaving move the character.
            "packets.inject" if params["direction"] == "sent" => {
                match params["text"].as_str().unwrap() {
                    "wreq 1" => world.map.id = 3,
                    "escape" => world.map.id = 1,
                    // Using an Amulet of Return, as the Confirm of the game's box does: `u_i 1
                    // <character id> <bag> <slot> 0 0 `. It is not used up. The server asks
                    // whether to go back (`rp … #u_i^1^<id>^<bag>^<slot>^1`).
                    text if text.starts_with("u_i 1 ") => {
                        let words: Vec<&str> = text.split(' ').collect();
                        let bag = match words[3] {
                            "1" => BagType::Main,
                            "2" => BagType::Etc,
                            _ => return Err(unavailable()),
                        };
                        let slot: u16 = words[4].parse().unwrap();
                        let kept = world
                            .bags
                            .iter()
                            .filter(|kept| kept.bag_type == bag)
                            .flat_map(|kept| &kept.items)
                            .find(|item| item.slot == slot);
                        assert!(kept.is_some_and(|item| [2071, 10011].contains(&item.vnum)), "no amulet at {bag:?} {slot}");
                        assert_eq!(words[2], world.player.id.to_string());
                        world.return_asked = Some(format!("#u_i^1^{}^{}^{slot}^1", words[2], words[3]));
                    }
                    // The Confirm of that question: the dance. A monster close enough to hit
                    // the character breaks it off; otherwise it takes the character back.
                    text if text.starts_with("#u_i^") => {
                        assert_eq!(world.return_asked.take().as_deref(), Some(text), "an answer to no question");
                        let here = world.player.position;
                        if world
                            .monsters
                            .iter()
                            .any(|monster| monster.position.x.abs_diff(here.x).max(monster.position.y.abs_diff(here.y)) <= 3)
                        {
                            world.player.hp.percent -= 10;
                        } else {
                            world.return_due = Some(tokio::time::Instant::now() + std::time::Duration::from_secs(5));
                        }
                    }
                    // The command of a lever's bar.
                    text if text.starts_with("#git^") => world.pull(text["#git^".len()..].parse().unwrap()),
                    // A click on an item: the server gives it to a character standing by
                    // it, unless it is a lever (which it answers with a bar).
                    text if text.starts_with("get 1 ") => {
                        let id: u32 = text.rsplit(' ').next().unwrap().parse().unwrap();
                        let here = world.player.position;
                        world.items.retain(|item| {
                            let near = item.position.x.abs_diff(here.x) <= 1 && item.position.y.abs_diff(here.y) <= 1;
                            item.id != id || !near || [1000, 1045, 1053, 1054].contains(&item.vnum)
                        });
                    }
                    _ => {}
                }
                Json::Null
            }
            "inventory.use" => {
                let vnum = params["vnum"].as_u64().unwrap() as u32;
                let item = world.bags.iter_mut().flat_map(|bag| &mut bag.items).find(|item| item.vnum == vnum).ok_or_else(unavailable)?;
                // An Amulet of Return only opens the game's "Use the item." box, whose Confirm
                // sends `u_i` (see `packets.inject`).
                if ![2071, 10011].contains(&vnum) {
                    item.quantity -= 1;
                }
                Json::Null
            }
            _ => Json::Null,
        })
    }
}

impl GameLink for FakeGame {
    fn call_raw(&self, method: &'static str, params: Json) -> BoxFuture<'_, Result<Json, CallFailure>> {
        self.calls.lock().unwrap().push((method.to_owned(), params.clone()));
        let answer = self.answer(method, &params);
        Box::pin(async move { answer })
    }
}
