use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nosvibebot_plugin_api::{
    Call, Character, Host, Plugin, Result, Value, async_trait, bail, dll, game::ClientStatus,
};
use serde::{Deserialize, Serialize};

const VK_RETURN: u16 = 0x0D;
const VK_ESCAPE: u16 = 0x1B;
const VK_LEFT: u16 = 0x25;
const VK_UP: u16 = 0x26;
const VK_RIGHT: u16 = 0x27;
const VK_DOWN: u16 = 0x28;

const STATUS_NOTHING: i32 = 0;
const STATUS_GAME_START: i32 = 1;
const STATUS_PLAYING: i32 = 2;
const STATUS_GAME_END_MIN: i32 = 3;
const STATUS_GAME_END_MAX: i32 = 5;
const STATUS_FISH_COMBO: i32 = 0xFF;

// Button offsets relative to the center of the game client window (resolution-independent).
const BTN_GAME_START: (i32, i32) = (0, 167);
const BTN_START_MINIGAME: (i32, i32) = (-30, 155);
const BTN_GET_REWARD: (i32, i32) = (129, 52);
const BTN_TRY_AGAIN: (i32, i32) = (-53, 81);
const BTN_FAILED_TRY_AGAIN: (i32, i32) = (-129, 50);

pub fn plugin() -> impl Plugin {
    MinigamesPlugin {
        states: Arc::new(Mutex::new(HashMap::new())),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Config {
    #[serde(default = "default_level")]
    level: u8,
    #[serde(default = "default_target_rounds")]
    target_rounds: u32,
    #[serde(default)]
    unlimited: bool,
    #[serde(default)]
    human_time: bool,
}

fn default_level() -> u8 {
    5
}

fn default_target_rounds() -> u32 {
    20
}

impl Default for Config {
    fn default() -> Self {
        Self {
            level: 5,
            target_rounds: 20,
            unlimited: false,
            human_time: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct LiveSnapshot {
    client_id: String,
    character_name: String,
    running: bool,
    phase: String,
    visible: bool,
    status: i32,
    points: u16,
    required_points: u16,
    hp: u8,
    production_points: i32,
    played_rounds: u32,
    failures: u32,
    config: Config,
    last_error: Option<String>,
    #[serde(skip)]
    pending_auto_start: bool,
}

struct MinigamesPlugin {
    states: Arc<Mutex<HashMap<String, LiveSnapshot>>>,
}

fn fish_pond_required_points(level: u8) -> u16 {
    match level {
        1 => 1000,
        2 => 4000,
        3 => 8000,
        4 => 12000,
        _ => 20000,
    }
}

fn level_button_offset(level: u8) -> (i32, i32) {
    let clamped = level.clamp(1, 5) as i32;
    (-132 + (clamped - 1) * 66, 54)
}

fn resolve_character(call: &Call) -> Result<Character> {
    if let Some(character) = &call.character {
        return Ok(character.clone());
    }
    if let Some(client_id) = call.params.get("clientId").and_then(|v| v.as_str()) {
        if let Some(character) = call.host.character(client_id) {
            return Ok(character);
        }
    }
    bail!("character is not in the game")
}

async fn tap_key(character: &Character, vk: u16, hold_ms: u64) -> Result<()> {
    character.ask::<dll::minigame::SendKey>(dll::minigame::KeyParams { vk, down: true }).await?;
    tokio::time::sleep(Duration::from_millis(hold_ms)).await;
    let _ = character.ask::<dll::minigame::SendKey>(dll::minigame::KeyParams { vk, down: false }).await;
    Ok(())
}

async fn click_center_offset(character: &Character, (dx, dy): (i32, i32)) -> Result<()> {
    character
        .ask::<dll::minigame::SendMouse>(dll::minigame::MouseParams { kind: "move", dx, dy })
        .await?;
    tokio::time::sleep(Duration::from_millis(70)).await;
    character
        .ask::<dll::minigame::SendMouse>(dll::minigame::MouseParams { kind: "down", dx, dy })
        .await?;
    tokio::time::sleep(Duration::from_millis(70)).await;
    character
        .ask::<dll::minigame::SendMouse>(dll::minigame::MouseParams { kind: "up", dx, dy })
        .await?;
    tokio::time::sleep(Duration::from_millis(30)).await;
    let _ = character
        .ask::<dll::minigame::SendMouse>(dll::minigame::MouseParams { kind: "reset", dx: 0, dy: 0 })
        .await;
    Ok(())
}

impl MinigamesPlugin {
    fn is_running(&self, client_id: &str) -> bool {
        self.states
            .lock()
            .unwrap()
            .get(client_id)
            .map(|s| s.running)
            .unwrap_or(false)
    }

    fn build_overview(&self, host: &Host) -> Vec<LiveSnapshot> {
        let map = self.states.lock().unwrap();
        let mut rows: Vec<LiveSnapshot> = host
            .clients()
            .into_iter()
            .filter(|c| c.status == ClientStatus::Connected)
            .filter_map(|c| {
                let player = c.game?.player;
                let mut snap = map.get(&c.id).cloned().unwrap_or_else(|| LiveSnapshot {
                    phase: "Idle".into(),
                    required_points: fish_pond_required_points(Config::default().level),
                    ..Default::default()
                });
                snap.client_id = c.id;
                snap.character_name = player.name;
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

    fn emit_character_and_overview(&self, character: &Character, snap: &LiveSnapshot) {
        let _ = character.emit(snap);
        self.emit_overview(character.host());
    }

    fn set_phase(&self, character: &Character, client_id: &str, phase: impl Into<String>) {
        let snap = {
            let mut map = self.states.lock().unwrap();
            let entry = map.entry(client_id.to_string()).or_default();
            entry.client_id = client_id.to_string();
            entry.character_name = character.name().to_string();
            entry.phase = phase.into();
            entry.clone()
        };
        self.emit_character_and_overview(character, &snap);
    }

    fn stop_with_phase(&self, character: &Character, client_id: &str, phase: impl Into<String>) {
        let snap = {
            let mut map = self.states.lock().unwrap();
            let entry = map.entry(client_id.to_string()).or_default();
            entry.client_id = client_id.to_string();
            entry.character_name = character.name().to_string();
            entry.running = false;
            entry.pending_auto_start = false;
            entry.phase = phase.into();
            entry.clone()
        };
        self.emit_character_and_overview(character, &snap);
    }

    async fn collect_reward_and_restart(
        &self,
        character: &Character,
        client_id: &str,
        cfg: &Config,
    ) -> Result<()> {
        self.set_phase(character, client_id, format!("Collecting Level {} reward...", cfg.level));
        tokio::time::sleep(Duration::from_millis(900)).await;
        if !self.is_running(client_id) {
            return Ok(());
        }

        // 1. Click "Get reward".
        click_center_offset(character, BTN_GET_REWARD).await?;
        tokio::time::sleep(Duration::from_millis(650)).await;

        // 2. Select reward level (1Lv..5Lv).
        click_center_offset(character, level_button_offset(cfg.level)).await?;
        tokio::time::sleep(Duration::from_millis(650)).await;

        // 3. Confirm reward dialog (if any) and clear stray dialogs with Escape.
        let _ = tap_key(character, VK_RETURN, 150).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        let _ = tap_key(character, VK_ESCAPE, 120).await;
        tokio::time::sleep(Duration::from_millis(1600)).await;

        let reached_limit = {
            let mut map = self.states.lock().unwrap();
            let entry = map.entry(client_id.to_string()).or_default();
            entry.played_rounds += 1;
            !cfg.unlimited && entry.played_rounds >= cfg.target_rounds
        };

        if reached_limit {
            self.stop_with_phase(character, client_id, "Done! Target rounds reached.");
            return Ok(());
        }

        if !self.is_running(client_id) {
            return Ok(());
        }

        // Check remaining production points before starting the next round.
        if let Ok(fresh) = character.ask::<dll::minigame::GetState>(()).await {
            if fresh.production_points < 100 {
                self.stop_with_phase(character, client_id, "Done! Out of production points.");
                return Ok(());
            }
        }

        // 4. Click "Try again" and then "Start Game".
        self.set_phase(character, client_id, "Starting next round...");
        click_center_offset(character, BTN_TRY_AGAIN).await?;
        tokio::time::sleep(Duration::from_millis(1100)).await;
        if !self.is_running(client_id) {
            return Ok(());
        }

        click_center_offset(character, BTN_GAME_START).await?;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        Ok(())
    }

    async fn fail_and_restart(&self, character: &Character, client_id: &str) -> Result<()> {
        let snap = {
            let mut map = self.states.lock().unwrap();
            let entry = map.entry(client_id.to_string()).or_default();
            entry.failures += 1;
            entry.phase = "Round failed — retrying...".into();
            entry.clone()
        };
        self.emit_character_and_overview(character, &snap);

        tokio::time::sleep(Duration::from_millis(900)).await;
        if !self.is_running(client_id) {
            return Ok(());
        }

        click_center_offset(character, BTN_FAILED_TRY_AGAIN).await?;
        tokio::time::sleep(Duration::from_millis(1100)).await;
        if !self.is_running(client_id) {
            return Ok(());
        }

        click_center_offset(character, BTN_GAME_START).await?;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        Ok(())
    }
}

#[async_trait]
impl Plugin for MinigamesPlugin {
    async fn attach(&self, character: Character) -> Result<()> {
        let client_id = character.client_id().to_string();
        let cfg: Config = character.settings().unwrap_or_default();
        let initial = LiveSnapshot {
            client_id: client_id.clone(),
            character_name: character.name().to_string(),
            phase: "Idle".into(),
            required_points: fish_pond_required_points(cfg.level),
            config: cfg,
            ..Default::default()
        };
        {
            let mut map = self.states.lock().unwrap();
            map.insert(client_id.clone(), initial.clone());
        }
        self.emit_character_and_overview(&character, &initial);

        loop {
            let (running, pending_auto_start, cfg) = {
                let map = self.states.lock().unwrap();
                match map.get(&client_id) {
                    Some(s) => (s.running, s.pending_auto_start, s.config.clone()),
                    None => (false, false, Config::default()),
                }
            };

            if !running {
                tokio::time::sleep(Duration::from_millis(150)).await;
                continue;
            }

            let state = match character.ask::<dll::minigame::GetState>(()).await {
                Ok(s) => s,
                Err(e) => {
                    let snap = {
                        let mut map = self.states.lock().unwrap();
                        let entry = map.entry(client_id.clone()).or_default();
                        entry.last_error = Some(format!("{e:#}"));
                        entry.clone()
                    };
                    self.emit_character_and_overview(&character, &snap);
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    continue;
                }
            };

            let req = fish_pond_required_points(cfg.level);
            let fp = state.fish_pond.clone();

            let snapshot = {
                let mut map = self.states.lock().unwrap();
                let entry = map.entry(client_id.clone()).or_default();
                entry.client_id = client_id.clone();
                entry.character_name = character.name().to_string();
                entry.visible = state.visible;
                entry.status = state.status;
                entry.production_points = state.production_points;
                entry.required_points = req;
                entry.last_error = None;
                if let Some(ref f) = fp {
                    entry.points = f.points;
                    entry.hp = f.hp;
                }
                if state.visible {
                    entry.pending_auto_start = false;
                    entry.phase = match state.status {
                        STATUS_PLAYING | STATUS_FISH_COMBO => "Playing Fish Pond".into(),
                        STATUS_NOTHING | STATUS_GAME_START => "Ready to start round".into(),
                        s if (STATUS_GAME_END_MIN..=STATUS_GAME_END_MAX).contains(&s) => "Round finished".into(),
                        s => format!("Minigame open (status {s})"),
                    };
                } else {
                    entry.phase = "Waiting for Fish Pond...".into();
                }
                entry.clone()
            };
            self.emit_character_and_overview(&character, &snapshot);

            // If started while the GAMESTART dialog is open, click GAMESTART once automatically.
            if !state.visible && pending_auto_start {
                {
                    let mut map = self.states.lock().unwrap();
                    if let Some(entry) = map.get_mut(&client_id) {
                        entry.pending_auto_start = false;
                    }
                }
                if state.production_points < 100 {
                    self.stop_with_phase(&character, &client_id, "Out of production points.");
                    continue;
                }
                self.set_phase(&character, &client_id, "Clicking GAMESTART...");
                let _ = click_center_offset(&character, BTN_START_MINIGAME).await;
                tokio::time::sleep(Duration::from_millis(1200)).await;
                continue;
            }

            if state.visible {
                if let Some(f) = fp {
                    if state.status == STATUS_FISH_COMBO && f.points < req {
                        let vk = match f.combo_arrow {
                            0 => Some(VK_LEFT),
                            1 => Some(VK_UP),
                            2 => Some(VK_RIGHT),
                            3 => Some(VK_DOWN),
                            _ => None,
                        };
                        if let Some(vk) = vk {
                            let _ = tap_key(&character, vk, if cfg.human_time { 100 } else { 15 }).await;
                            tokio::time::sleep(Duration::from_millis(50)).await;
                            continue;
                        }
                    } else if state.status == STATUS_PLAYING && f.points < req {
                        let slots = [
                            (f.fish_data[0], VK_LEFT),
                            (f.fish_data[1], VK_DOWN),
                            (f.fish_data[2], VK_UP),
                            (f.fish_data[3], VK_RIGHT),
                        ];
                        if let Some((val, vk)) = slots.into_iter().find(|(v, _)| *v < 3) {
                            let hold = if val == 2 {
                                100
                            } else if cfg.human_time {
                                50
                            } else {
                                450
                            };
                            let _ = tap_key(&character, vk, hold).await;
                            tokio::time::sleep(Duration::from_millis(if cfg.human_time { 250 } else { 50 })).await;
                            continue;
                        }
                    } else if (state.status == STATUS_NOTHING || state.status == STATUS_GAME_START) && f.points == 0 {
                        self.set_phase(&character, &client_id, "Clicking Start Game...");
                        let _ = click_center_offset(&character, BTN_GAME_START).await;
                        tokio::time::sleep(Duration::from_millis(1200)).await;
                        continue;
                    } else if (STATUS_GAME_END_MIN..=STATUS_GAME_END_MAX).contains(&state.status) {
                        if f.points >= req {
                            if let Err(e) = self.collect_reward_and_restart(&character, &client_id, &cfg).await {
                                self.stop_with_phase(&character, &client_id, format!("Error: {e:#}"));
                            }
                        } else if let Err(e) = self.fail_and_restart(&character, &client_id).await {
                            self.stop_with_phase(&character, &client_id, format!("Error: {e:#}"));
                        }
                        continue;
                    }
                }
            }

            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    }

    async fn call(&self, call: Call) -> Result<Value> {
        match call.method.as_str() {
            "overview" => Ok(serde_json::to_value(self.build_overview(&call.host))?),
            "stop_all" => {
                {
                    let mut map = self.states.lock().unwrap();
                    for entry in map.values_mut() {
                        if entry.running {
                            entry.running = false;
                            entry.pending_auto_start = false;
                            entry.phase = "Stopped".into();
                        }
                    }
                }
                let rows = self.build_overview(&call.host);
                for row in &rows {
                    if let Some(character) = call.host.character(&row.client_id) {
                        let _ = character.emit(row);
                    }
                }
                let _ = call.host.emit(&rows);
                Ok(serde_json::to_value(rows)?)
            }
            "get_state" => {
                let character = resolve_character(&call)?;
                let client_id = character.client_id().to_string();
                let mut snap = {
                    let map = self.states.lock().unwrap();
                    map.get(&client_id).cloned().unwrap_or_else(|| {
                        let cfg: Config = character.settings().unwrap_or_default();
                        LiveSnapshot {
                            phase: "Idle".into(),
                            required_points: fish_pond_required_points(cfg.level),
                            config: cfg,
                            ..Default::default()
                        }
                    })
                };
                snap.client_id = client_id;
                snap.character_name = character.name().to_string();
                Ok(serde_json::to_value(snap)?)
            }
            "set_config" => {
                let character = resolve_character(&call)?;
                let client_id = character.client_id().to_string();
                let cfg: Config = call.params()?;
                character.save_settings(&cfg)?;
                let snap = {
                    let mut map = self.states.lock().unwrap();
                    let entry = map.entry(client_id.clone()).or_default();
                    entry.client_id = client_id;
                    entry.character_name = character.name().to_string();
                    entry.required_points = fish_pond_required_points(cfg.level);
                    entry.config = cfg;
                    entry.clone()
                };
                self.emit_character_and_overview(&character, &snap);
                Ok(serde_json::to_value(snap)?)
            }
            "start" => {
                let character = resolve_character(&call)?;
                let client_id = character.client_id().to_string();
                let snap = {
                    let mut map = self.states.lock().unwrap();
                    let entry = map.entry(client_id.clone()).or_default();
                    entry.client_id = client_id;
                    entry.character_name = character.name().to_string();
                    entry.running = true;
                    entry.pending_auto_start = true;
                    entry.played_rounds = 0;
                    entry.failures = 0;
                    entry.last_error = None;
                    entry.phase = "Starting...".into();
                    entry.clone()
                };
                self.emit_character_and_overview(&character, &snap);
                Ok(serde_json::to_value(snap)?)
            }
            "stop" => {
                let character = resolve_character(&call)?;
                let client_id = character.client_id().to_string();
                let snap = {
                    let mut map = self.states.lock().unwrap();
                    let entry = map.entry(client_id.clone()).or_default();
                    entry.client_id = client_id;
                    entry.character_name = character.name().to_string();
                    entry.running = false;
                    entry.pending_auto_start = false;
                    entry.phase = "Stopped".into();
                    entry.clone()
                };
                self.emit_character_and_overview(&character, &snap);
                Ok(serde_json::to_value(snap)?)
            }
            other => bail!("unknown method `{other}`"),
        }
    }
}

#[cfg(test)]
mod tests {
    use nosvibebot_plugin_api::json;
    use nosvibebot_plugin_api::testkit::{FakeHost, client};

    use super::*;

    #[tokio::test]
    async fn toggles_running_updates_config_and_reports_overview() {
        let fake = FakeHost::new();
        fake.add_client(client("c", 7, "Hero"));
        let host = fake.host();
        let p = plugin();

        let cfg = p
            .call(Call {
                host: host.clone(),
                character: host.character("c"),
                method: "set_config".into(),
                params: json!({ "level": 3, "targetRounds": 10, "unlimited": false, "humanTime": true }),
            })
            .await
            .unwrap();
        assert_eq!(cfg["requiredPoints"], 8000);

        let started = p
            .call(Call {
                host: host.clone(),
                character: None,
                method: "start".into(),
                params: json!({ "clientId": "c" }),
            })
            .await
            .unwrap();
        assert_eq!(started["running"], true);

        let overview = p
            .call(Call {
                host: host.clone(),
                character: None,
                method: "overview".into(),
                params: Value::Null,
            })
            .await
            .unwrap();
        assert_eq!(overview.as_array().unwrap().len(), 1);
        assert_eq!(overview[0]["characterName"], "Hero");
        assert_eq!(overview[0]["running"], true);

        let stopped = p
            .call(Call {
                host: host.clone(),
                character: None,
                method: "stop_all".into(),
                params: Value::Null,
            })
            .await
            .unwrap();
        assert_eq!(stopped[0]["running"], false);
    }

    #[test]
    fn level_buttons_span_symmetrically() {
        assert_eq!(level_button_offset(1), (-132, 54));
        assert_eq!(level_button_offset(3), (0, 54));
        assert_eq!(level_button_offset(5), (132, 54));
    }
}