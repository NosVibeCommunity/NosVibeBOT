use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use nosvibebot_plugin_api::{
    PacketBatch,
    game::{
        Bag, Entity, GameState,
        packets::{
            PacketDirection,
            combat::{Event, Landed, MONSTER, NPC, PLAYER, read},
        },
    },
    tokio::time::Instant,
};
use serde::{Deserialize, Serialize};

use crate::{
    consumables::Renewal,
    stats::{Stats, View},
};

const DEFEATED_FOR: Duration = Duration::from_secs(15);

#[derive(Default)]
pub struct Session {
    since: Option<Instant>,
    elapsed: Duration,
    started: bool,
    kills: HashMap<(Option<u16>, u32), KillCount>,
    party: HashSet<u32>,
    party_known: bool,
    dropped: u32,
    error: Option<String>,
    map_id: Option<u32>,
    names: HashMap<u32, String>,
    owners: HashMap<u32, u32>,
    fights: HashMap<u32, Fight>,
    contribution_clears: u64,
    stats: Stats,
    pub renewal: Renewal,
}

#[derive(Clone, Default, Serialize)]
struct KillCount {
    id: u32,
    vnum: Option<u16>,
    name: Option<String>,
    icon: Option<u16>,
    own: u32,
    total: u32,
}

#[derive(Default)]
struct Fight {
    vnum: Option<u16>,
    name: Option<String>,
    icon: Option<u16>,
    max_hp: Option<u32>,
    damage: HashMap<u32, u64>,
    defeated_at: Option<Instant>,
    lethal_hit: bool,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SnapshotView {
    #[default]
    All,
    Stats,
    Contribution,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub revision: u64,
    running: bool,
    elapsed_ms: u64,
    started: bool,
    kills: u32,
    group_kills: u32,
    killed_monsters: Vec<KillCount>,
    party_known: bool,
    dropped: u32,
    error: Option<String>,
    map_id: Option<u32>,
    monsters: Vec<MonsterView>,
    stats: View,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MonsterView {
    id: u32,
    vnum: Option<u16>,
    name: Option<String>,
    icon: Option<u16>,
    max_hp: Option<u32>,
    defeated: bool,
    rows: Vec<Contribution>,
}

#[derive(Serialize)]
struct Contribution {
    id: u32,
    name: String,
    damage: u64,
}

impl Session {
    pub fn running(&self) -> bool {
        self.since.is_some()
    }

    pub fn start(&mut self, game: &GameState) {
        if !self.running() {
            self.error = None;
            self.since = Some(Instant::now());
            self.started = true;
            self.stats.start();
            self.observe(game);
        }
    }

    pub fn pause(&mut self) {
        if let Some(since) = self.since.take() {
            self.elapsed += since.elapsed();
            self.stats.pause();
        }
    }

    pub fn interrupted(&mut self, error: String) {
        self.pause();
        self.error = Some(error);
    }

    pub fn reset(&mut self, game: &GameState) {
        let running = self.running();
        self.since = None;
        self.elapsed = Duration::ZERO;
        self.kills.clear();
        self.dropped = 0;
        self.error = None;
        self.started = false;
        self.stats.reset();
        if running {
            self.start(game);
        }
    }

    pub fn clear_contribution(&mut self) {
        self.contribution_clears += 1;
        for fight in self.fights.values_mut() {
            fight.damage.clear();
        }
    }

    pub fn observe(&mut self, game: &GameState) {
        if self.map_id != Some(game.map.id) {
            self.map_id = Some(game.map.id);
            self.names.clear();
            self.owners.clear();
            self.fights.clear();
            self.stats.new_map();
        }
        self.names.insert(game.player.id, game.player.name.clone());
        self.fights.retain(|_, fight| !expired(fight));
    }

    pub fn seed_bags(&mut self, bags: Vec<Bag>) {
        self.stats.seed_bags(bags);
    }

    pub fn learn(&mut self, entities: Vec<Entity>) {
        for entity in entities {
            match entity {
                Entity::Player(player) => {
                    self.names.insert(player.id, player.name);
                }
                Entity::Monster(monster) if monster.hp.percent > 0 || self.fights.contains_key(&monster.id) => {
                    let fight = self.fights.entry(monster.id).or_default();
                    fight.vnum = Some(monster.vnum);
                    if !monster.name.is_empty() {
                        fight.name = Some(monster.name);
                    }
                    fight.icon = (monster.icon != 0).then_some(monster.icon);
                    fight.max_hp = monster.hp.max.filter(|&hp| hp > 0).or(fight.max_hp);
                }
                Entity::Npc(npc) if npc.is_pet || npc.is_partner => {
                    if let Some(owner) = npc.owner_id {
                        self.owners.insert(npc.id, owner);
                    }
                }
                Entity::Item(item) => self.stats.learn_drop(item),
                _ => {}
            }
        }
    }

    pub fn take(&mut self, character: u32, batch: PacketBatch) -> Vec<(u32, u32)> {
        self.dropped = self.dropped.saturating_add(batch.dropped);
        if batch.dropped > 0 {
            self.renewal.disarm();
            self.party.clear();
            self.party_known = false;
        }
        let recording = self.running();
        let mut renew = Vec::new();
        for packet in batch.packets.iter().filter(|packet| !packet.injected) {
            if let Some(item) = self.stats.take(packet, character, &self.owners, recording) {
                self.renewal.used(item);
            }
            if packet.direction != PacketDirection::Received {
                continue;
            }
            if packet.text.starts_with("bf ") && !self.renewal.enabled.is_empty() {
                renew.extend(self.renewal.take(&packet.text, character));
            }
            self.observe_party(&packet.text, character);
            if let Some(id) =
                packet.text.strip_prefix("out 3 ").and_then(|tail| tail.split_whitespace().next()).and_then(|id| id.parse().ok())
                && self.fights.get(&id).is_some_and(|fight| fight.defeated_at.is_none())
            {
                self.fights.remove(&id);
            }
            match read(&packet.text) {
                Some(Event::Player { id, name }) => {
                    self.names.insert(id, name);
                }
                Some(Event::Npc { id, owner }) => {
                    self.owners.remove(&id);
                    if let Some(owner) = owner {
                        self.owners.insert(id, owner);
                    }
                }
                Some(Event::Monster { id, vnum }) => {
                    let fight = self.fights.entry(id).or_default();
                    if fight.defeated_at.is_some() {
                        *fight = Fight::default();
                    }
                    fight.vnum = vnum.or(fight.vnum);
                }
                Some(Event::Died((MONSTER, id))) => {
                    if let Some(fight) = self.fights.get_mut(&id) {
                        fight.defeated_at.get_or_insert_with(Instant::now);
                    }
                }
                Some(Event::Hit { caster, target: (MONSTER, id), alive, damage, landed, max_hp }) => {
                    let fight = self.fights.entry(id).or_default();
                    fight.max_hp = max_hp.or(fight.max_hp);
                    if !matches!(landed, Landed::Hit | Landed::Critical) || damage == 0 {
                        continue;
                    }
                    if fight.defeated_at.is_some() && alive {
                        // The spawn can be missed while the session is paused.
                        fight.defeated_at = None;
                        fight.lethal_hit = false;
                        fight.damage.clear();
                    } else if fight.lethal_hit {
                        continue;
                    }
                    let player = match caster {
                        (PLAYER, id) => Some(id),
                        (NPC, id) => self.owners.get(&id).copied(),
                        _ => None,
                    };
                    if !alive {
                        fight.defeated_at.get_or_insert_with(Instant::now);
                        fight.lethal_hit = true;
                        if let Some(player) = player
                            && recording
                            && (player == character || self.party.contains(&player))
                        {
                            let key = (fight.vnum, fight.vnum.map_or(id, u32::from));
                            let counted = self.kills.entry(key).or_insert_with(|| KillCount {
                                id: key.1,
                                vnum: fight.vnum,
                                name: fight.name.clone(),
                                icon: fight.icon,
                                ..KillCount::default()
                            });
                            counted.total += 1;
                            counted.own += u32::from(player == character);
                        }
                    }
                    if let Some(player) = player {
                        let total = fight.damage.entry(player).or_default();
                        *total = total.saturating_add(u64::from(damage));
                    }
                }
                _ => {}
            }
        }
        renew
    }

    fn observe_party(&mut self, text: &str, character: u32) {
        let mut words = text.split_whitespace();
        match words.next() {
            Some("pinit") if words.next().and_then(|count| count.parse::<u32>().ok()).is_some() => {
                let party: HashSet<u32> = words
                    .filter_map(|entry| {
                        let mut fields = entry.split('|');
                        if fields.next()? != "1" {
                            return None;
                        }
                        fields.next()?.parse().ok()
                    })
                    .collect();
                if party.is_empty() || party.contains(&character) {
                    self.party = party;
                    self.party_known = true;
                }
            }
            Some("pidx") => {
                let Some(group) = words.next().and_then(|id| id.parse::<i64>().ok()) else { return };
                let party: HashSet<u32> = words
                    .filter_map(|entry| {
                        let (kind, id) = entry.split_once('.')?;
                        if kind != "1" {
                            return None;
                        }
                        id.parse().ok()
                    })
                    .collect();
                if party.contains(&character) && (group == -1 || party.len() > 1) {
                    self.party = party;
                    self.party_known = true;
                }
            }
            _ => {}
        }
    }

    pub fn snapshot(&self, revision: u64) -> Snapshot {
        self.snapshot_view(revision, SnapshotView::All)
    }

    pub fn snapshot_view(&self, revision: u64, view: SnapshotView) -> Snapshot {
        let elapsed = self.elapsed + self.since.map_or(Duration::ZERO, |since| since.elapsed());
        let show_contribution = !matches!(view, SnapshotView::Stats);
        let show_stats = !matches!(view, SnapshotView::Contribution);
        let mut monsters: Vec<_> = self
            .fights
            .iter()
            .filter(|(_, fight)| show_contribution && !fight.damage.is_empty() && !expired(fight))
            .map(|(&id, fight)| {
                let mut rows: Vec<_> = fight
                    .damage
                    .iter()
                    .map(|(&id, &damage)| Contribution {
                        id,
                        name: self.names.get(&id).cloned().unwrap_or_else(|| format!("Character #{id}")),
                        damage,
                    })
                    .collect();
                rows.sort_unstable_by(|a, b| b.damage.cmp(&a.damage).then_with(|| a.id.cmp(&b.id)));
                MonsterView {
                    id,
                    vnum: fight.vnum,
                    name: fight.name.clone(),
                    icon: fight.icon,
                    max_hp: fight.max_hp,
                    defeated: fight.defeated_at.is_some(),
                    rows,
                }
            })
            .collect();
        monsters.sort_unstable_by_key(|mob| (mob.defeated, mob.vnum, mob.id));
        let mut killed_monsters: Vec<_> = self.kills.values().filter(|_| show_stats).cloned().collect();
        killed_monsters.sort_unstable_by_key(|mob| (mob.vnum, mob.id));
        Snapshot {
            revision: revision + self.contribution_clears,
            running: self.running(),
            elapsed_ms: elapsed.as_millis() as u64,
            started: self.started,
            kills: killed_monsters.iter().map(|mob| mob.own).sum(),
            group_kills: killed_monsters.iter().map(|mob| mob.total).sum(),
            killed_monsters,
            party_known: self.party_known,
            dropped: self.dropped,
            error: self.error.clone(),
            map_id: self.map_id,
            monsters,
            stats: if show_stats { self.stats.snapshot() } else { View::default() },
        }
    }
}

fn expired(fight: &Fight) -> bool {
    fight.defeated_at.is_some_and(|at| at.elapsed() >= DEFEATED_FOR)
}
