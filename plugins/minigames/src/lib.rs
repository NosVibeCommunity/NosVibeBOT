use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nosvibebot_plugin_api::{
    Call, Character, Host, Plugin, Result, Value, async_trait, bail, dll,
    game::ClientStatus,
    gamefiles::CatalogKind,
};
use serde::{Deserialize, Serialize};

const VK_RETURN: u16 = 0x0D;
const VK_ESCAPE: u16 = 0x1B;
const VK_LEFT: u16 = 0x25;
const VK_UP: u16 = 0x26;
const VK_RIGHT: u16 = 0x27;
const VK_DOWN: u16 = 0x28;

const KIND_STONE_QUARRY: u8 = 0;
const KIND_SAW_MILL: u8 = 1;
const KIND_SHOOTING_RANGE: u8 = 2;
const KIND_FISH_POND: u8 = 3;

const STATUS_NOTHING: i32 = 0;
const STATUS_GAME_START: i32 = 1;
const STATUS_PLAYING: i32 = 2;
const STATUS_GAME_END_MIN: i32 = 3;
const STATUS_GAME_END_MAX: i32 = 5;
const STATUS_FISH_COMBO: i32 = 0xFF;

//const VNUM_REWARD_COUPON: u32 = 1270;
const VNUM_PRODUCTION_COUPON: u32 = 1271;
const MAX_PRODUCTION_POINTS: i32 = 2000;

// Button offsets relative to the center of the game client window (resolution-independent).
const BTN_GAME_START: (i32, i32) = (0, 167);
const BTN_START_MINIGAME: (i32, i32) = (-30, 155);
const BTN_GET_REWARD: (i32, i32) = (129, 52);
const BTN_TRY_AGAIN: (i32, i32) = (-53, 81);
const BTN_STOP_MINIGAME: (i32, i32) = (55, 81);
const BTN_FAILED_TRY_AGAIN: (i32, i32) = (-129, 50);

// 8 Miniland minigame arrow offsets clockwise from top, relative to client window center.
const ARROW_OFFSETS: [(i32, i32); 8] = [
    (0, -55),
    (56, -32),
    (78, -2),
    (56, 54),
    (0, 80),
    (-57, 55),
    (-77, 0),
    (-57, -58),
];

