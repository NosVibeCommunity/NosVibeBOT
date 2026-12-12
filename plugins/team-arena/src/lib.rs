mod arena;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use arena::{ARENA_LOBBY_MAP_ID, ARENA_MATCH_MAP_ID, ArenaEvent, TEI_KEN_VNUM, parse_packet};
use nosvibebot_plugin_api::{
    Call, Character, Host, Plugin, Result, Stream, Value, async_trait, bail,
    game::{ClientStatus, Entity, EntityKey, EntityType, Position, SkillTarget, packets::PacketDirection},
};
use serde::{Deserialize, Serialize};

pub fn plugin() -> impl Plugin {
    TeamArenaPlugin { states: Arc::new(Mutex::new(HashMap::new())) }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Config {
    #[serde(default)]
    added: bool,
    #[serde(default = "default_target_matches")]
    target_matches: u32,
    #[serde(default = "default_true")]
    auto_enter_lobby: bool,
    #[serde(default)]
    attack_when_called: bool,
    #[serde(default = "default_delay_ms")]
    action_delay_ms: u64,
}

fn default_target_matches() -> u32 {
    5
}
fn default_true() -> bool {
    true
}
fn default_delay_ms() -> u64 {
    900
}

impl Default for Config {
    fn default() -> Self {
        Self {
            added: false,
            target_matches: default_target_matches(),
            auto_enter_lobby: true,
            attack_when_called: false,
            action_delay_ms: default_delay_ms(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct RowSnapshot {
    client_id: String,
    character_name: String,
    map_id: u32,
    running: bool,
    queued: bool,
    in_match: bool,
    matches_completed: u32,
    remaining_today: Option<u32>,
    phase: String,
    last_error: Option<String>,
    config: Config,
}

#[derive(Default)]
struct ClientSlot {
    snapshot: RowSnapshot,
    start_requested: bool,
    stop_requested: bool,
}

struct TeamArenaPlugin {
    states: Arc<Mutex<HashMap<String, ClientSlot>>>,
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

fn dist_sq(a: Position, b: Position) -> u32 {
    let dx = a.x.abs_diff(b.x) as u32;
    let dy = a.y.abs_diff(b.y) as u32;
    dx * dx + dy * dy
}

impl TeamArenaPlugin {
    fn build_overview(&self, host: &Host) -> Vec<RowSnapshot> {
        let map = self.states.lock().unwrap();
        let mut rows: Vec<RowSnapshot> = host
            .clients()
            .into_iter()
            .filter(|c| c.status == ClientStatus::Connected)
            .filter_map(|c| {
                let game = c.game?;
                let mut snap = if let Some(slot) = map.get(&c.id) {
                    slot.snapshot.clone()
                } else {
                    RowSnapshot { phase: "Idle".into(), ..Default::default() }
                };
                snap.client_id = c.id;
                snap.character_name = game.player.name;
                snap.map_id = game.map.id;
                snap.in_match = game.map.id == ARENA_MATCH_MAP_ID;
                Some(snap)
            })
            .collect();
        rows.sort_by(|a, b| a.character_name.cmp(&b.character_name));
        rows
    }

    fn emit_overview(&self, host: &Host) {
        let _ = host.emit(&self.build_overview(host));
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
            slot.snapshot.running = false;
            slot.snapshot.queued = false;
            slot.snapshot.phase = phase;
            slot.snapshot.last_error = err;
            slot.start_requested = false;
            slot.stop_requested = false;
        });
    }
}

#[async_trait]
impl Plugin for TeamArenaPlugin {
    async fn attach(&self, character: Character) -> Result<()> {
        let client_id = character.client_id().to_string();
        let cfg: Config = character.settings().unwrap_or_default();
        self.update_slot(&character, |slot| {
            slot.snapshot.config = cfg;
            slot.snapshot.phase = "Idle".into();
        });

        let mut packet_stream: Option<Stream<nosvibebot_plugin_api::PacketBatch>> = None;
        let mut was_in_match = false;
        let mut called_to_ring = false;
        let mut pending_confirm: Option<(String, Instant)> = None;
        let mut pending_register_npc: Option<(u32, Instant)> = None;
        let mut enter_requested_at: Option<Instant> = None;
        let mut npc_req_sent_at: Option<Instant> = None;
        let mut walk_sent_at = Instant::now() - Duration::from_secs(10);
        let mut register_cooldown_until = Instant::now();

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
                pending_confirm = None;
                pending_register_npc = None;
                enter_requested_at = None;
                npc_req_sent_at = None;
                was_in_match = false;
                called_to_ring = false;
                self.stop_slot(&character, "Stopped", None);
            }

            if start_req && !running {
                match character.packets() {
                    Ok(stream) => {
                        packet_stream = Some(stream);
                        pending_confirm = None;
                        pending_register_npc = None;
                        enter_requested_at = None;
                        npc_req_sent_at = None;
                        was_in_match = character.game().is_some_and(|g| g.map.id == ARENA_MATCH_MAP_ID);
                        called_to_ring = false;
                        register_cooldown_until = Instant::now();
                        self.update_slot(&character, |slot| {
                            slot.snapshot.running = true;
                            slot.snapshot.queued = false;
                            slot.snapshot.last_error = None;
                            slot.snapshot.phase = "Starting...".into();
                        });
                    }
                    Err(e) => {
                        self.stop_slot(&character, "Failed to open packet stream", Some(format!("{e:#}")));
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

            let tick = tokio::time::sleep(Duration::from_millis(450));
            tokio::pin!(tick);
            let mut stop_reason: Option<String> = None;

            if let Some(ref mut stream) = packet_stream {
                tokio::select! {
                    batch = stream.next() => {
                        let Some(batch) = batch else {
                            packet_stream = None;
                            self.stop_slot(&character, "Disconnected", None);
                            continue;
                        };
                        let self_id = character.id();
                        let now = Instant::now();
                        for pkt in batch.packets {
                            if pkt.injected || pkt.direction != PacketDirection::Received {
                                continue;
                            }
                            let Some(ev) = parse_packet(&pkt.text, self_id) else {
                                continue;
                            };
                            match ev {
                                ArenaEvent::EnterArenaConfirm(cmd) => {
                                    if enter_requested_at.is_some() {
                                        pending_confirm = Some((
                                            cmd,
                                            now + Duration::from_millis(cfg.action_delay_ms),
                                        ));
                                    }
                                }
                                ArenaEvent::TeiKenDialog(npc_id) => {
                                    if npc_req_sent_at.is_some() {
                                        npc_req_sent_at = None;
                                        pending_register_npc = Some((
                                            npc_id,
                                            now + Duration::from_millis(cfg.action_delay_ms),
                                        ));
                                    }
                                }
                                ArenaEvent::Registered => {
                                    pending_register_npc = None;
                                    self.update_slot(&character, |slot| {
                                        slot.snapshot.queued = true;
                                        slot.snapshot.phase = "Queued for Arena of Talents...".into();
                                    });
                                }
                                ArenaEvent::RemainingEntries(left) => {
                                    self.update_slot(&character, |slot| {
                                        slot.snapshot.remaining_today = Some(left);
                                    });
                                }
                                ArenaEvent::CalledToRing => {
                                    called_to_ring = true;
                                }
                                ArenaEvent::MatchFinished => {
                                    called_to_ring = false;
                                }
                            }
                        }
                    }
                    () = &mut tick => {}
                }
            } else {
                tick.await;
            }

            if let Some(reason) = stop_reason.take() {
                packet_stream = None;
                self.stop_slot(&character, reason, None);
                continue;
            }

            let now = Instant::now();
            if let Some((cmd, due)) = pending_confirm.as_ref()
                && now >= *due
            {
                let cmd = cmd.clone();
                pending_confirm = None;
                enter_requested_at = None;
                let _ = character.send_packet(PacketDirection::Sent, cmd).await;
                self.update_slot(&character, |slot| {
                    slot.snapshot.phase = "Entering Individual Arena (2006)...".into();
                });
                continue;
            }

            if let Some((npc_id, due)) = pending_register_npc
                && now >= due
            {
                pending_register_npc = None;
                let _ = character.send_packet(PacketDirection::Sent, format!("n_run 135 0 2 {npc_id}")).await;
                register_cooldown_until = now + Duration::from_secs(4);
                continue;
            }

            let Some(game) = character.game() else {
                continue;
            };
            let map_id = game.map.id;

            // Match transition tracking (2015 -> 2006).
            if map_id == ARENA_MATCH_MAP_ID {
                if !was_in_match {
                    was_in_match = true;
                    called_to_ring = false;
                    self.update_slot(&character, |slot| {
                        slot.snapshot.queued = false;
                        slot.snapshot.in_match = true;
                        slot.snapshot.phase = "In Arena match (2015)...".into();
                    });
                }

                if called_to_ring && cfg.attack_when_called {
                    let self_id = character.id();
                    if let Ok(entities) = character.entities().await {
                        let enemy = entities
                            .iter()
                            .filter_map(|e| match e {
                                Entity::Player(p) if p.id != self_id && p.hp.percent > 0 => Some(p),
                                _ => None,
                            })
                            .min_by_key(|p| dist_sq(game.player.position, p.position));
                        if let Some(target) = enemy {
                            let target_key = EntityKey { kind: EntityType::Player, id: target.id };
                            if let Ok(skills) = character.skills().await
                                && let Some(sk) = skills.iter().find(|s| {
                                    s.castable
                                        && s.cooldown.is_none()
                                        && matches!(s.target, Some(SkillTarget::Entity | SkillTarget::SelfOrEntity))
                                })
                            {
                                let _ = character.use_skill(sk.cast_id, Some(target_key)).await;
                            }
                        }
                    }
                }
                continue;
            }

            if was_in_match {
                was_in_match = false;
                called_to_ring = false;
                register_cooldown_until = now + Duration::from_secs(3);

                let (completed, remaining) = {
                    let mut map = self.states.lock().unwrap();
                    let slot = map.entry(client_id.clone()).or_default();
                    slot.snapshot.matches_completed += 1;
                    slot.snapshot.in_match = false;
                    slot.snapshot.queued = false;
                    (slot.snapshot.matches_completed, slot.snapshot.remaining_today)
                };
                self.emit_overview(character.host());

                let target_done = cfg.target_matches > 0 && completed >= cfg.target_matches;
                let daily_done = remaining == Some(0);
                if target_done || daily_done {
                    packet_stream = None;
                    self.stop_slot(&character, format!("Completed ({completed}/{} matches)", cfg.target_matches), None);
                    continue;
                }
            }

            // Not in lobby (2006) yet -> enter via Time Circle (`n_run 18` -> `n_run 17 0 1 <selfId>`).
            if map_id != ARENA_LOBBY_MAP_ID {
                if !cfg.auto_enter_lobby {
                    self.update_slot(&character, |slot| slot.snapshot.phase = format!("Waiting on map {map_id} (go to 2006)"));
                    continue;
                }
                let need_request = enter_requested_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(5));
                if need_request && pending_confirm.is_none() {
                    enter_requested_at = Some(now);
                    let _ = character.send_packet(PacketDirection::Sent, "n_run 18").await;
                    tokio::time::sleep(Duration::from_millis(350)).await;
                    let _ = character.send_packet(PacketDirection::Sent, format!("n_run 17 0 1 {}", character.id())).await;
                    self.update_slot(&character, |slot| {
                        slot.snapshot.phase = "Opening Time Circle...".into();
                    });
                }
                continue;
            }

            // On lobby map 2006: check if already queued.
            let (queued, completed) = {
                let map = self.states.lock().unwrap();
                let snap = map.get(&client_id).map(|s| &s.snapshot);
                (snap.is_some_and(|s| s.queued), snap.map_or(0, |s| s.matches_completed))
            };
            if queued || now < register_cooldown_until || pending_register_npc.is_some() {
                continue;
            }

            // Find Tei Ken (vnum 2108), walk close, and register.
            let entities = character.entities().await.unwrap_or_default();
            let tei_ken = entities.iter().find_map(|e| match e {
                Entity::Npc(n) if n.vnum == TEI_KEN_VNUM => Some(n),
                _ => None,
            });
            let Some(npc) = tei_ken else {
                self.update_slot(&character, |slot| {
                    slot.snapshot.phase = "Looking for Tei Ken (2108)...".into();
                });
                continue;
            };

            if dist_sq(game.player.position, npc.position) > 16 {
                if walk_sent_at.elapsed() >= Duration::from_secs(1) && game.player.destination.is_none() {
                    let _ = character.walk(npc.position.x, npc.position.y).await;
                    walk_sent_at = now;
                }
                self.update_slot(&character, |slot| {
                    slot.snapshot.phase = format!("Walking to Tei Ken ({}/{})...", completed, cfg.target_matches);
                });
                continue;
            }

            npc_req_sent_at = Some(now);
            register_cooldown_until = now + Duration::from_secs(3);
            let _ = character.send_packet(PacketDirection::Sent, format!("npc_req 2 {}", npc.id)).await;
            self.update_slot(&character, |slot| {
                slot.snapshot.phase = "Registering at Tei Ken...".into();
            });
        }
    }

    async fn call(&self, call: Call) -> Result<Value> {
        match call.method.as_str() {
            "overview" => Ok(serde_json::to_value(self.build_overview(&call.host))?),
            "add_character" => {
                let character = resolve_character(&call)?;
                let mut cfg: Config = character.settings().unwrap_or_default();
                cfg.added = true;
                character.save_settings(&cfg)?;
                self.update_slot(&character, |slot| {
                    slot.snapshot.config = cfg;
                    if slot.snapshot.phase.is_empty() {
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
                self.update_slot(&character, |slot| slot.snapshot.config = cfg);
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
                    slot.snapshot.matches_completed = 0;
                    slot.snapshot.remaining_today = None;
                });
                Ok(serde_json::to_value(self.build_overview(&call.host))?)
            }
            other => bail!("team-arena has no method `{other}`"),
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
        fake.add_client(client("c", 7, "Gladiator"));
        let host = fake.host();
        let plugin = Arc::new(TeamArenaPlugin { states: Arc::new(Mutex::new(HashMap::new())) });

        let task = {
            let (plugin, ch) = (plugin.clone(), fake.character("c"));
            tokio::spawn(async move { plugin.attach(ch).await })
        };

        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(fake.capturing("c"), 0);

        plugin
            .call(Call { host: host.clone(), character: host.character("c"), method: "start".into(), params: Value::Null })
            .await
            .unwrap();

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
                    text: "sayi 1 -1 10 2071 0 0 0 0 0".into(),
                    blocked: false,
                    injected: false,
                }],
                dropped: 0,
            },
        );

        tokio::time::timeout(Duration::from_secs(2), async {
            let state =
                plugin.call(Call { host: host.clone(), character: None, method: "overview".into(), params: Value::Null }).await.unwrap();
            if !state[0]["queued"].as_bool().unwrap_or(false) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .ok();

        plugin.call(Call { host: host.clone(), character: host.character("c"), method: "stop".into(), params: Value::Null }).await.unwrap();

        tokio::time::timeout(Duration::from_secs(2), async {
            while fake.capturing("c") > 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("capture stopped");

        task.abort();
    }
}
