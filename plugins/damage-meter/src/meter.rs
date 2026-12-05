//! What the meter counts, from the packets the server sends: who hit whom and how hard, who
//! died and who came back. Read the way the server builds them (as the server emulator
//! Morkhan does, `WingsAPI.Packets/ServerPackets/Battle`):
//!
//! - `su <caster type> <caster id> <target type> <target id> <skill> <cooldown> <hit
//!   animation> <hit effect> <x> <y> <alive> <hp %> <damage> <hit mode> <reflected> [<hp>
//!   <max hp>]`: a hit. Every hit on the map is sent to everyone on it.
//! - `die <type> <id> <killer type> <killer id>`: an entity died.
//! - `revive 1 <id> …`: a character came back to life.
//! - `in 1 <name> - <id> …`, `in 2 <vnum> <id> <x> <y> <direction> … <owner type> <owner
//!   id> …`, `in 3 <vnum> <id> …`: an entity came onto the map (a monster also when it
//!   respawns, with the id it had).
//!
//! Entity types: 1 a character, 2 an NPC (pets and partners among them), 3 a monster.
//! Damage that names no caster (`dm`, as of a poison) is nobody's to count.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use nosvibebot_plugin_api::game::{Entity, Npc, Player, PlayerClass};
use serde::Serialize;

pub const PLAYER: u8 = 1;
pub const NPC: u8 = 2;
pub const MONSTER: u8 = 3;

/// An entity of the map: its type and id.
pub type Key = (u8, u32);

/// How a hit landed, from the hit mode of `su`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Landed {
    Hit,
    Critical,
    Missed,
    /// No damage was meant (a buff), or the target was out of range.
    Not,
}

impl Landed {
    fn of(mode: i32) -> Self {
        match mode {
            0 | 5 => Self::Hit,
            3 | 6 => Self::Critical,
            1 | 4 | 7 => Self::Missed,
            _ => Self::Not,
        }
    }
}

/// What a packet tells the meter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Hit {
        caster: Key,
        target: Key,
        alive: bool,
        damage: u32,
        landed: Landed,
    },
    Died(Key),
    Revived(u32),
    /// A character came onto the map, with its name.
    Player {
        id: u32,
        name: String,
    },
    /// An NPC came onto the map; `owner` is the character whose pet or partner it is.
    Npc {
        id: u32,
        owner: Option<u32>,
    },
    Monster(u32),
}

/// What a packet from the server tells the meter, if anything.
pub fn read(text: &str) -> Option<Event> {
    let words: Vec<&str> = text.split(' ').collect();
    let number = |at: usize| words.get(at)?.parse::<i64>().ok();
    let key = |at: usize| Some((u8::try_from(number(at)?).ok()?, u32::try_from(number(at + 1)?).ok()?));
    match *words.first()? {
        "su" => Some(Event::Hit {
            caster: key(1)?,
            target: key(3)?,
            alive: number(11)? != 0,
            // A negative damage is no damage.
            damage: u32::try_from(number(13)?).unwrap_or(0),
            landed: Landed::of(i32::try_from(number(14)?).ok()?),
        }),
        "die" => Some(Event::Died(key(1)?)),
        "revive" if number(1)? == i64::from(PLAYER) => Some(Event::Revived(u32::try_from(number(2)?).ok()?)),
        "in" => match u8::try_from(number(1)?).ok()? {
            PLAYER => Some(Event::Player { id: u32::try_from(number(4)?).ok()?, name: (*words.get(2)?).to_owned() }),
            NPC => {
                let owned = number(11) == Some(i64::from(PLAYER));
                let owner = owned.then(|| number(12).and_then(|id| u32::try_from(id).ok())).flatten();
                Some(Event::Npc { id: u32::try_from(number(3)?).ok()?, owner })
            }
            MONSTER => Some(Event::Monster(u32::try_from(number(3)?).ok()?)),
            _ => None,
        },
        _ => None,
    }
}

/// One character's line in the table.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: u32,
    pub name: String,
    /// Known once the character was seen on the map.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<PlayerClass>,
    /// The icon of its portrait, as the game shows it (for `host.image`); known as the class is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portrait: Option<u16>,
    /// The character of the game client the meter is about.
    pub is_self: bool,
    /// What the character itself did, then what its pets and partner did.
    pub damage: u64,
    pub companion_damage: u64,
    pub hits: u32,
    pub criticals: u32,
    pub misses: u32,
    pub max_hit: u32,
    /// Monsters it (or its pets and partner) dealt the last hit to.
    pub kills: u32,
    pub deaths: u32,
}

/// How a character looks in the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub class: PlayerClass,
    pub portrait: Option<u16>,
}

