use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nosvibebot_plugin_api::{
    Call, Character, Host, Plugin, Result, Stream, Value, async_trait, bail,
    game::{ClientStatus, Entity, packets::PacketDirection},
};
use serde::Serialize;

pub fn plugin() -> impl Plugin {
    TeamArenaPlugin {
        states: Arc::new(Mutex::new(HashMap::new())),
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct RowSnapshot {
    client_id: String,
    character_name: String,
    map_id: u32,
    player_x: u16,
    player_y: u16,
    recording: bool,
    logged_packets: u64,
    phase: String,
    last_error: Option<String>,
}

struct TeamArenaPlugin {
    states: Arc<Mutex<HashMap<String, RowSnapshot>>>,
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

fn should_log_packet(direction: PacketDirection, text: &str) -> bool {
    match direction {
        PacketDirection::Sent => {
            !text.starts_with("walk ")
                && !text.starts_with("pulse ")
                && !text.starts_with("ptctl ")
        }
        PacketDirection::Received => {
            if text.starts_with("qnamli2 ") && text.contains("#rl") {
                return false;
            }
            const NOISE: &[&str] = &[
                "mv ",
                "stat ",
                "st ",
                "su ",
                "eff ",
                "eff_t ",
                "cond ",
                "sayt ",
                "sayitemt ",
                "msgi2 ",
                "gidx ",
                "out ",
                "drop ",
                "get ",
                "in 1 ",
                "c_info ",
                "pinit ",
                "pidx ",
                "pst ",
                "pairy ",
                "eq ",
                "inv ",
                "ivn ",
                "lev ",
                "sc_p ",
                "sc_n ",
                "guri 3 ",
                "guri 4 ",
            ];
            !NOISE.iter().any(|p| text.starts_with(p))
        }
    }
}

fn log_arena(character: &Character, msg: impl AsRef<str>) {
    let text = format!("[{}] {}", character.name(), msg.as_ref());
    character.host().info(&text);
    let time = character
        .host()
        .log_lines(1)
        .ok()
        .and_then(|mut v| v.pop())
        .map(|l| l.time)
        .unwrap_or_else(|| "??:??:??".into());

    if let Ok(dir) = character.host().data_folder() {
        let path = dir.join("team-arena.log");
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            use std::io::Write;
            let _ = writeln!(file, "[{time}] {text}");
        }
    }
}

fn read_recent_log(host: &Host, max_lines: usize) -> Vec<String> {
    let Ok(dir) = host.data_folder() else {
        return Vec::new();
    };
    let Ok(content) = std::fs::read_to_string(dir.join("team-arena.log")) else {
        return Vec::new();
    };
    let lines: Vec<String> = content.lines().map(String::from).collect();
    if lines.len() <= max_lines {
        lines
    } else {
        lines[lines.len() - max_lines..].to_vec()
    }
}

async fn dump_snapshot(character: &Character, reason: &str) {
    if let Some(game) = character.game() {
        log_arena(
            character,
            format!(
                "=== DUMP ({reason}) map={} ({}x{}) self_id={} pos=({}, {}) ===",
                game.map.id,
                game.map.width,
                game.map.height,
                game.player.id,
                game.player.position.x,
                game.player.position.y
            ),
        );
    }

    if let Ok(skills) = character.skills().await {
        let list: Vec<String> = skills
            .into_iter()
            .filter(|s| s.castable)
            .map(|s| format!("cast={} vnum={} range={} name={}", s.cast_id, s.vnum, s.range, s.name))
            .collect();
        log_arena(character, format!("SKILLS ({}): {}", list.len(), list.join(" | ")));
    }

    if let Ok(entities) = character.entities().await {
        for e in entities {
            match e {
                Entity::Player(p) => log_arena(
                    character,
                    format!(
                        "PLAYER: id={} name={} hp={}% pos=({},{})",
                        p.id, p.name, p.hp.percent, p.position.x, p.position.y
                    ),
                ),
                Entity::Monster(m) => log_arena(
                    character,
                    format!(
                        "MONSTER: id={} vnum={} hp={}% pos=({},{}) name={}",
                        m.id, m.vnum, m.hp.percent, m.position.x, m.position.y, m.name
                    ),
                ),
                Entity::Npc(n) if !n.is_pet && !n.is_partner => log_arena(
                    character,
                    format!(
                        "NPC: id={} vnum={} pos=({},{}) name={}",
                        n.id, n.vnum, n.position.x, n.position.y, n.name
                    ),
                ),
                _ => {}
            }
        }
    }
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
                let mut snap = map.get(&c.id).cloned().unwrap_or_else(|| RowSnapshot {
                    phase: "Idle".into(),
                    ..Default::default()
                });
                snap.client_id = c.id;
                snap.character_name = game.player.name;
                snap.map_id = game.map.id;
                snap.player_x = game.player.position.x;
                snap.player_y = game.player.position.y;
                Some(snap)
            })
            .collect();
        rows.sort_by(|a, b| a.character_name.cmp(&b.character_name));
        rows
    }

    fn emit_overview(&self, host: &Host) {
        let _ = host.emit(&self.build_overview(host));
    }

    fn update_row(&self, character: &Character, f: impl FnOnce(&mut RowSnapshot)) {
        let client_id = character.client_id().to_string();
        {
            let mut map = self.states.lock().unwrap();
            let entry = map.entry(client_id.clone()).or_default();
            entry.client_id = client_id;
            entry.character_name = character.name().to_string();
            f(entry);
        }
        self.emit_overview(character.host());
    }
}

