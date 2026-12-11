use std::{collections::HashMap, time::Duration};

use nosvibebot_plugin_api::{
    game::{
        Bag, BagType, Item,
        packets::{Packet, PacketDirection},
    },
    tokio::time::Instant,
};
use serde::Serialize;

const USE_WINDOW: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct Stats {
    xp: [Experience; 3],
    latest: [Option<Progress>; 3],
    morph: Option<i32>,
    ground: HashMap<u64, (u32, u32, bool)>,
    bags: HashMap<(u8, u16), (u32, u32)>,
    pending: HashMap<(u8, u16), Instant>,
    items: HashMap<u32, ItemCount>,
}

#[derive(Clone, Copy, Serialize)]
struct Progress {
    level: u16,
    xp: u64,
    max: u64,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Experience {
    start: Option<Progress>,
    current: Option<Progress>,
    gained: u64,
    level_progress: f64,
    partial: bool,
    #[serde(skip)]
    previous: Option<Progress>,
}

impl Experience {
    fn take(&mut self, next: Progress) {
        self.start.get_or_insert(next);
        self.current = Some(next);
        if let Some(previous) = self.previous.replace(next) {
            match next.level.checked_sub(previous.level) {
                Some(0) if next.max == previous.max && next.xp >= previous.xp => {
                    let delta = next.xp - previous.xp;
                    self.gained = self.gained.saturating_add(delta);
                    self.level_progress += delta as f64 / next.max.max(1) as f64;
                }
                Some(1) if previous.max > 0 => {
                    let remaining = previous.max.saturating_sub(previous.xp);
                    self.gained = self.gained.saturating_add(remaining).saturating_add(next.xp);
                    self.level_progress += remaining as f64 / previous.max as f64 + next.xp as f64 / next.max.max(1) as f64;
                }
                _ => self.partial = true,
            }
        }
    }
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct ItemCount {
    vnum: u32,
    name: Option<String>,
    dropped: u64,
    picked_up: u64,
    used: u64,
}

#[derive(Default, Serialize)]
pub struct View {
    xp: [Experience; 3],
    items: Vec<ItemCount>,
}

impl Stats {
    pub fn start(&mut self) {
        for (track, latest) in self.xp.iter_mut().zip(self.latest) {
            if let Some(latest) = latest {
                track.start.get_or_insert(latest);
                track.current = Some(latest);
                track.previous = Some(latest);
            }
        }
    }

    pub fn reset(&mut self) {
        self.xp = Default::default();
        self.items.clear();
        self.ground.values_mut().for_each(|(_, _, counted)| *counted = false);
        self.pending.clear();
    }

    pub fn pause(&mut self) {
        for xp in &mut self.xp {
            xp.previous = None;
        }
        self.pending.clear();
    }

    pub fn new_map(&mut self) {
        self.ground.clear();
    }

    pub fn seed_bags(&mut self, bags: Vec<Bag>) {
        self.bags.clear();
        for bag in bags {
            let kind = match bag.bag_type {
                BagType::Main => 1,
                BagType::Etc => 2,
                _ => continue,
            };
            for item in bag.items {
                self.bags.insert((kind, item.slot), (item.vnum, u32::from(item.quantity)));
                if !item.name.is_empty() {
                    self.item(item.vnum).name = Some(item.name);
                }
            }
        }
    }

    pub fn learn_drop(&mut self, item: Item) {
        self.ground.entry(u64::from(item.id)).or_insert((u32::from(item.vnum), u32::from(item.quantity), false));
        if !item.name.is_empty() {
            self.item(u32::from(item.vnum)).name = Some(item.name);
        }
    }

    fn item(&mut self, vnum: u32) -> &mut ItemCount {
        self.items.entry(vnum).or_insert_with(|| ItemCount { vnum, ..ItemCount::default() })
    }