pub fn plugin() -> impl Plugin {
    MinigamesPlugin {
        states: Arc::new(Mutex::new(HashMap::new())),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum GameChoice {
    #[default]
    Auto,
    StoneQuarry,
    SawMill,
    ShootingRange,
    FishPond,
}

impl GameChoice {
    fn matches_kind(self, kind: u8) -> bool {
        match self {
            Self::Auto => kind <= KIND_FISH_POND,
            Self::StoneQuarry => kind == KIND_STONE_QUARRY,
            Self::SawMill => kind == KIND_SAW_MILL,
            Self::ShootingRange => kind == KIND_SHOOTING_RANGE,
            Self::FishPond => kind == KIND_FISH_POND,
        }
    }

    fn default_kind(self) -> u8 {
        match self {
            Self::StoneQuarry => KIND_STONE_QUARRY,
            Self::SawMill => KIND_SAW_MILL,
            Self::ShootingRange => KIND_SHOOTING_RANGE,
            Self::Auto | Self::FishPond => KIND_FISH_POND,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Config {
    #[serde(default)]
    game: GameChoice,
    #[serde(default = "default_level")]
    level: u8,
    #[serde(default = "default_target_rounds")]
    target_rounds: u32,
    #[serde(default)]
    unlimited: bool,
    #[serde(default)]
    human_time: bool,
    #[serde(default)]
    use_production_coupon: bool,
    #[serde(default)]
    use_reward_coupon: bool,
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
            game: GameChoice::Auto,
            level: 5,
            target_rounds: 20,
            unlimited: false,
            human_time: false,
            use_production_coupon: false,
            use_reward_coupon: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct LiveSnapshot {
    client_id: String,
    character_name: String,
    active_game: String,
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
    #[serde(skip)]
    round_counted: bool,
}

struct MinigamesPlugin {
    states: Arc<Mutex<HashMap<String, LiveSnapshot>>>,
}

fn game_name(kind: u8) -> &'static str {
    match kind {
        KIND_STONE_QUARRY => "Stone Quarry",
        KIND_SAW_MILL => "Saw Mill",
        KIND_SHOOTING_RANGE => "Shooting Range",
        KIND_FISH_POND => "Fish Pond",
        _ => "None",
    }
}

fn required_points(kind: u8, level: u8) -> u16 {
    match kind {
        KIND_STONE_QUARRY => match level {
            1 => 1000,
            2 => 5000,
            3 => 8000,
            4 => 12000,
            _ => 16000,
        },
        KIND_SAW_MILL => {
            let base = match level {
                1 => 1000,
                2 => 5000,
                3 => 10000,
                4 => 14000,
                _ => 20000,
            };
            base + 100
        }
        KIND_SHOOTING_RANGE => match level {
            1 => 1000,
            2 => 4000,
            3 => 8000,
            4 => 15000,
            _ => 25000,
        },
        KIND_FISH_POND => match level {
            1 => 1000,
            2 => 4000,
            3 => 8000,
            4 => 12000,
            _ => 20000,
        },
        _ => 0,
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
    if hold_ms > 0 {
        tokio::time::sleep(Duration::from_millis(hold_ms)).await;
    }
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

/// Finds a Production Coupon vnum in the character's inventory, including limited/event variants
/// that share the base icon or localized name of vnum 1271.
async fn find_production_coupon_vnum(character: &Character) -> Option<u32> {
    let bags = character.inventory().await.ok()?;

    // 1. Direct match on the standard Production Coupon vnum.
    for bag in &bags {
        if let Some(item) = bag.items.iter().find(|i| i.vnum == VNUM_PRODUCTION_COUPON && i.quantity > 0) {
            return Some(item.vnum);
        }
    }

    // 2. Match limited/event variants by catalog icon and name in the client's language.
    if let Ok(entries) = character
        .host()
        .search(character.client_id(), CatalogKind::Item, VNUM_PRODUCTION_COUPON.to_string())
        .await
    {
        if let Some(base) = entries.into_iter().find(|e| e.vnum == VNUM_PRODUCTION_COUPON) {
            for bag in &bags {
                if let Some(item) = bag.items.iter().find(|i| {
                    i.quantity > 0
                        && ((base.icon != 0 && i.icon == base.icon)
                            || i.name.eq_ignore_ascii_case(&base.name)
                            || i.name.starts_with(&base.name))
                }) {
                    return Some(item.vnum);
                }
            }
        }
    }

    None
}

async fn wait_for_round_reset(character: &Character, human_time: bool) {
    for _ in 0..18 {
        tokio::time::sleep(Duration::from_millis(150)).await;
        if let Ok(s) = character
            .ask::<dll::minigame::GetState>(dll::minigame::GetStateParams { human_time })
            .await
        {
            if !s.visible || s.status == STATUS_PLAYING || s.points == 0 {
                break;
            }
        }
    }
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
                let mut snap = map.get(&c.id).cloned().unwrap_or_else(|| {
                    let cfg = Config::default();
                    LiveSnapshot {
                        active_game: game_name(cfg.game.default_kind()).into(),
                        phase: "Idle".into(),
                        required_points: required_points(cfg.game.default_kind(), cfg.level),
                        config: cfg,
                        ..Default::default()
                    }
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

    /// Uses Production Coupons until production points reach 2,000 or no coupons remain.
    /// Returns `true` if the character has >= 100 points afterwards and is ready to play.
    async fn refill_production_points(
        &self,
        character: &Character,
        client_id: &str,
        cfg: &Config,
        exit_minigame_first: bool,
    ) -> Result<bool> {
        if !cfg.use_production_coupon {
            self.stop_with_phase(character, client_id, "Done! Out of production points.");
            return Ok(false);
        }

        if exit_minigame_first {
            self.set_phase(character, client_id, "Exiting minigame to refill points...");
            click_center_offset(character, BTN_STOP_MINIGAME).await?;
            tokio::time::sleep(Duration::from_millis(1200)).await;
        }

        let mut points = character
            .ask::<dll::minigame::GetState>(dll::minigame::GetStateParams { human_time: cfg.human_time })
            .await?
            .production_points;

        for _ in 0..5 {
            if !self.is_running(client_id) {
                return Ok(false);
            }
            if points >= MAX_PRODUCTION_POINTS {
                break;
            }

            let Some(vnum) = find_production_coupon_vnum(character).await else {
                break;
            };

            self.set_phase(
                character,
                client_id,
                format!("Using Production Coupon ({points}/{MAX_PRODUCTION_POINTS})..."),
            );

            if let Err(e) = character.use_item(vnum).await {
                if points >= 100 {
                    break;
                }
                self.stop_with_phase(character, client_id, format!("Coupon failed: {e:#}"));
                return Ok(false);
            }

            tokio::time::sleep(Duration::from_millis(450)).await;
            let _ = tap_key(character, VK_RETURN, 120).await;
            tokio::time::sleep(Duration::from_millis(650)).await;
            let _ = tap_key(character, VK_ESCAPE, 100).await;
            tokio::time::sleep(Duration::from_millis(350)).await;

            let updated = character
                .ask::<dll::minigame::GetState>(dll::minigame::GetStateParams { human_time: cfg.human_time })
                .await?
                .production_points;

            {
                let mut map = self.states.lock().unwrap();
                if let Some(entry) = map.get_mut(client_id) {
                    entry.production_points = updated;
                }
            }

            if updated <= points {
                // Stop retrying if the game did not accept the coupon (e.g. cap reached or blocked).
                points = updated;
                break;
            }
            points = updated;
        }

        if points < 100 {
            self.stop_with_phase(character, client_id, "Done! Out of production points and coupons.");
            return Ok(false);
        }

        // Re-enter the minigame if we exited to Miniland.
        let fresh = character
            .ask::<dll::minigame::GetState>(dll::minigame::GetStateParams { human_time: cfg.human_time })
            .await?;

        if !fresh.visible && fresh.arrow_mask != 0 {
            if let Some(idx) = (0..8u8).find(|i| (fresh.arrow_mask & (1 << i)) != 0) {
                self.set_phase(character, client_id, "Re-entering minigame...");
                let (ax, ay) = ARROW_OFFSETS[idx as usize];
                click_center_offset(character, (ax, ay)).await?;
                tokio::time::sleep(Duration::from_millis(500)).await;
                click_center_offset(character, (ax, ay + 40)).await?;
                tokio::time::sleep(Duration::from_millis(500)).await;
                click_center_offset(character, BTN_START_MINIGAME).await?;
                tokio::time::sleep(Duration::from_millis(1000)).await;
            }
        }

        Ok(true)
    }

    async fn collect_reward_and_restart(
        &self,
        character: &Character,
        client_id: &str,
        cfg: &Config,
    ) -> Result<()> {
        self.set_phase(character, client_id, format!("Collecting Level {} reward...", cfg.level));
        tokio::time::sleep(Duration::from_millis(1100)).await;
        if !self.is_running(client_id) {
            return Ok(());
        }

        // 1. Click "Get reward".
        click_center_offset(character, BTN_GET_REWARD).await?;
        tokio::time::sleep(Duration::from_millis(900)).await;

        // 2. Select reward level (1Lv..5Lv).
        click_center_offset(character, level_button_offset(cfg.level)).await?;
        tokio::time::sleep(Duration::from_millis(850)).await;

        // 3. Handle the optional 2x Reward Coupon prompt.
        if cfg.use_reward_coupon {
            let _ = tap_key(character, VK_RETURN, 150).await;
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let _ = tap_key(character, VK_ESCAPE, 120).await;
        tokio::time::sleep(Duration::from_millis(1500)).await;

        let reached_limit = {
            let mut map = self.states.lock().unwrap();
            let entry = map.entry(client_id.to_string()).or_default();
            if !entry.round_counted {
                entry.played_rounds += 1;
                entry.round_counted = true;
            }
            !cfg.unlimited && entry.played_rounds >= cfg.target_rounds
        };

        if reached_limit {
            self.stop_with_phase(character, client_id, "Done! Target rounds reached.");
            return Ok(());
        }

        if !self.is_running(client_id) {
            return Ok(());
        }

        if let Ok(fresh) = character
            .ask::<dll::minigame::GetState>(dll::minigame::GetStateParams { human_time: cfg.human_time })
            .await
        {
            if fresh.production_points < 100 {
                let _ = self.refill_production_points(character, client_id, cfg, true).await?;
                return Ok(());
            }
        }

        self.set_phase(character, client_id, "Starting next round...");
        click_center_offset(character, BTN_TRY_AGAIN).await?;
        tokio::time::sleep(Duration::from_millis(1000)).await;
        if !self.is_running(client_id) {
            return Ok(());
        }

        click_center_offset(character, BTN_GAME_START).await?;
        wait_for_round_reset(character, cfg.human_time).await;
        Ok(())
    }

    async fn fail_and_restart(&self, character: &Character, client_id: &str, cfg: &Config) -> Result<()> {
        let snap = {
            let mut map = self.states.lock().unwrap();
            let entry = map.entry(client_id.to_string()).or_default();
            if !entry.round_counted {
                entry.failures += 1;
                entry.round_counted = true;
            }
            entry.phase = "Round failed — retrying...".into();
            entry.clone()
        };
        self.emit_character_and_overview(character, &snap);

        tokio::time::sleep(Duration::from_millis(1000)).await;
        if !self.is_running(client_id) {
            return Ok(());
        }

        if let Ok(fresh) = character
            .ask::<dll::minigame::GetState>(dll::minigame::GetStateParams { human_time: cfg.human_time })
            .await
        {
            if fresh.production_points < 100 {
                let _ = self.refill_production_points(character, client_id, cfg, true).await?;
                return Ok(());
            }
        }

        click_center_offset(character, BTN_FAILED_TRY_AGAIN).await?;
        tokio::time::sleep(Duration::from_millis(1000)).await;
        if !self.is_running(client_id) {
            return Ok(());
        }

        click_center_offset(character, BTN_GAME_START).await?;
        wait_for_round_reset(character, cfg.human_time).await;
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
            active_game: game_name(cfg.game.default_kind()).into(),
            phase: "Idle".into(),
            required_points: required_points(cfg.game.default_kind(), cfg.level),
            config: cfg,
            ..Default::default()
        };
        {
            let mut map = self.states.lock().unwrap();
            map.insert(client_id.clone(), initial.clone());
        }
        self.emit_character_and_overview(&character, &initial);

        let mut last_ui_emit = std::time::Instant::now();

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

            let state = match character
                .ask::<dll::minigame::GetState>(dll::minigame::GetStateParams { human_time: cfg.human_time })
                .await
            {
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

            let req = required_points(state.kind, cfg.level);
            let active_name = game_name(state.kind);
            let matched = state.visible && cfg.game.matches_kind(state.kind);

            let snapshot = {
                let mut map = self.states.lock().unwrap();
                let entry = map.entry(client_id.clone()).or_default();
                entry.client_id = client_id.clone();
                entry.character_name = character.name().to_string();
                entry.visible = state.visible;
                entry.status = state.status;
                entry.production_points = state.production_points;
                entry.last_error = None;
                if state.visible {
                    entry.active_game = active_name.into();
                    entry.required_points = req;
                    entry.points = state.points;
                    entry.hp = state.hp;
                    entry.pending_auto_start = false;
                    if state.status == STATUS_PLAYING || state.status == STATUS_FISH_COMBO || state.points == 0 {
                        entry.round_counted = false;
                    }
                    entry.phase = if !matched {
                        format!("Opened {active_name} (skipped by filter)")
                    } else {
                        match state.status {
                            STATUS_PLAYING | STATUS_FISH_COMBO => format!("Playing {active_name}"),
                            STATUS_NOTHING | STATUS_GAME_START => "Ready to start round".into(),
                            s if (STATUS_GAME_END_MIN..=STATUS_GAME_END_MAX).contains(&s) => "Round finished".into(),
                            s => format!("{active_name} open (status {s})"),
                        }
                    };
                } else {
                    entry.phase = "Waiting for minigame...".into();
                }
                entry.clone()
            };

            if last_ui_emit.elapsed() >= Duration::from_millis(100) {
                self.emit_character_and_overview(&character, &snapshot);
                last_ui_emit = std::time::Instant::now();
            }

            if !state.visible && pending_auto_start {
                {
                    let mut map = self.states.lock().unwrap();
                    if let Some(entry) = map.get_mut(&client_id) {
                        entry.pending_auto_start = false;
                    }
                }
                if state.production_points < 100 {
                    let ok = self
                        .refill_production_points(&character, &client_id, &cfg, false)
                        .await
                        .unwrap_or(false);
                    if !ok {
                        continue;
                    }
                }
                self.set_phase(&character, &client_id, "Clicking GAMESTART...");
                let _ = click_center_offset(&character, BTN_START_MINIGAME).await;
                tokio::time::sleep(Duration::from_millis(1200)).await;
                continue;
            }

            if matched {
                if (state.status == STATUS_NOTHING || state.status == STATUS_GAME_START) && state.points == 0 {
                    self.set_phase(&character, &client_id, "Clicking Start Game...");
                    let _ = click_center_offset(&character, BTN_GAME_START).await;
                    tokio::time::sleep(Duration::from_millis(1200)).await;
                    continue;
                }

                if (STATUS_GAME_END_MIN..=STATUS_GAME_END_MAX).contains(&state.status) {
                    if state.points >= req {
                        if let Err(e) = self.collect_reward_and_restart(&character, &client_id, &cfg).await {
                            self.stop_with_phase(&character, &client_id, format!("Error: {e:#}"));
                        }
                    } else if let Err(e) = self.fail_and_restart(&character, &client_id, &cfg).await {
                        self.stop_with_phase(&character, &client_id, format!("Error: {e:#}"));
                    }
                    continue;
                }

                if state.points < req {
                    match state.kind {
                        KIND_FISH_POND => {
                            if let Some(ref f) = state.fish_pond {
                                if state.status == STATUS_FISH_COMBO {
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
                                } else if state.status == STATUS_PLAYING {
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
                                        tokio::time::sleep(Duration::from_millis(if cfg.human_time { 250 } else { 50 }))
                                            .await;
                                        continue;
                                    }
                                }
                            }
                        }
                        KIND_STONE_QUARRY if state.status == STATUS_PLAYING => {
                            if state.suggested_key != 0 {
                                let _ = tap_key(&character, state.suggested_key, 2).await;
                                tokio::time::sleep(Duration::from_millis(5)).await;
                                continue;
                            }
                        }
                        KIND_SAW_MILL if state.status == STATUS_PLAYING => {
                            if state.suggested_key != 0 {
                                let _ = tap_key(&character, state.suggested_key, 5).await;
                                tokio::time::sleep(Duration::from_millis(50)).await;
                                continue;
                            }
                        }
                        KIND_SHOOTING_RANGE if state.status == STATUS_PLAYING => {
                            if state.suggested_key != 0 {
                                let cooldown = if state.suggested_key == VK_UP { 5 } else { 10 };
                                let _ = tap_key(&character, state.suggested_key, 2).await;
                                tokio::time::sleep(Duration::from_millis(cooldown)).await;
                                continue;
                            }
                        }
                        _ => {}
                    }
                }
            }

            let tick_ms = if matched && state.status == STATUS_PLAYING && state.kind != KIND_FISH_POND {
                5
            } else {
                15
            };
            tokio::time::sleep(Duration::from_millis(tick_ms)).await;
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
                            active_game: game_name(cfg.game.default_kind()).into(),
                            phase: "Idle".into(),
                            required_points: required_points(cfg.game.default_kind(), cfg.level),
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
                    if !entry.visible {
                        let k = cfg.game.default_kind();
                        entry.active_game = game_name(k).into();
                        entry.required_points = required_points(k, cfg.level);
                    }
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
                    entry.round_counted = false;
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
                params: json!({
                    "game": "stone_quarry",
                    "level": 5,
                    "targetRounds": 10,
                    "unlimited": false,
                    "humanTime": true,
                    "useProductionCoupon": true,
                    "useRewardCoupon": true
                }),
            })
            .await
            .unwrap();
        assert_eq!(cfg["requiredPoints"], 16000);
        assert_eq!(cfg["activeGame"], "Stone Quarry");
        assert_eq!(cfg["config"]["useProductionCoupon"], true);
        assert_eq!(cfg["config"]["useRewardCoupon"], true);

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
        assert_eq!(overview[0]["running"], true);
    }

    #[test]
    fn required_points_match_each_minigame() {
        assert_eq!(required_points(KIND_STONE_QUARRY, 5), 16000);
        assert_eq!(required_points(KIND_SAW_MILL, 5), 20100);
        assert_eq!(required_points(KIND_SHOOTING_RANGE, 5), 25000);
        assert_eq!(required_points(KIND_FISH_POND, 5), 20000);
    }

    #[test]
    fn level_buttons_span_symmetrically() {
        assert_eq!(level_button_offset(1), (-132, 54));
        assert_eq!(level_button_offset(3), (0, 54));
        assert_eq!(level_button_offset(5), (132, 54));
    }
}