impl Look {
    pub fn of(player: &Player) -> Self {
        Self { class: player.class, portrait: player.portrait_icon }
    }
}

/// The meter as the page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub on: bool,
    /// How long the meter has counted, since it was last reset.
    pub elapsed_ms: u64,
    /// The most damage first.
    pub rows: Vec<Row>,
}

/// The meter of one game client: counts while it is on, from what its character sees.
pub struct Meter {
    character: (u32, String),
    rows: HashMap<u32, Row>,
    names: HashMap<u32, String>,
    looks: HashMap<u32, Look>,
    /// Whose pet or partner an NPC is; `None` for an NPC that is nobody's.
    owners: HashMap<u32, Option<u32>>,
    /// Characters and monsters that died and did not come back yet.
    fallen: HashSet<Key>,
    counted: Duration,
    since: Option<Instant>,
}

impl Meter {
    pub fn new(id: u32, name: &str, look: Option<Look>) -> Self {
        Self {
            character: (id, name.to_owned()),
            rows: HashMap::new(),
            names: HashMap::new(),
            looks: look.map(|look| HashMap::from([(id, look)])).unwrap_or_default(),
            owners: HashMap::new(),
            fallen: HashSet::new(),
            counted: Duration::ZERO,
            since: None,
        }
    }

    /// The character whose client it is.
    pub fn character_id(&self) -> u32 {
        self.character.0
    }

    pub fn is_on(&self) -> bool {
        self.since.is_some()
    }

    pub fn switch(&mut self, on: bool) {
        match (on, self.since) {
            (true, None) => {
                self.since = Some(Instant::now());
                // Who came back to life meanwhile was not seen: a death is counted again.
                self.fallen.clear();
            }
            (false, Some(since)) => {
                self.counted += since.elapsed();
                self.since = None;
            }
            _ => {}
        }
    }

    /// Forgets what was counted; the meter stays on or off.
    pub fn reset(&mut self) {
        self.rows.clear();
        self.fallen.clear();
        self.counted = Duration::ZERO;
        if self.since.is_some() {
            self.since = Some(Instant::now());
        }
    }

    /// Learns who is who from what stands on the map.
    pub fn learn(&mut self, entities: &[Entity]) {
        for entity in entities {
            match entity {
                Entity::Player(player) => {
                    self.name(player.id, &player.name);
                    self.see(player);
                }
                Entity::Npc(Npc { id, owner_id, is_pet, is_partner, .. }) => {
                    self.owners.insert(*id, owner_id.filter(|_| *is_pet || *is_partner));
                }
                _ => {}
            }
        }
    }