    pub fn take(&mut self, packet: &Packet, player: u32, owners: &HashMap<u32, u32>, recording: bool) -> Option<u32> {
        if packet.direction == PacketDirection::Sent && packet.blocked {
            return None;
        }
        let mut words = packet.text.split_whitespace();
        let header = words.next()?;
        match (packet.direction, header) {
            (PacketDirection::Received, "lev") => {
                let values: Vec<_> = words.take(11).map(|word| word.parse::<u64>().ok()).collect();
                for (index, [level, xp, max]) in [[0, 1, 4], [2, 3, 5], [9, 8, 10]].into_iter().enumerate() {
                    if let (Some(Some(level)), Some(Some(xp)), Some(Some(max))) = (values.get(level), values.get(xp), values.get(max))
                        && let Ok(level) = u16::try_from(*level)
                    {
                        let next = Progress { level, xp: *xp, max: *max };
                        self.latest[index] = Some(next);
                        if recording {
                            self.xp[index].take(next);
                        }
                    }
                }
            }
            (PacketDirection::Received, "c_mode") if words.next() == Some("1") && number(&mut words) == Some(player) => {
                if let Some(morph) = words.next().and_then(|word| word.parse::<i32>().ok())
                    && self.morph.replace(morph).is_some_and(|previous| previous != morph)
                {
                    // This game's lev packet reports the active specialist's job gauge.
                    self.latest[1] = None;
                    self.xp[1].previous = None;
                    self.xp[1].partial = self.xp[1].start.is_some();
                }
            }
            (PacketDirection::Received, "drop") => {
                if let (Some(vnum), Some(id), Some(quantity)) =
                    (number(&mut words), words.next().and_then(|word| word.parse().ok()), words.nth(2).and_then(|word| word.parse().ok()))
                {
                    let drop = self.ground.entry(id).or_insert((vnum, quantity, false));
                    if !drop.2 {
                        *drop = (vnum, quantity, recording);
                        if recording {
                            self.item(vnum).dropped += u64::from(quantity);
                        }
                    }
                }
            }
            (PacketDirection::Received, "get") => {
                let picker_type = words.next();
                let picker = number(&mut words);
                let id = words.next().and_then(|word| word.parse::<u64>().ok());
                if let Some((vnum, quantity, counted)) = id.and_then(|id| self.ground.remove(&id))
                    && recording
                    && counted
                    && (picker_type == Some("1") && picker == Some(player)
                        || picker_type == Some("2") && picker.and_then(|id| owners.get(&id)) == Some(&player))
                {
                    self.item(vnum).picked_up += u64::from(quantity);
                }
            }
            (PacketDirection::Received, "out") if words.next() == Some("9") => {
                if let Some(id) = words.next().and_then(|word| word.parse().ok()) {
                    self.ground.remove(&id);
                }
            }
            (PacketDirection::Sent, "u_i") if words.next() == Some("1") && number(&mut words) == Some(player) => {
                if let Some(slot) = slot(&mut words)
                    && let Some(&(vnum, _)) = self.bags.get(&slot)
                {
                    self.pending.insert(slot, Instant::now());
                    return Some(vnum);
                }
            }
            (PacketDirection::Sent, "mvi" | "mve" | "mve2" | "put" | "sell" | "del") => self.pending.clear(),
            (PacketDirection::Received, "ivn") => self.inventory_update(words, recording),
            _ => {}
        }
        None
    }

    fn inventory_update<'a>(&mut self, mut words: impl Iterator<Item = &'a str>, recording: bool) {
        let Some(bag @ (1 | 2)) = words.next().and_then(|word| word.parse::<u8>().ok()) else { return };
        for update in words {
            let mut fields = update.split('.');
            let (Some(slot), Some(vnum)) =
                (fields.next().and_then(|value| value.parse::<u16>().ok()), fields.next().and_then(|value| value.parse::<i32>().ok()))
            else {
                continue;
            };
            let key = (bag, slot);
            let next = if vnum <= 0 {
                None
            } else {
                let Some(amount) = number(&mut fields) else { continue };
                Some((vnum as u32, amount))
            };
            let previous = match next {
                Some(value) => self.bags.insert(key, value),
                None => self.bags.remove(&key),
            };
            if let Some((vnum, previous)) = previous
                && let Some(at) = self.pending.remove(&key)
                && recording
                && at.elapsed() <= USE_WINDOW
                && next.is_none_or(|(new_vnum, _)| new_vnum == vnum)
            {
                self.item(vnum).used += u64::from(previous.saturating_sub(next.map_or(0, |(_, amount)| amount)));
            }
        }
    }

    pub fn snapshot(&self) -> View {
        let mut items: Vec<_> =
            self.items.values().filter(|item| item.dropped > 0 || item.picked_up > 0 || item.used > 0).cloned().collect();
        items.sort_unstable_by_key(|item| item.vnum);
        View { xp: self.xp.clone(), items }
    }
}

fn number<'a>(words: &mut impl Iterator<Item = &'a str>) -> Option<u32> {
    words.next()?.parse().ok()
}

fn slot<'a>(words: &mut impl Iterator<Item = &'a str>) -> Option<(u8, u16)> {
    let bag @ (1 | 2) = words.next()?.parse().ok()? else { return None };
    Some((bag, words.next()?.parse().ok()?))
}
