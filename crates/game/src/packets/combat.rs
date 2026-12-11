//! Combat events, from the packets the server sends: who hit whom and how hard, who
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

/// What a packet tells about combat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Hit {
        caster: Key,
        target: Key,
        alive: bool,
        damage: u32,
        landed: Landed,
        max_hp: Option<u32>,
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
    Monster {
        id: u32,
        vnum: Option<u16>,
    },
}

/// Reads a combat event from a server packet.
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
            max_hp: number(17).and_then(|hp| u32::try_from(hp).ok()).filter(|&hp| hp > 0),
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
            MONSTER => {
                Some(Event::Monster { id: u32::try_from(number(3)?).ok()?, vnum: number(2).and_then(|vnum| u16::try_from(vnum).ok()) })
            }
            _ => None,
        },
        _ => None,
    }
}
