mod fish;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fish::{
    BAIT_ITEM_VNUM, EXP_BUFF_CAST_ID, EXP_BUFF_VNUM, FISH_LINE_CAST_ID, FISH_LINE_VNUM, FishEvent, MAKE_BAIT_CAST_ID, MAKE_BAIT_VNUM,
    PRO_BAIT_CAST_ID, PRO_BAIT_VNUM, REEL_IN_CAST_ID, THROW_ROD_CAST_ID, parse_packet,
};
use nosvibebot_plugin_api::{
    Call, Character, Host, Plugin, Result, Stream, Value, async_trait, bail,
    game::{ClientStatus, EntityKey, EntityType, Skill, SkillTarget, packets::PacketDirection},
};
use serde::{Deserialize, Serialize};

const WATCHDOG_TIMEOUT: Duration = Duration::from_secs(35);

pub fn plugin() -> impl Plugin {
    FishingPlugin { states: Arc::new(Mutex::new(HashMap::new())) }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Config {
    #[serde(default)]
    added: bool,
    #[serde(default = "default_true")]
    use_fish_line: bool,
    #[serde(default = "default_true")]
    use_exp_buff: bool,
    #[serde(default = "default_true")]
    auto_craft_bait: bool,
    #[serde(default = "default_true")]
    proactive_bait: bool,
    #[serde(default = "default_true")]
    use_pro_bait: bool,
    #[serde(default = "default_true")]
    stop_on_move_or_tp: bool,
    #[serde(default = "default_reaction_delay")]
    reaction_delay_ms: u64,
    #[serde(default = "default_skill_delay")]
    skill_delay_ms: u64,
}

fn default_true() -> bool {
    true
}
fn default_reaction_delay() -> u64 {
    1000
}
fn default_skill_delay() -> u64 {
    2000
}

impl Default for Config {
    fn default() -> Self {
        Self {
            added: false,
            use_fish_line: true,
            use_exp_buff: true,
            auto_craft_bait: true,
            proactive_bait: true,
            use_pro_bait: true,
            stop_on_move_or_tp: true,
            reaction_delay_ms: default_reaction_delay(),
            skill_delay_ms: default_skill_delay(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct RowSnapshot {
    client_id: String,
    character_name: String,
    map_name: String,
    running: bool,
    sp_ready: bool,
    have_bait: bool,
    bait_count: u32,
    phase: String,
    casts: u32,
    normal_bites: u32,
    legendary_bites: u32,
    bait_crafted: u32,
    elapsed_ms: u64,
    last_error: Option<String>,
    config: Config,
}

#[derive(Default)]
struct ClientSlot {
    snapshot: RowSnapshot,
    started_at: Option<Instant>,
    accumulated: Duration,
    start_requested: bool,
    stop_requested: bool,
}

struct FishingPlugin {
    states: Arc<Mutex<HashMap<String, ClientSlot>>>,
}

#[derive(Clone, Copy)]
enum PendingAction {
    CastSequence,
    ReelIn,
}

fn resolve_character(call: &Call) -> Result<Character> {
    if let Some(character) = &call.character {
        return Ok(character.clone());
    }
    if let Some(client_id) = call.params.get("clientId").and_then(|v| v.as_str())
        && let Some(character) = call.host.character(client_id)
    {
        return Ok(character);
    }
    bail!("character is not in the game")
}

fn jitter_ms(max_ms: u64, salt: u64) -> Duration {
    if max_ms == 0 {
        return Duration::ZERO;
    }
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos() as u64).unwrap_or(0);
    let mixed = nanos.wrapping_mul(6364136223846793005).wrapping_add(salt);
    Duration::from_millis((mixed >> 32) % max_ms)
}

fn find_skill(skills: &[Skill], vnum: u32, cast_id: u16) -> Option<&Skill> {
    skills.iter().find(|s| s.vnum == vnum).or_else(|| skills.iter().find(|s| s.cast_id == cast_id))
}

async fn cast_self_skill(character: &Character, skill: &Skill) -> Result<()> {
    let target = match skill.target {
        Some(SkillTarget::Caster) | None => None,
        _ => Some(EntityKey { kind: EntityType::Player, id: character.id() }),
    };
    character.use_skill(skill.cast_id, target).await
}

async fn count_bait(character: &Character) -> u32 {
    let Ok(bags) = character.inventory().await else {
        return 0;
    };
    bags.iter().flat_map(|b| b.items.iter()).filter(|i| i.vnum == BAIT_ITEM_VNUM).map(|i| u32::from(i.quantity)).sum()
}

async fn check_sp_ready(character: &Character) -> bool {
    character.skills().await.map(|s| find_skill(&s, 0, THROW_ROD_CAST_ID).is_some_and(|sk| sk.castable)).unwrap_or(false)
}

impl FishingPlugin {
    fn build_overview(&self, host: &Host) -> Vec<RowSnapshot> {
        let map = self.states.lock().unwrap();
        let mut rows: Vec<RowSnapshot> = host
            .clients()
            .into_iter()
            .filter(|c| c.status == ClientStatus::Connected)
            .filter_map(|c| {
                let game = c.game?;
                let mut snap = if let Some(slot) = map.get(&c.id) {
                    let mut s = slot.snapshot.clone();
                    let extra = slot.started_at.map(|t| t.elapsed()).unwrap_or_default();
                    s.elapsed_ms = u64::try_from((slot.accumulated + extra).as_millis()).unwrap_or(u64::MAX);
                    s
                } else {
                    RowSnapshot { have_bait: true, phase: "Idle".into(), ..Default::default() }
                };
                snap.client_id = c.id;
                snap.character_name = game.player.name;
                snap.map_name = if game.map.name.is_empty() { format!("Map {}", game.map.id) } else { game.map.name };
                Some(snap)
            })
            .collect();
        rows.sort_by(|a, b| a.character_name.cmp(&b.character_name));
        rows
    }

    fn emit_overview(&self, host: &Host) {
        let rows = self.build_overview(host);
        let _ = host.emit(&rows);
    }

    fn update_slot(&self, character: &Character, f: impl FnOnce(&mut ClientSlot)) {
        let client_id = character.client_id().to_string();
        {
            let mut map = self.states.lock().unwrap();
            let slot = map.entry(client_id.clone()).or_default();
            slot.snapshot.client_id = client_id;
            slot.snapshot.character_name = character.name().to_string();
            f(slot);
        }
        self.emit_overview(character.host());
    }

    fn stop_slot(&self, character: &Character, phase: impl Into<String>, err: Option<String>) {
        let phase = phase.into();
        self.update_slot(character, |slot| {
            if let Some(started) = slot.started_at.take() {
                slot.accumulated += started.elapsed();
            }
            slot.snapshot.running = false;
            slot.snapshot.phase = phase;
            slot.snapshot.last_error = err;
            slot.start_requested = false;
            slot.stop_requested = false;
        });
    }

    async fn refresh_character_info(&self, character: &Character) {
        let sp_ready = check_sp_ready(character).await;
        let bait_count = count_bait(character).await;
        self.update_slot(character, |slot| {
            slot.snapshot.sp_ready = sp_ready;
            slot.snapshot.bait_count = bait_count;
        });
    }
}

#[async_trait]
impl Plugin for FishingPlugin {
    async fn attach(&self, character: Character) -> Result<()> {
        let client_id = character.client_id().to_string();
        let cfg: Config = character.settings().unwrap_or_default();
        let sp_ready = check_sp_ready(&character).await;
        let bait_count = count_bait(&character).await;

        self.update_slot(&character, |slot| {
            slot.snapshot.have_bait = true;
            slot.snapshot.sp_ready = sp_ready;
            slot.snapshot.bait_count = bait_count;
            slot.snapshot.phase = "Idle".into();
            slot.snapshot.config = cfg;
        });

        let mut packet_stream: Option<Stream<nosvibebot_plugin_api::PacketBatch>> = None;
        let mut pending: Option<(PendingAction, Instant)> = None;
        let mut waiting_for_bait_cd = false;
        let mut failed_bait_crafts: u8 = 0;
        let mut last_activity = Instant::now();
        let mut salt: u64 = u64::from(character.id());

        loop {
            let (start_req, stop_req, running, cfg) = {
                let mut map = self.states.lock().unwrap();
                let slot = map.entry(client_id.clone()).or_default();
                let s = slot.start_requested;
                let st = slot.stop_requested;
                slot.start_requested = false;
                slot.stop_requested = false;
                (s, st, slot.snapshot.running, slot.snapshot.config.clone())
            };

            if stop_req && running {
                packet_stream = None;
                pending = None;
                waiting_for_bait_cd = false;
                self.stop_slot(&character, "Stopped", None);
            }

            if start_req && !running {
                let skills = character.skills().await.unwrap_or_default();
                let has_rod = find_skill(&skills, 0, THROW_ROD_CAST_ID).is_some_and(|s| s.castable);
                let has_reel = find_skill(&skills, 0, REEL_IN_CAST_ID).is_some_and(|s| s.castable);
                if !skills.is_empty() && (!has_rod || !has_reel) {
                    self.stop_slot(
                        &character,
                        "Fishing SP not equipped",
                        Some("Equip the Fishing Specialist Card before starting.".into()),
                    );
                } else {
                    match character.packets() {
                        Ok(stream) => {
                            let bait_now = count_bait(&character).await;
                            packet_stream = Some(stream);
                            failed_bait_crafts = 0;
                            waiting_for_bait_cd = false;
                            last_activity = Instant::now();
                            pending = Some((PendingAction::CastSequence, Instant::now()));
                            self.update_slot(&character, |slot| {
                                slot.snapshot.running = true;
                                slot.snapshot.sp_ready = true;
                                slot.snapshot.have_bait = true;
                                slot.snapshot.bait_count = bait_now;
                                slot.snapshot.last_error = None;
                                slot.snapshot.phase = "Starting...".into();
                                if slot.started_at.is_none() {
                                    slot.started_at = Some(Instant::now());
                                }
                            });
                        }
                        Err(e) => {
                            self.stop_slot(&character, "Failed to open packet stream", Some(format!("{e:#}")));
                        }
                    }
                }
            }

            let currently_running = {
                let map = self.states.lock().unwrap();
                map.get(&client_id).is_some_and(|s| s.snapshot.running)
            };

            if !currently_running {
                packet_stream = None;
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }

            let wait_until = pending
                .map(|(_, at)| at.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|| Duration::from_millis(400))
                .min(Duration::from_millis(400));

            let timer = tokio::time::sleep(wait_until);
            tokio::pin!(timer);

            let mut stop_reason: Option<String> = None;

            if let Some(ref mut stream) = packet_stream {
                tokio::select! {
                    batch = stream.next() => {
                        let Some(batch) = batch else {
                            packet_stream = None;
                            pending = None;
                            self.stop_slot(&character, "Disconnected", None);
                            continue;
                        };
                        let self_id = character.id();
                        for pkt in batch.packets {
                            if pkt.injected || pkt.direction != PacketDirection::Received {
                                continue;
                            }
                            let Some(ev) = parse_packet(&pkt.text, self_id) else {
                                continue;
                            };
                            match ev {
                                FishEvent::Bite { legendary } => {
                                    last_activity = Instant::now();
                                    waiting_for_bait_cd = false;
                                    failed_bait_crafts = 0;
                                    salt = salt.wrapping_add(1);
                                    let delay = Duration::from_millis(cfg.reaction_delay_ms)
                                        + jitter_ms(250, salt);
                                    pending = Some((PendingAction::ReelIn, Instant::now() + delay));
                                    self.update_slot(&character, |slot| {
                                        if legendary {
                                            slot.snapshot.legendary_bites += 1;
                                            slot.snapshot.phase = "Legendary fish biting!".into();
                                        } else {
                                            slot.snapshot.normal_bites += 1;
                                            slot.snapshot.phase = "Fish biting!".into();
                                        }
                                    });
                                }
                                FishEvent::CycleEnded | FishEvent::FishData => {
                                    last_activity = Instant::now();
                                    failed_bait_crafts = 0;
                                    salt = salt.wrapping_add(1);
                                    let delay = Duration::from_millis(cfg.reaction_delay_ms)
                                        + jitter_ms(300, salt);
                                    pending = Some((PendingAction::CastSequence, Instant::now() + delay));
                                    let bait_now = count_bait(&character).await;
                                    self.update_slot(&character, |slot| {
                                        slot.snapshot.have_bait = true;
                                        slot.snapshot.bait_count = bait_now;
                                        slot.snapshot.phase = "Preparing next cast...".into();
                                    });
                                }
                                FishEvent::OutOfBait => {
                                    last_activity = Instant::now();
                                    let bait_now = count_bait(&character).await;
                                    self.update_slot(&character, |slot| {
                                        slot.snapshot.have_bait = false;
                                        slot.snapshot.bait_count = bait_now;
                                        slot.snapshot.phase = "Out of bait".into();
                                    });
                                    if cfg.auto_craft_bait {
                                        if failed_bait_crafts >= 2 {
                                            stop_reason = Some("Stopped: out of bait materials".into());
                                            break;
                                        }
                                        waiting_for_bait_cd = true;
                                        pending = Some((
                                            PendingAction::CastSequence,
                                            Instant::now() + Duration::from_millis(cfg.reaction_delay_ms),
                                        ));
                                    } else {
                                        stop_reason = Some("Stopped: out of bait".into());
                                        break;
                                    }
                                }
                                FishEvent::SkillReady(cast_id) => {
                                    if cast_id == MAKE_BAIT_CAST_ID && waiting_for_bait_cd {
                                        waiting_for_bait_cd = false;
                                        pending = Some((
                                            PendingAction::CastSequence,
                                            Instant::now() + Duration::from_millis(cfg.skill_delay_ms),
                                        ));
                                    }
                                }
                                FishEvent::CooldownsReset => {
                                    if waiting_for_bait_cd {
                                        waiting_for_bait_cd = false;
                                        pending = Some((PendingAction::CastSequence, Instant::now()));
                                    }
                                }
                                FishEvent::MapChanged if cfg.stop_on_move_or_tp => {
                                    stop_reason = Some("Stopped: map changed".into());
                                    break;
                                }
                                FishEvent::Teleported if cfg.stop_on_move_or_tp => {
                                    stop_reason = Some("Stopped: teleported".into());
                                    break;
                                }
                                _ => {}
                            }
                        }
                    }
                    () = &mut timer => {}
                }
            } else {
                timer.await;
            }

            if let Some(reason) = stop_reason {
                packet_stream = None;
                pending = None;
                waiting_for_bait_cd = false;
                self.stop_slot(&character, reason, None);
                continue;
            }

            if pending.is_none() && !waiting_for_bait_cd && last_activity.elapsed() >= WATCHDOG_TIMEOUT {
                last_activity = Instant::now();
                pending = Some((PendingAction::CastSequence, Instant::now()));
            }

            let Some((action, due_at)) = pending else {
                continue;
            };
            if Instant::now() < due_at {
                continue;
            }
            pending = None;

            let skills = character.skills().await.unwrap_or_default();
            match action {
                PendingAction::ReelIn => {
                    last_activity = Instant::now();
                    let reel_res = if skills.is_empty() {
                        character.use_skill(REEL_IN_CAST_ID, None).await
                    } else if let Some(reel) = find_skill(&skills, 0, REEL_IN_CAST_ID).filter(|s| s.castable) {
                        cast_self_skill(&character, reel).await
                    } else {
                        Ok(())
                    };
                    if let Err(e) = reel_res {
                        self.update_slot(&character, |slot| {
                            slot.snapshot.last_error = Some(format!("Reel failed: {e:#}"));
                        });
                    } else {
                        self.update_slot(&character, |slot| {
                            slot.snapshot.phase = "Reeling in...".into();
                        });
                    }
                }
                PendingAction::CastSequence => {
                    last_activity = Instant::now();
                    let have_bait = {
                        let map = self.states.lock().unwrap();
                        map.get(&client_id).is_none_or(|s| s.snapshot.have_bait)
                    };

                    if !have_bait {
                        let bait = find_skill(&skills, MAKE_BAIT_VNUM, MAKE_BAIT_CAST_ID).filter(|s| s.castable);
                        match bait {
                            Some(sk) if sk.cooldown.is_none() => {
                                if cast_self_skill(&character, sk).await.is_ok() {
                                    failed_bait_crafts = failed_bait_crafts.saturating_add(1);
                                    waiting_for_bait_cd = false;
                                    salt = salt.wrapping_add(1);
                                    pending = Some((
                                        PendingAction::CastSequence,
                                        Instant::now() + Duration::from_millis(cfg.skill_delay_ms) + jitter_ms(200, salt),
                                    ));
                                    let bait_now = count_bait(&character).await;
                                    self.update_slot(&character, |slot| {
                                        slot.snapshot.have_bait = true;
                                        slot.snapshot.bait_count = bait_now;
                                        slot.snapshot.bait_crafted += 1;
                                        slot.snapshot.phase = "Crafting bait...".into();
                                    });
                                }
                            }
                            Some(_) => {
                                waiting_for_bait_cd = true;
                                self.update_slot(&character, |slot| {
                                    slot.snapshot.phase = "Out of bait — waiting for cooldown".into();
                                });
                            }
                            None => {
                                packet_stream = None;
                                self.stop_slot(&character, "Stopped: out of bait (Make Bait not learned)", None);
                            }
                        }
                        continue;
                    }

                    let next_buff = [
                        (cfg.use_fish_line, FISH_LINE_VNUM, FISH_LINE_CAST_ID, "Casting Fishing Line..."),
                        (cfg.use_exp_buff, EXP_BUFF_VNUM, EXP_BUFF_CAST_ID, "Casting EXP buff..."),
                        (cfg.auto_craft_bait && cfg.proactive_bait, MAKE_BAIT_VNUM, MAKE_BAIT_CAST_ID, "Crafting bait..."),
                    ]
                    .into_iter()
                    .find_map(|(enabled, vnum, cast_id, label)| {
                        if !enabled {
                            return None;
                        }
                        find_skill(&skills, vnum, cast_id)
                            .filter(|s| s.castable && s.cooldown.is_none())
                            .map(|s| (s, label, cast_id == MAKE_BAIT_CAST_ID))
                    });

                    if let Some((buff_skill, label, is_bait)) = next_buff {
                        if let Err(e) = cast_self_skill(&character, buff_skill).await {
                            self.update_slot(&character, |slot| {
                                slot.snapshot.last_error = Some(format!("Buff failed: {e:#}"));
                            });
                        } else {
                            salt = salt.wrapping_add(1);
                            pending = Some((
                                PendingAction::CastSequence,
                                Instant::now() + Duration::from_millis(cfg.skill_delay_ms) + jitter_ms(200, salt),
                            ));
                            let bait_now = if is_bait { Some(count_bait(&character).await) } else { None };
                            self.update_slot(&character, |slot| {
                                if is_bait {
                                    slot.snapshot.bait_crafted += 1;
                                }
                                if let Some(b) = bait_now {
                                    slot.snapshot.bait_count = b;
                                }
                                slot.snapshot.phase = label.into();
                            });
                        }
                        continue;
                    }

                    let pro_bait = if cfg.use_pro_bait {
                        find_skill(&skills, PRO_BAIT_VNUM, PRO_BAIT_CAST_ID).filter(|s| s.castable && s.cooldown.is_none())
                    } else {
                        None
                    };
                    let cast_skill = pro_bait.or_else(|| find_skill(&skills, 0, THROW_ROD_CAST_ID).filter(|s| s.castable));

                    let (cast_res, used_pro) = if skills.is_empty() {
                        (character.use_skill(THROW_ROD_CAST_ID, None).await, false)
                    } else {
                        let Some(skill) = cast_skill else {
                            packet_stream = None;
                            self.stop_slot(
                                &character,
                                "Stopped: Fishing SP unequipped",
                                Some("Fishing cast skill is not available.".into()),
                            );
                            continue;
                        };
                        let used_pro = skill.vnum == PRO_BAIT_VNUM || skill.cast_id == PRO_BAIT_CAST_ID;
                        (cast_self_skill(&character, skill).await, used_pro)
                    };

                    if let Err(e) = cast_res {
                        self.update_slot(&character, |slot| {
                            slot.snapshot.last_error = Some(format!("Cast failed: {e:#}"));
                        });
                    } else {
                        let bait_now = count_bait(&character).await;
                        self.update_slot(&character, |slot| {
                            slot.snapshot.casts += 1;
                            slot.snapshot.bait_count = bait_now;
                            slot.snapshot.last_error = None;
                            slot.snapshot.phase =
                                if used_pro { "Fishing (Pro Bait)...".into() } else { "Fishing — waiting for bite...".into() };
                        });
                    }
                }
            }
        }
    }

    async fn call(&self, call: Call) -> Result<Value> {
        match call.method.as_str() {
            "overview" => {
                for c in call.host.clients() {
                    if c.status == ClientStatus::Connected
                        && let Some(character) = call.host.character(&c.id)
                    {
                        self.refresh_character_info(&character).await;
                    }
                }
                Ok(serde_json::to_value(self.build_overview(&call.host))?)
            }
            "add_character" => {
                let character = resolve_character(&call)?;
                let mut cfg: Config = character.settings().unwrap_or_default();
                cfg.added = true;
                character.save_settings(&cfg)?;
                let sp_ready = check_sp_ready(&character).await;
                let bait_count = count_bait(&character).await;
                self.update_slot(&character, |slot| {
                    slot.snapshot.config = cfg;
                    slot.snapshot.sp_ready = sp_ready;
                    slot.snapshot.bait_count = bait_count;
                    if slot.snapshot.phase.is_empty() {
                        slot.snapshot.have_bait = true;
                        slot.snapshot.phase = "Idle".into();
                    }
                });
                Ok(serde_json::to_value(self.build_overview(&call.host))?)
            }
            "remove_character" => {
                let character = resolve_character(&call)?;
                let mut cfg: Config = character.settings().unwrap_or_default();
                cfg.added = false;
                character.save_settings(&cfg)?;
                self.update_slot(&character, |slot| {
                    slot.snapshot.config = cfg;
                    slot.stop_requested = true;
                    slot.start_requested = false;
                });
                Ok(serde_json::to_value(self.build_overview(&call.host))?)
            }
            "set_config" => {
                let character = resolve_character(&call)?;
                let mut cfg: Config = serde_json::from_value(call.params.get("config").cloned().unwrap_or_else(|| call.params.clone()))?;
                cfg.added = true;
                character.save_settings(&cfg)?;
                self.update_slot(&character, |slot| {
                    slot.snapshot.config = cfg;
                });
                Ok(serde_json::to_value(self.build_overview(&call.host))?)
            }
            "start" => {
                let character = resolve_character(&call)?;
                self.update_slot(&character, |slot| {
                    slot.start_requested = true;
                    slot.stop_requested = false;
                });
                Ok(serde_json::to_value(self.build_overview(&call.host))?)
            }
            "stop" => {
                let character = resolve_character(&call)?;
                self.update_slot(&character, |slot| {
                    slot.stop_requested = true;
                    slot.start_requested = false;
                });
                Ok(serde_json::to_value(self.build_overview(&call.host))?)
            }
            "set_all_running" => {
                let running = call.params.get("running").and_then(|v| v.as_bool()).unwrap_or(false);
                for c in call.host.clients() {
                    if let Some(character) = call.host.character(&c.id) {
                        let cfg: Config = character.settings().unwrap_or_default();
                        if cfg.added {
                            self.update_slot(&character, |slot| {
                                slot.start_requested = running;
                                slot.stop_requested = !running;
                            });
                        }
                    }
                }
                Ok(serde_json::to_value(self.build_overview(&call.host))?)
            }
            "reset_stats" => {
                let character = resolve_character(&call)?;
                self.update_slot(&character, |slot| {
                    slot.snapshot.casts = 0;
                    slot.snapshot.normal_bites = 0;
                    slot.snapshot.legendary_bites = 0;
                    slot.snapshot.bait_crafted = 0;
                    slot.accumulated = Duration::ZERO;
                    slot.started_at = slot.snapshot.running.then(Instant::now);
                });
                Ok(serde_json::to_value(self.build_overview(&call.host))?)
            }
            other => bail!("fishing plugin has no method `{other}`"),
        }
    }
}

#[cfg(test)]
mod tests {
    use nosvibebot_plugin_api::{
        PacketBatch,
        game::packets::{Packet, PacketDirection},
        testkit::{FakeHost, client},
    };

    use super::*;

    #[tokio::test]
    async fn start_and_stop_control_packet_capture() {
        let fake = FakeHost::new();
        fake.add_client(client("c", 7, "Angler"));
        let host = fake.host();
        let plugin = Arc::new(FishingPlugin { states: Arc::new(Mutex::new(HashMap::new())) });

        let task = {
            let (plugin, ch) = (plugin.clone(), fake.character("c"));
            tokio::spawn(async move { plugin.attach(ch).await })
        };

        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(fake.capturing("c"), 0);

        let call = Call { host: host.clone(), character: host.character("c"), method: "start".into(), params: Value::Null };
        plugin.call(call).await.unwrap();

        tokio::time::timeout(Duration::from_secs(2), async {
            while fake.capturing("c") == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("capture started");

        fake.pass_packets(
            "c",
            PacketBatch {
                packets: vec![Packet {
                    seq: 1,
                    time: 0,
                    direction: PacketDirection::Received,
                    text: "tp 1 7 10 20 0".into(),
                    blocked: false,
                    injected: false,
                }],
                dropped: 0,
            },
        );

        tokio::time::timeout(Duration::from_secs(2), async {
            while fake.capturing("c") > 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("capture stopped on tp");

        task.abort();
    }
}