#[async_trait]
impl Plugin for TeamArenaPlugin {
    async fn attach(&self, character: Character) -> Result<()> {
        let client_id = character.client_id().to_string();
        let mut packet_stream: Option<Stream<nosvibebot_plugin_api::PacketBatch>> = None;
        let mut last_map_id = character.game().map(|g| g.map.id).unwrap_or(0);

        self.update_row(&character, |r| {
            r.phase = "Idle".into();
        });

        loop {
            let recording = {
                let map = self.states.lock().unwrap();
                map.get(&client_id).is_some_and(|r| r.recording)
            };

            if recording && packet_stream.is_none() {
                match character.packets() {
                    Ok(stream) => {
                        packet_stream = Some(stream);
                        last_map_id = character.game().map(|g| g.map.id).unwrap_or(0);
                        log_arena(&character, format!("recording started on map {last_map_id}"));
                        self.update_row(&character, |r| {
                            r.phase = "Recording Team Arena packets...".into();
                            r.last_error = None;
                        });
                    }
                    Err(e) => {
                        self.update_row(&character, |r| {
                            r.recording = false;
                            r.phase = "Error".into();
                            r.last_error = Some(format!("{e:#}"));
                        });
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        continue;
                    }
                }
            } else if !recording && packet_stream.is_some() {
                packet_stream = None;
                log_arena(&character, "recording stopped");
                self.update_row(&character, |r| r.phase = "Idle".into());
            }

            if !recording {
                tokio::time::sleep(Duration::from_millis(250)).await;
                continue;
            }

            let tick = tokio::time::sleep(Duration::from_millis(500));
            tokio::pin!(tick);

            if let Some(ref mut stream) = packet_stream {
                tokio::select! {
                    batch = stream.next() => {
                        let Some(batch) = batch else {
                            packet_stream = None;
                            self.update_row(&character, |r| {
                                r.recording = false;
                                r.phase = "Disconnected".into();
                            });
                            continue;
                        };
                        let mut logged_now = 0u64;
                        for pkt in batch.packets {
                            if pkt.injected {
                                continue;
                            }
                            let text = pkt.text.trim();
                            if text.is_empty() || !should_log_packet(pkt.direction, text) {
                                continue;
                            }
                            let arrow = match pkt.direction {
                                PacketDirection::Sent => "SENT",
                                PacketDirection::Received => "RECV",
                            };
                            log_arena(&character, format!("{arrow}: {text}"));
                            logged_now += 1;
                        }
                        if logged_now > 0 {
                            self.update_row(&character, |r| r.logged_packets += logged_now);
                        }
                    }
                    () = &mut tick => {}
                }
            } else {
                tick.await;
            }

            if let Some(game) = character.game()
                && game.map.id != last_map_id
            {
                let prev = last_map_id;
                last_map_id = game.map.id;
                log_arena(&character, format!("map changed: {prev} -> {last_map_id}"));
                tokio::time::sleep(Duration::from_secs(2)).await;
                dump_snapshot(&character, "map changed").await;
            }
        }
    }

    async fn call(&self, call: Call) -> Result<Value> {
        match call.method.as_str() {
            "overview" => Ok(serde_json::to_value(self.build_overview(&call.host))?),
            "toggle_record" => {
                let character = resolve_character(&call)?;
                self.update_row(&character, |r| {
                    r.recording = !r.recording;
                    if r.recording {
                        r.logged_packets = 0;
                        r.phase = "Starting recorder...".into();
                    }
                });
                Ok(serde_json::to_value(self.build_overview(&call.host))?)
            }
            "dump_now" => {
                let character = resolve_character(&call)?;
                dump_snapshot(&character, "manual").await;
                Ok(serde_json::to_value(read_recent_log(&call.host, 80))?)
            }
            "get_log" => Ok(serde_json::to_value(read_recent_log(&call.host, 80))?),
            "clear_log" => {
                if let Ok(dir) = call.host.data_folder() {
                    let _ = std::fs::remove_file(dir.join("team-arena.log"));
                }
                Ok(serde_json::to_value(Vec::<String>::new())?)
            }
            other => bail!("team-arena has no method `{other}`"),
        }
    }
}

#[cfg(test)]
mod tests {
    use nosvibebot_plugin_api::testkit::{FakeHost, client};

    use super::*;

    #[tokio::test]
    async fn toggle_record_controls_packet_capture() {
        let fake = FakeHost::new();
        fake.add_client(client("c", 7, "Gladiator"));
        let host = fake.host();
        let plugin = Arc::new(TeamArenaPlugin {
            states: Arc::new(Mutex::new(HashMap::new())),
        });

        let task = {
            let (plugin, ch) = (plugin.clone(), fake.character("c"));
            tokio::spawn(async move { plugin.attach(ch).await })
        };

        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(fake.capturing("c"), 0);

        let call = Call {
            host: host.clone(),
            character: host.character("c"),
            method: "toggle_record".into(),
            params: Value::Null,
        };
        plugin.call(call).await.unwrap();

        tokio::time::timeout(Duration::from_secs(2), async {
            while fake.capturing("c") == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("capture started");

        task.abort();
    }
}