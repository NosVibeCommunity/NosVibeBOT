use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use nosvibebot_plugin_api::tokio::time::Instant;
use serde::Serialize;

#[derive(Clone, Copy, Serialize)]
pub struct Consumable {
    pub item: u32,
    pub buff: u32,
    variants: &'static [u32],
    also: &'static [u32],
}

// Item.dat and Card.dat. Arena variants have different buff IDs.
pub const ITEMS: [Consumable; 9] = [
    Consumable { item: 1246, buff: 116, variants: &[9020], also: &[] },
    Consumable { item: 1247, buff: 117, variants: &[9021], also: &[] },
    Consumable { item: 1248, buff: 118, variants: &[9022], also: &[] },
    Consumable { item: 13795, buff: 4408, variants: &[], also: &[] },
    Consumable { item: 1249, buff: 119, variants: &[9023], also: &[] },
    Consumable { item: 2566, buff: 880, variants: &[], also: &[868] },
    Consumable { item: 2596, buff: 874, variants: &[], also: &[867] },
    Consumable { item: 2594, buff: 867, variants: &[], also: &[874] },
    Consumable { item: 1232, buff: 114, variants: &[], also: &[] },
];

impl Consumable {
    pub fn contains(&self, item: u32) -> bool {
        self.item == item || self.variants.contains(&item)
    }

    fn buffs(&self) -> impl Iterator<Item = u32> + '_ {
        std::iter::once(self.buff).chain(self.also.iter().copied())
    }

    fn shares_buff_with(&self, key: u32) -> bool {
        ITEMS.iter().any(|other| other.item == key && other.buffs().any(|buff| self.buffs().any(|id| id == buff)))
    }
}

#[derive(Default)]
pub struct Renewal {
    pub enabled: HashSet<u32>,
    active: HashSet<u32>,
    pending: HashMap<u32, (u32, Instant)>,
    armed: HashMap<u32, u32>,
}

impl Renewal {
    pub fn disarm(&mut self) {
        self.pending.clear();
        self.armed.clear();
        self.active.clear();
    }

    pub fn configure(&mut self, enabled: HashSet<u32>) {
        self.pending.retain(|key, _| enabled.contains(key));
        self.armed.retain(|key, _| enabled.contains(key));
        self.enabled = enabled;
    }

    pub fn used(&mut self, vnum: u32) {
        let Some(item) = ITEMS.iter().find(|item| item.contains(vnum)) else { return };
        // Two meals can apply the same buffs. Only the last one used may be renewed.
        self.pending.retain(|key, _| !item.shares_buff_with(*key));
        self.pending.insert(item.item, (vnum, Instant::now()));
    }

    pub fn take(&mut self, text: &str, player: u32) -> Vec<(u32, u32)> {
        let mut words = text.split_whitespace();
        if words.next() != Some("bf") || words.next() != Some("1") || words.next().and_then(|id| id.parse().ok()) != Some(player) {
            return Vec::new();
        }
        let changed = words.filter_map(|entry| {
            let mut fields = entry.split('.');
            let _: i32 = fields.next()?.parse().ok()?;
            let id: u32 = fields.next()?.parse().ok()?;
            let duration: u32 = fields.next()?.parse().ok()?;
            fields.next().is_none().then_some((id, duration))
        });
        let mut ended = HashSet::new();
        for (id, duration) in changed {
            if duration > 0 {
                self.active.insert(id);
                ended.remove(&id);
                for item in ITEMS.iter().filter(|item| item.buff == id) {
                    if let Some((vnum, at)) = self.pending.remove(&item.item)
                        && at.elapsed() <= Duration::from_secs(5)
                    {
                        self.armed.retain(|key, _| !item.shares_buff_with(*key));
                        if self.enabled.contains(&item.item) {
                            self.armed.insert(item.item, vnum);
                        }
                    }
                }
            } else if self.active.remove(&id) {
                ended.insert(id);
            }
        }
        ITEMS
            .iter()
            .filter_map(|item| {
                (item.buffs().any(|id| ended.contains(&id)) && !item.buffs().any(|id| self.active.contains(&id)))
                    .then(|| self.armed.remove(&item.item).map(|vnum| (item.item, vnum)))
                    .flatten()
            })
            .collect()
    }

    pub fn can_renew(&self, item: &Consumable) -> bool {
        self.enabled.contains(&item.item) && !item.buffs().any(|id| self.active.contains(&id))
    }
}