    /// The NPCs among these hits whose owner is not known yet: the map is to be looked at
    /// before the hits are taken.
    pub fn strangers<'a>(&self, events: impl IntoIterator<Item = &'a Event>) -> bool {
        events.into_iter().any(|event| matches!(event, Event::Hit { caster: (NPC, id), .. } if !self.owners.contains_key(id)))
    }

    /// Takes what a packet tells. A hit of an NPC whose owner is not known is nobody's.
    pub fn take(&mut self, event: Event) {
        match event {
            Event::Hit { caster, target, alive, damage, landed } => self.hit(caster, target, alive, damage, landed),
            Event::Died(key) => {
                self.fall(key);
            }
            Event::Revived(id) => {
                self.fallen.remove(&(PLAYER, id));
            }
            Event::Player { id, name } => {
                self.name(id, &name);
                self.fallen.remove(&(PLAYER, id));
            }
            Event::Npc { id, owner } => {
                self.owners.insert(id, owner);
            }
            Event::Monster(id) => {
                self.fallen.remove(&(MONSTER, id));
            }
        }
    }

    fn hit(&mut self, caster: Key, target: Key, alive: bool, damage: u32, landed: Landed) {
        // Who the hit counts for: a character, or the owner of a pet or partner.
        let counted = match caster {
            (PLAYER, id) => Some((id, false)),
            (NPC, id) => self.owners.get(&id).copied().flatten().map(|owner| (owner, true)),
            _ => None,
        };
        if caster.0 == PLAYER {
            // Whoever acts is alive.
            self.fallen.remove(&caster);
        }
        if let Some((id, companion)) = counted {
            let row = self.row(id);
            match (landed, companion) {
                (Landed::Hit | Landed::Critical, true) => row.companion_damage += u64::from(damage),
                (Landed::Hit | Landed::Critical, false) => {
                    row.damage += u64::from(damage);
                    row.hits += 1;
                    row.criticals += u32::from(landed == Landed::Critical);
                    row.max_hit = row.max_hit.max(damage);
                }
                (Landed::Missed, false) => row.misses += 1,
                _ => {}
            }
        }
        if alive {
            self.fallen.remove(&target);
        } else if landed != Landed::Not {
            let fell = self.fall(target);
            if fell
                && target.0 == MONSTER
                && let Some((id, _)) = counted
            {
                self.row(id).kills += 1;
            }
        }
    }

    /// Counts the death of a character; true if the entity was alive until now.
    fn fall(&mut self, key: Key) -> bool {
        let fell = self.fallen.insert(key);
        if fell && key.0 == PLAYER {
            self.row(key.1).deaths += 1;
        }
        fell
    }

    /// Learns how a character looks: its class and portrait, which change with its specialist.
    pub fn see(&mut self, player: &Player) {
        let look = Look::of(player);
        self.looks.insert(player.id, look);
        if let Some(row) = self.rows.get_mut(&player.id) {
            (row.class, row.portrait) = (Some(look.class), look.portrait);
        }
    }

    fn name(&mut self, id: u32, name: &str) {
        self.names.insert(id, name.to_owned());
        if let Some(row) = self.rows.get_mut(&id) {
            row.name = name.to_owned();
        }
    }

    fn row(&mut self, id: u32) -> &mut Row {
        let (own, own_name) = &self.character;
        // What the map says first: a name can change (Settings can hide them).
        let fallback = || if id == *own { own_name.clone() } else { format!("#{id}") };
        let name = self.names.get(&id).cloned().unwrap_or_else(fallback);
        let look = self.looks.get(&id).copied();
        let (class, portrait) = (look.map(|look| look.class), look.and_then(|look| look.portrait));
        self.rows.entry(id).or_insert_with(|| Row { id, name, class, portrait, is_self: id == *own, ..Row::default() })
    }

    /// Whether the map is to be looked at for somebody in the table: a character known by its
    /// id only, or whose portrait is not known (one that came onto the map while the meter
    /// counted is named by its `in` packet, which tells nothing of its portrait).
    pub fn has_unknown(&self) -> bool {
        self.rows.values().any(|row| (!row.is_self && !self.names.contains_key(&row.id)) || row.portrait.is_none())
    }

    pub fn snapshot(&self) -> Snapshot {
        let mut rows: Vec<Row> = self.rows.values().cloned().collect();
        rows.sort_by(|a, b| (b.damage + b.companion_damage).cmp(&(a.damage + a.companion_damage)).then(a.name.cmp(&b.name)));
        let elapsed = self.counted + self.since.map(|since| since.elapsed()).unwrap_or_default();
        Snapshot { on: self.is_on(), elapsed_ms: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX), rows }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meter(packets: &[&str]) -> Meter {
        let mut meter = Meter::new(7, "Hero", Some(Look { class: PlayerClass::Archer, portrait: Some(32_120) }));
        meter.switch(true);
        for packet in packets {
            meter.take(read(packet).unwrap_or_else(|| panic!("cannot read {packet}")));
        }
        meter
    }

    fn row(meter: &Meter, id: u32) -> &Row {
        meter.rows.get(&id).unwrap()
    }

    #[test]
    fn a_hit_is_read_as_the_server_builds_it() {
        assert_eq!(
            read("su 1 7 3 2093 220 4 11 4211 0 0 1 82 1520 3 0 9120 11120"),
            Some(Event::Hit { caster: (1, 7), target: (3, 2093), alive: true, damage: 1520, landed: Landed::Critical })
        );
        // A buff on oneself: no damage meant.
        assert_eq!(
            read("su 1 7 1 7 821 30 -1 0 0 0 1 100 0 -1 0"),
            Some(Event::Hit { caster: (1, 7), target: (1, 7), alive: true, damage: 0, landed: Landed::Not })
        );
        assert_eq!(read("in 1 Somebody - 42 30 40 2 0 0 0 1"), Some(Event::Player { id: 42, name: "Somebody".into() }));
        assert_eq!(read("in 2 317 900 10 10 2 100 100 0 0 1 42 3 -1"), Some(Event::Npc { id: 900, owner: Some(42) }));
        assert_eq!(read("in 2 317 901 10 10 2 100 100 0 0 0 -1 3 -1"), Some(Event::Npc { id: 901, owner: None }));
        assert_eq!(read("die 1 42 1 42"), Some(Event::Died((1, 42))));
        assert_eq!(read("revive 1 42 0"), Some(Event::Revived(42)));
        assert_eq!(read("dm 3 2093 400 1"), None);
        assert_eq!(read("su 1 7"), None, "cut short");
    }

    #[test]
    fn damage_hits_criticals_misses_and_the_largest_hit_are_counted_per_character() {
        let meter = meter(&[
            "in 1 Other - 42 30 40 2",
            "su 1 7 3 1 220 4 11 4211 0 0 1 90 1000 0 0",
            "su 1 7 3 1 220 4 11 4211 0 0 1 70 2500 3 0",
            "su 1 7 3 1 220 4 11 4211 0 0 1 70 0 1 0",
            "su 1 42 3 2 220 4 11 4211 0 0 1 70 300 5 0",
            // A monster's hit on a character is nobody's damage.
            "su 3 1 1 7 0 0 0 0 0 0 1 95 200 0 0",
        ]);
        let hero = row(&meter, 7);
        assert_eq!((hero.damage, hero.hits, hero.criticals, hero.misses, hero.max_hit), (3500, 2, 1, 1, 2500));
        assert!(hero.is_self);
        assert_eq!((hero.class, hero.portrait), (Some(PlayerClass::Archer), Some(32_120)));
        let other = row(&meter, 42);
        assert_eq!((other.name.as_str(), other.damage, other.hits), ("Other", 300, 1));
        let snapshot = meter.snapshot();
        assert!(snapshot.on);
        assert_eq!(snapshot.rows.iter().map(|row| row.id).collect::<Vec<_>>(), [7, 42], "the most damage first");
    }

    #[test]
    fn a_pet_or_partner_counts_for_its_owner() {
        let meter = meter(&[
            "in 2 317 900 10 10 2 100 100 0 0 1 7 3 -1",
            "su 2 900 3 1 0 0 0 0 0 0 1 90 400 0 0",
            // An NPC that is nobody's.
            "in 2 318 901 10 10 2 100 100 0 0 0 -1 3 -1",
            "su 2 901 3 1 0 0 0 0 0 0 1 90 999 0 0",
        ]);
        let hero = row(&meter, 7);
        assert_eq!((hero.damage, hero.companion_damage, hero.hits), (0, 400, 0));
        assert_eq!(meter.rows.len(), 1);
        // What is not known yet, the map is looked at for.
        let unknown = read("su 2 950 3 1 0 0 0 0 0 0 1 90 1 0 0").unwrap();
        assert!(meter.strangers([&unknown]));
    }

    #[test]
    fn a_kill_counts_once_per_life_of_the_monster() {
        let meter = meter(&[
            "su 1 7 3 1 220 4 11 4211 0 0 0 0 1000 0 0",
            // Two hits in the same moment, both after it died.
            "su 1 7 3 1 220 4 11 4211 0 0 0 0 1000 5 0",
            // It respawns with the same id, and dies again.
            "in 3 333 1 10 10 2",
            "su 1 7 3 1 220 4 11 4211 0 0 0 0 1000 0 0",
        ]);
        assert_eq!(row(&meter, 7).kills, 2);
    }

    #[test]
    fn a_death_counts_once_until_the_character_lives_again() {
        let meter =
            meter(&["su 3 1 1 42 0 0 0 0 0 0 0 0 5000 0 0", "die 1 42 1 42", "revive 1 42 0", "su 3 1 1 42 0 0 0 0 0 0 0 0 5000 0 0"]);
        let other = row(&meter, 42);
        assert_eq!((other.deaths, other.damage, other.name.as_str()), (2, 0, "#42"));
        assert!(meter.has_unknown());
    }

    #[test]
    fn somebody_who_came_while_it_counted_is_looked_up_until_their_portrait_is_known() {
        let mut meter = meter(&["in 1 Other - 42 30 40 2", "su 1 42 3 1 220 4 11 4211 0 0 1 90 1000 0 0"]);
        // Named by the packet, but how it looks is not in it.
        assert!(meter.has_unknown());
        let player: Player = serde_json::from_value(serde_json::json!({
            "id": 42, "name": "Other", "class": "magician", "level": 1, "heroLevel": 0,
            "hp": { "percent": 100 }, "mp": { "percent": 100 }, "position": { "x": 30, "y": 40 },
            "direction": 2, "speed": 10, "isGm": false, "portraitIcon": 32_140
        }))
        .unwrap();
        meter.learn(&[Entity::Player(player)]);
        assert_eq!((row(&meter, 42).portrait, row(&meter, 42).class), (Some(32_140), Some(PlayerClass::Magician)));
        assert!(!meter.has_unknown());
    }

    #[test]
    fn a_reset_forgets_the_counts_but_not_who_is_who() {
        let mut meter = meter(&["in 1 Other - 42 30 40 2", "su 1 42 3 1 220 4 11 4211 0 0 1 90 1000 0 0"]);
        meter.reset();
        assert!(meter.snapshot().rows.is_empty());
        meter.take(read("su 1 42 3 1 220 4 11 4211 0 0 1 90 10 0 0").unwrap());
        assert_eq!(row(&meter, 42).name, "Other");
        meter.switch(false);
        assert!(!meter.snapshot().on);
    }
}
