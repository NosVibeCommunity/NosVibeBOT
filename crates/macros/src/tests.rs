//! The engine against a game and a host of its own making.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::Duration,
};

use crate::MacroEvent;
use futures_util::future::BoxFuture;
use nosvibebot_configs::{
    bot::{BotConfig, BotStatus},
    config::{Config, ConfigBody, FORMAT},
    macros::{
        BotAction, BotHelp, Check, Cmp, GameRef, LogLevel, MacroCharacter, MacroConfig, MacroMember, PathPoint, Permission, Program,
        RunState, Step, Trigger,
    },
};
use nosvibebot_game::{
    ClientInfo, Position,
    packets::{Packet, PacketDirection, PacketRule},
};
use nosvibebot_gamefiles::MapGrid;
use nosvibebot_link::{
    GameLink,
    testkit::{FakeGame, ground_item, monster},
};
use serde_json::json;

use super::*;

#[derive(Default)]
struct FakeHost {
    game: Mutex<Option<Arc<FakeGame>>>,
    macros: Mutex<Vec<Config>>,
    holds: Mutex<Vec<String>>,
    capturing: Mutex<bool>,
    bot_starts: Mutex<u32>,
    bot_running: Mutex<bool>,
    directives: Mutex<Vec<nosvibebot_bot::Directive>>,
    stored: Mutex<Vec<Config>>,
    /// What the macros have the DLL drop.
    blocked: Mutex<Vec<PacketRule>>,
    /// The fake bot has something to fight (monsters came).
    busy: Mutex<bool>,
}

impl Host for FakeHost {
    fn link(&self, _: &str) -> Option<Arc<dyn GameLink>> {
        self.game.lock().unwrap().clone().map(|game| game as Arc<dyn GameLink>)
    }
    fn clients(&self) -> Vec<ClientInfo> {
        Vec::new()
    }
    fn macros_of(&self, _: &str) -> Vec<Config> {
        self.macros.lock().unwrap().clone()
    }
    fn bot_config(&self, _: &str) -> BotConfig {
        BotConfig::default()
    }
    fn own_bot_config(&self, _: &str) -> BotConfig {
        BotConfig::default()
    }
    fn stored_config(&self, id: &str) -> Option<Config> {
        self.stored.lock().unwrap().iter().find(|config| config.id == id).cloned()
    }
    fn bot_status(&self, _: &str) -> BotStatus {
        BotStatus { running: *self.bot_running.lock().unwrap(), ..BotStatus::default() }
    }
    fn start_bot(&self, _: &str) -> anyhow::Result<()> {
        *self.bot_starts.lock().unwrap() += 1;
        *self.bot_running.lock().unwrap() = true;
        Ok(())
    }
    fn stop_bot(&self, _: &str) -> BoxFuture<'static, anyhow::Result<bool>> {
        Box::pin(async { Ok(true) })
    }
    fn direct_bot(&self, _: &str, directive: nosvibebot_bot::Directive) {
        self.directives.lock().unwrap().push(directive);
    }
    fn override_bot(&self, _: &str, _: Option<BotConfig>) {}
    fn bot_settled(&self, _: &str) -> bool {
        // The fake bot is done fighting as soon as it is told to fight, unless it is busy.
        !*self.busy.lock().unwrap() && self.directives.lock().unwrap().last().is_some_and(|directive| directive.fight.is_some())
    }
    fn hold_bot(&self, _: &str, holder: &str, _: &str) {
        self.holds.lock().unwrap().push(holder.to_owned());
    }
    fn release_bot(&self, _: &str, holder: &str) {
        self.holds.lock().unwrap().retain(|held| held != holder);
    }
    fn grid(&self, _: &str, _: u32) -> BoxFuture<'static, Option<Arc<MapGrid>>> {
        Box::pin(async { None })
    }
    fn capture_packets(&self, _: &str, wanted: bool) {
        *self.capturing.lock().unwrap() = wanted;
    }
    fn block_packets(&self, _: &str, rules: Vec<PacketRule>) -> BoxFuture<'static, anyhow::Result<()>> {
        *self.blocked.lock().unwrap() = rules;
        Box::pin(async { Ok(()) })
    }
    fn dialog_answer(&self, _: &str, dialog: u32) -> BoxFuture<'static, Option<String>> {
        // The time-space mentor of the game files.
        Box::pin(async move { (dialog == 3318).then(|| "n_run 6 0".to_owned()) })
    }
    fn report(&self, _: MacroEvent) {}
}

fn script(source: &str) -> MacroConfig {
    MacroConfig::of_script(source)
}

/// A macro whose bot follows its route: it runs alongside the bot.
fn alongside(mut body: MacroConfig) -> MacroConfig {
    body.characters[0].bot.route = true;
    body
}

fn config(id: &str, body: MacroConfig) -> Config {
    Config { nosvibebot: FORMAT, id: id.into(), name: format!("Macro {id}"), description: String::new(), body: ConfigBody::Macro(body) }
}

struct Setup {
    engine: Arc<Macros>,
    host: Arc<FakeHost>,
    dyn_host: Arc<dyn Host>,
    game: Arc<FakeGame>,
}

fn setup() -> Setup {
    let game = FakeGame::new();
    let host = Arc::new(FakeHost::default());
    *host.game.lock().unwrap() = Some(game.clone());
    let dyn_host: Arc<dyn Host> = host.clone();
    Setup { engine: Arc::default(), host, dyn_host, game }
}

impl Setup {
    /// Runs a macro to its end and answers the run.
    async fn run(&self, body: MacroConfig) -> MacroRun {
        self.run_with(body, Vec::new()).await
    }

    async fn run_with(&self, body: MacroConfig, members: Vec<MacroMember>) -> MacroRun {
        let (run_id, mut done) = self.engine.start(&self.dyn_host, "c", config("m", body), members, "test").unwrap();
        tokio::time::timeout(Duration::from_secs(20), done.wait_for(|done| *done)).await.expect("the macro did not end").unwrap();
        self.find(&run_id)
    }

    fn find(&self, run_id: &str) -> MacroRun {
        let client = self.engine.client("c");
        let state = client.state.lock().unwrap();
        state.runs.iter().find(|run| run.info.run_id == run_id).unwrap().describe()
    }

    fn logs(&self) -> Vec<(LogLevel, String)> {
        let client = self.engine.client("c");
        let state = client.state.lock().unwrap();
        state.logs.iter().map(|line| (line.level, line.text.clone())).collect()
    }
}

#[tokio::test]
async fn a_script_reads_and_counts_what_is_around() {
    let setup = setup();
    let run = setup
        .run(script(
            r#"
            assert(player.hp() == 80 and player.name() == "Hero" and player.gold() == 1234 and player.get().type == "player")
            local x, y = player.position()
            assert(x == 10 and y == 10)
            assert(count_monsters({ radius = 5 }) == 2, "two monsters within 5 cells")
            assert(count_monsters({ radius = 100, vnum = 444 }) == 1)
            assert(count_monsters({ radius = 100, vnum = { 333, 444 } }) == 3)
            local nearest = nearest_monster()
            assert(nearest.id == 1 and nearest.type == "monster" and nearest.distance == 2)
            assert(count_enemies(5) == 2)
            assert(#players() == 0, "the character is not among the players")
            assert(inventory.count("healing potion") == 5 and inventory.count("potion") == 5 and inventory.count(1012) == 5)
            assert(inventory.free_slots() == 47)
            print("all good", 42)
            "#,
        ))
        .await;
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    assert!(setup.logs().contains(&(LogLevel::Info, "all good 42".into())));
}

/// Waiting is never computing, however long it takes; a check that never waits still is.
#[tokio::test]
async fn long_waits_are_not_busy_loops() {
    let setup = setup();
    let run = setup.run(script("wait(4) print('woke')")).await;
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);

    let run = setup.run(script("wait_until(function() while true do end end)")).await;
    assert_eq!(run.state, RunState::Failed);
    assert!(run.error.unwrap().contains("without waiting"));
}

/// A macro that takes over has the bot stand by, tells it to fight and waits until it is
/// done, and walks paths through their points.
#[tokio::test]
async fn the_macro_directs_the_bot() {
    use nosvibebot_bot::Directive;
    let setup = setup();
    let steps = vec![
        Step::WalkPath { map_id: None, map_name: String::new(), points: vec![PathPoint::cell(15, 15), PathPoint::cell(20, 22)] },
        Step::Fight { radius: 6, timeout_seconds: 5, clear_seconds: 0 },
        Step::BotHelp { help: BotHelp { items: true, fight: true, pick_up: true, route: false } },
        Step::Bot { action: BotAction::Route },
    ];
    let run = setup.run(MacroConfig::of_steps(steps)).await;
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    assert_eq!(setup.game.world.lock().unwrap().player.position, Position { x: 20, y: 22 });
    let directives = setup.host.directives.lock().unwrap().clone();
    let items = BotHelp::default();
    let all = BotHelp { items: true, fight: true, pick_up: true, route: false };
    assert_eq!(
        directives,
        vec![
            Directive::help(items),
            Directive { help: items, fight: Some(Some(6)) },
            Directive::help(items),
            Directive::help(all),
            Directive::help(BotHelp { route: true, ..all }),
        ]
    );
    assert_eq!(*setup.host.bot_starts.lock().unwrap(), 1, "the bot was started for the macro");
    assert!(setup.host.holds.lock().unwrap().is_empty());

    // The configs a macro chose must be on this PC.
    let mut chosen = script("print(1)");
    chosen.characters[0].configs.combat = Some("x".into());
    let missing = setup.engine.start(&setup.dyn_host, "c", config("m", chosen), Vec::new(), "test");
    assert!(missing.unwrap_err().to_string().contains("no longer among"));
}

#[tokio::test]
async fn a_filter_with_a_typo_is_an_error() {
    let run = setup().run(script("count_monsters({ raduis = 5 })")).await;
    assert_eq!(run.state, RunState::Failed);
    assert!(run.error.unwrap().contains("raduis"));
}

#[tokio::test]
async fn walking_fighting_and_items() {
    let setup = setup();
    let run = setup
        .run(script(
            r#"
            assert(player.walk_to(20, 30))
            assert(not player.walk_to(999, 1, { timeout = 1 }))
            assert(kill_all({ radius = 100, vnum = 333 }) == 2)
            assert(count_monsters({ radius = 100 }) == 1)
            assert(inventory.use("Healing Potion"))
            assert(not inventory.use(5555))
            assert(map.use_portal({ x = 50, y = 50 }))
            assert(map.id() == 2)
            "#,
        ))
        .await;
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    assert_eq!(setup.game.world.lock().unwrap().bags[0].items[0].quantity, 4);
    assert_eq!(setup.game.called("skills.use").len(), 2);
}

#[tokio::test]
async fn stop_ends_and_fail_fails() {
    let setup = setup();
    let run = setup.run(script("stop('enough') error('never')")).await;
    assert_eq!((run.state, run.error), (RunState::Finished, None));
    assert!(setup.logs().contains(&(LogLevel::Info, "Ended: enough".into())));

    let run = setup.run(script("\nfail('no potions left')")).await;
    assert_eq!((run.state, run.error.as_deref()), (RunState::Failed, Some("no potions left")));
}

#[tokio::test]
async fn packets_are_sent_only_by_macros_that_show_it() {
    let setup = setup();
    let run = setup.run(script("local p = packets p['se' .. 'nd']('say hello')")).await;
    assert_eq!(run.state, RunState::Failed);
    assert!(run.error.unwrap().contains("seen to use 'packets'"));
    assert!(setup.game.called("packets.inject").is_empty());

    assert_eq!(setup.run(script("packets.send('$TpSaved')")).await.state, RunState::Finished);
    assert_eq!(setup.game.called("packets.inject"), vec![json!({ "direction": "sent", "text": "$TpSaved" })]);
    assert_eq!(Permission::ALL.len(), 3);
}

#[tokio::test]
async fn a_run_that_takes_over_holds_the_bot_until_it_ends() {
    let setup = setup();
    let (run_id, mut done) = setup.engine.start(&setup.dyn_host, "c", config("m", script("wait(0.3)")), Vec::new(), "test").unwrap();
    assert_eq!(*setup.host.holds.lock().unwrap(), vec![run_id.clone()]);
    let other = setup.engine.start(&setup.dyn_host, "c", config("n", script("wait(1)")), Vec::new(), "test");
    assert!(other.unwrap_err().to_string().contains("moves a character"));
    setup.engine.start(&setup.dyn_host, "c", config("a", alongside(script("bot.pause() wait(0.1)"))), Vec::new(), "test").unwrap();

    done.wait_for(|done| *done).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(setup.host.holds.lock().unwrap().is_empty(), "{:?}", setup.host.holds.lock().unwrap());
}

#[tokio::test]
async fn a_stopped_run_lets_go_of_the_bot() {
    let setup = setup();
    let (run_id, mut done) =
        setup.engine.start(&setup.dyn_host, "c", config("m", script("while true do wait(0.05) end")), Vec::new(), "test").unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(setup.engine.stop("c", None), 1);
    done.wait_for(|done| *done).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(setup.find(&run_id).state, RunState::Stopped);
    assert!(setup.host.holds.lock().unwrap().is_empty());
}

#[tokio::test]
async fn steps_run_and_tell_where_they_are() {
    let setup = setup();
    let steps = vec![
        Step::WalkTo { x: 11, y: 12 },
        Step::If {
            checks: vec![Check::MonstersAround { radius: 5, monsters: Vec::new(), cmp: Cmp::AtLeast, value: 1 }],
            any: false,
            then: vec![Step::KillMonsters { radius: 5, monsters: Vec::new(), timeout_seconds: 10 }],
            otherwise: vec![Step::Stop],
        },
        Step::UseItem { item: GameRef { vnum: 1012, name: "Healing Potion".into(), icon: 0 } },
        Step::Bot { action: BotAction::Start },
        Step::Log { text: "done".into() },
    ];
    let run = setup.run(MacroConfig::of_steps(steps)).await;
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    assert_eq!(run.steps, vec![7]);
    // Taking the bot over started it; the step that starts it found it running.
    assert!(*setup.host.bot_starts.lock().unwrap() >= 1);
    assert_eq!(setup.game.world.lock().unwrap().monsters.len(), 1);
}

#[tokio::test]
async fn waiting_for_packets_captures_them_meanwhile() {
    let setup = setup();
    let (run_id, mut done) = setup
        .engine
        .start(
            &setup.dyn_host,
            "c",
            config("m", script("local text, words = packets.wait_for('dlg', { timeout = 5 }) assert(words[2] == '1') print(text)")),
            Vec::new(),
            "test",
        )
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(*setup.host.capturing.lock().unwrap());
    let packet =
        |text: &str| Packet { seq: 1, time: 0, direction: PacketDirection::Received, text: text.into(), blocked: false, injected: false };
    setup.engine.packets("c", &[packet("dlgx 0"), packet("dlg 1 2")]);
    done.wait_for(|done| *done).await.unwrap();
    let run = setup.find(&run_id);
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    assert!(setup.logs().contains(&(LogLevel::Info, "dlg 1 2".into())));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!*setup.host.capturing.lock().unwrap());
}

#[tokio::test]
async fn armed_triggers_fire() {
    let setup = setup();
    let condition = Trigger::Condition { checks: vec![Check::PlayerHp { cmp: Cmp::Below, value: 90 }], any: false, cooldown_seconds: 60 };
    let never = Trigger::Condition { checks: vec![Check::PlayerHp { cmp: Cmp::Above, value: 90 }], any: false, cooldown_seconds: 0 };
    let low = config("low", MacroConfig { trigger: condition, ..alongside(script("print('low hp')")) });
    let high = config("high", MacroConfig { trigger: never, ..alongside(script("print('high hp')")) });
    // A macro without a trigger has nothing to arm.
    assert!(setup.engine.arm(&setup.dyn_host, "c", "hand", Some(config("hand", script("print('by hand')"))), Vec::new()).is_err());
    setup.engine.arm(&setup.dyn_host, "c", "low", Some(low), Vec::new()).unwrap();
    setup.engine.arm(&setup.dyn_host, "c", "high", Some(high), Vec::new()).unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    setup.engine.arm(&setup.dyn_host, "c", "low", None, Vec::new()).unwrap();
    setup.engine.arm(&setup.dyn_host, "c", "high", None, Vec::new()).unwrap();
    assert!(setup.engine.client("c").state.lock().unwrap().triggers.is_none());
    let texts: HashSet<String> = setup.logs().into_iter().map(|(_, text)| text).collect();
    assert!(texts.contains("low hp"), "{texts:?}");
    assert!(!texts.contains("high hp") && !texts.contains("by hand"), "{texts:?}");
    // The cooldown keeps it from running again right away.
    let runs = setup.engine.client("c").state.lock().unwrap().runs.iter().filter(|run| run.info.macro_id == "low").count();
    assert_eq!(runs, 1);
}

fn received(text: &str, blocked: bool) -> Packet {
    Packet { seq: 1, time: 0, direction: PacketDirection::Received, text: text.into(), blocked, injected: false }
}

/// The packets the macro had the game send or handle, in order.
fn injected(game: &FakeGame) -> Vec<(String, String)> {
    game.called("packets.inject")
        .iter()
        .map(|params| (params["direction"].as_str().unwrap().to_owned(), params["text"].as_str().unwrap().to_owned()))
        .collect()
}

/// While a run skips dialogs, `npc_req` is dropped: those the game files can answer are
/// answered in the game's place, the others are handed to the game after all.
#[tokio::test]
async fn skipped_dialogs_are_answered_or_shown() {
    let setup = setup();
    let body =
        script("dialogs.skip() assert(dialogs.is_skipping()) wait(0.6) dialogs.skip(false) assert(not dialogs.is_skipping()) wait(0.3)");
    let (run_id, mut done) = setup.engine.start(&setup.dyn_host, "c", config("m", body), Vec::new(), "test").unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    let npc_req = PacketRule { direction: PacketDirection::Received, header: "npc_req".into() };
    assert_eq!(*setup.host.blocked.lock().unwrap(), vec![npc_req]);
    setup.engine.packets(
        "c",
        &[
            received("npc_req 1 7 3318", true),
            received("npc_req 2 900 1", true),
            // Not dropped (the rule was not there yet): the game shows it itself.
            received("npc_req 1 7 3318", false),
        ],
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(injected(&setup.game), vec![("sent".into(), "n_run 6 0 1 7".into()), ("received".into(), "npc_req 2 900 1".into())]);
    done.wait_for(|done| *done).await.unwrap();
    assert_eq!(setup.find(&run_id).state, RunState::Finished);
    assert!(setup.host.blocked.lock().unwrap().is_empty(), "turning it off lets the dialogs through again");
    let logs = setup.logs();
    let logged = |line: &str| logs.iter().any(|(_, text)| text.starts_with(line));
    for line in [
        "Skipping NPC dialogs",
        "Dropped 'npc_req 1 7 3318' before the game showed it",
        "Dialog 3318: the game files answer 'n_run 6 0'",
        "Sent 'n_run 6 0 1 7' to the server",
        "Within 1.5 s after 'n_run 6 0 1 7':\n<< npc_req 2 900 1 [dropped]",
        "Dialog 1: the game files give it no single answer",
        "Handed 'npc_req 2 900 1' to the game",
        "'npc_req 1 7 3318' reached the game: the DLL did not drop it",
        "Stopped skipping NPC dialogs",
    ] {
        assert!(logged(line), "no '{line}' in {logs:#?}");
    }

    // A macro that ends while it skips lets the dialogs through again.
    let run = setup.run(MacroConfig::of_steps(vec![Step::SkipDialogs { skip: true }, Step::Wait { ms: 100, max_ms: None }])).await;
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(setup.host.blocked.lock().unwrap().is_empty(), "the end of the run lets the dialogs through again");

    // A macro that does not show it sends packets may not skip dialogs.
    let run = setup.run(script("local f = dialogs['sk' .. 'ip'] f()")).await;
    assert_eq!(run.state, RunState::Failed);
}

/// Entering waits for the window of the time-space and enters; the offer to start, which
/// comes later (on the portal out of the first room), is answered without showing; the
/// reward is taken and the time-space left.
#[tokio::test]
async fn a_time_space_is_entered_started_and_left() {
    let setup = setup();
    let source = r#"
        assert(timespace.enter({ stone = { x = 12, y = 14 }, timeout = 5 }))
        assert(map.id() == 3)
        print('inside')
        assert(timespace.start(5))
        assert(timespace.start(), "started already")
        assert(timespace.reward())
        assert(timespace.leave(5))
        assert(map.id() == 1)
    "#;
    let (run_id, mut done) = setup.engine.start(&setup.dyn_host, "c", config("m", script(source)), Vec::new(), "test").unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(setup.game.world.lock().unwrap().player.position, Position { x: 12, y: 14 }, "walked onto the stone");
    setup.engine.packets("c", &[received("rbr 0.0.0 4 15 1.99 0 2023.1 -1.0 1148.Title1 0 0 Time-Space Tutorial", false)]);
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(setup.logs().iter().any(|(_, text)| text == "inside"), "entering does not wait for the offer: {:?}", setup.logs());
    let dlgi = PacketRule { direction: PacketDirection::Received, header: "dlgi".into() };
    assert_eq!(*setup.host.blocked.lock().unwrap(), vec![dlgi], "the offer is dropped before the game shows it");
    setup.engine.packets("c", &[received("dlgi #guri^4 #guri^5 1", true), received("dlgi #rstart^1 rstart 92 0 0", true)]);
    // The reward waits for the score.
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!injected(&setup.game).iter().any(|(_, text)| text == "rsel"), "no reward before the score");
    setup.engine.packets("c", &[received("score 1 2 3", false)]);
    tokio::time::timeout(Duration::from_secs(10), done.wait_for(|done| *done)).await.unwrap().unwrap();
    let run = setup.find(&run_id);
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    assert_eq!(
        injected(&setup.game),
        vec![
            ("sent".into(), "wreq 1".into()),
            // Not an offer to start: shown after all.
            ("received".into(), "dlgi #guri^4 #guri^5 1".into()),
            ("sent".into(), "#rstart^1".into()),
            ("sent".into(), "rsel".into()),
            ("sent".into(), "escape".into()),
        ]
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(setup.host.blocked.lock().unwrap().is_empty(), "once started, dialogs show again");

    // Without its window, nothing is entered.
    let run = setup.run(script("assert(not timespace.enter({ timeout = 0.3 }))")).await;
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
}

/// A portal that does not take the character at once is walked off and onto again.
#[tokio::test]
async fn a_portal_is_stepped_on_again() {
    let setup = setup();
    let run = setup.run(script("assert(map.use_portal({ x = 60, y = 60 })) assert(map.id() == 4)")).await;
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    let walks: Vec<(u64, u64)> =
        setup.game.called("player.walk").iter().map(|cell| (cell["x"].as_u64().unwrap(), cell["y"].as_u64().unwrap())).collect();
    assert_eq!(walks, vec![(60, 60), (61, 60), (60, 60)]);
}

/// A fight is over only once the area stayed clear a while: monsters that come late are
/// fought too.
#[tokio::test]
async fn a_fight_waits_for_late_monsters() {
    let setup = setup();
    let started = std::time::Instant::now();
    let (run_id, mut done) =
        setup.engine.start(&setup.dyn_host, "c", config("m", script("assert(bot.fight({ clear = 0.4 }))")), Vec::new(), "test").unwrap();
    tokio::time::sleep(Duration::from_millis(250)).await;
    *setup.host.busy.lock().unwrap() = true;
    tokio::time::sleep(Duration::from_millis(300)).await;
    *setup.host.busy.lock().unwrap() = false;
    tokio::time::timeout(Duration::from_secs(5), done.wait_for(|done| *done)).await.unwrap().unwrap();
    assert_eq!(setup.find(&run_id).state, RunState::Finished, "{:?}", setup.find(&run_id).error);
    let took = started.elapsed();
    assert!(took >= Duration::from_millis(900), "fought the late monsters, then waited to be clear again: {took:?}");
}

/// Arriving on a map waits for the map, then for its first monsters, up to a point.
#[tokio::test]
async fn a_map_is_arrived_on_once_its_monsters_came() {
    let setup = setup();
    setup.game.world.lock().unwrap().monsters.clear();
    let started = std::time::Instant::now();
    let source = "assert(map.arrive({ id = 2, timeout = 3, spawn = 3 })) assert(not map.arrive({ id = 9, timeout = 0.2 }))";
    let (run_id, mut done) = setup.engine.start(&setup.dyn_host, "c", config("m", script(source)), Vec::new(), "test").unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    setup.game.world.lock().unwrap().map.id = 2;
    tokio::time::sleep(Duration::from_millis(300)).await;
    setup.game.world.lock().unwrap().monsters.push(monster(7, 333, 12, 10));
    tokio::time::timeout(Duration::from_secs(5), done.wait_for(|done| *done)).await.unwrap().unwrap();
    assert_eq!(setup.find(&run_id).state, RunState::Finished, "{:?}", setup.find(&run_id).error);
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(700) && took < Duration::from_millis(2000),
        "waited for the map and its monsters, not the whole spawn time: {took:?}"
    );

    // Without monsters, it waits the spawn time, then goes on.
    setup.game.world.lock().unwrap().monsters.clear();
    let started = std::time::Instant::now();
    let run = setup.run(script("assert(map.arrive({ spawn = 0.3 }))")).await;
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    assert!(started.elapsed() >= Duration::from_millis(300));
}

/// A wait between two times takes a time between them, not always the same.
#[tokio::test]
async fn waits_can_be_random() {
    let picks: Vec<f64> = (0..50).map(|_| super::api::between(1.0, 2.0)).collect();
    assert!(picks.iter().all(|pick| (1.0..=2.0).contains(pick)), "{picks:?}");
    assert!(picks.iter().any(|pick| (pick - picks[0]).abs() > 0.01), "not all the same: {picks:?}");
    assert!((2.0..=3.0).contains(&super::api::between(3.0, 2.0)), "either way round");

    let started = std::time::Instant::now();
    let run = setup().run(script("wait(0.2, 0.4)")).await;
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    let took = started.elapsed();
    assert!(took >= Duration::from_millis(200) && took < Duration::from_millis(1000), "{took:?}");
}

/// The last portal of a time-space leads nowhere: the server sends the score, which counts
/// as getting through, and the reward is then taken without waiting for it again.
#[tokio::test]
async fn the_last_portal_ends_the_time_space() {
    let setup = setup();
    let source =
        "assert(map.use_portal({ x = 70, y = 70 })) assert(map.id() == 1) assert(timespace.reward(0)) assert(not timespace.reward(0.2))";
    let (run_id, mut done) = setup.engine.start(&setup.dyn_host, "c", config("m", script(source)), Vec::new(), "test").unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    setup.engine.packets("c", &[received("score 1 0 0 0 0 0 0 0 0 0 0", false)]);
    tokio::time::timeout(Duration::from_secs(10), done.wait_for(|done| *done)).await.unwrap().unwrap();
    let run = setup.find(&run_id);
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    assert_eq!(injected(&setup.game), vec![("sent".into(), "rsel".into())], "the reward of the one score, once");
    assert!(
        setup.logs().iter().any(|(_, text)| text.starts_with("The time-space ended here: the server sent 'score 1 0")),
        "{:?}",
        setup.logs()
    );
}

/// The levers lying around are clicked one after the other (`get`), and the character
/// stands still while the game fills each one's bar; a lever whose bar was cancelled is
/// tried again, a bar the game does not finish is finished as the game does, and pulled
/// levers are left alone.
#[tokio::test]
async fn levers_are_pulled() {
    let setup = setup();
    let me = {
        let mut world = setup.game.world.lock().unwrap();
        world.items = vec![
            ground_item(50, 1000, 20, 10),
            ground_item(51, 1045, 11, 10),
            ground_item(52, 1053, 15, 10),
            ground_item(53, 2000, 12, 10),
        ];
        world.player.id
    };
    // The server answers each click with a bar. The game fills the bar of lever 52 and
    // sends its command; it cancels the first bar of lever 50 and does not fill the second.
    let server = {
        let (engine, game) = (setup.engine.clone(), setup.game.clone());
        tokio::spawn(async move {
            let sent = |text: String| Packet { direction: PacketDirection::Sent, ..received(&text, false) };
            let mut answered = 0;
            loop {
                tokio::time::sleep(Duration::from_millis(20)).await;
                let clicks: Vec<u32> = injected(&game)
                    .into_iter()
                    .filter_map(|(_, text)| text.strip_prefix(&format!("get 1 {me} ")).map(|lever| lever.parse().unwrap()))
                    .collect();
                for (at, &lever) in clicks.iter().enumerate().skip(answered) {
                    engine.packets("c", &[received(&format!("delay 300 1 #git^{lever}"), false)]);
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    match (lever, clicks[..at].contains(&lever)) {
                        (50, false) => engine.packets("c", &[sent(format!("guri 5 1 {me} -1 1"))]),
                        (50, true) => {}
                        _ => {
                            engine.packets("c", &[sent(format!("guri 5 1 {me} 50 1"))]);
                            tokio::time::sleep(Duration::from_millis(150)).await;
                            game.world.lock().unwrap().pull(lever);
                            engine.packets("c", &[sent(format!("guri 5 1 {me} 100 1")), sent(format!("#git^{lever}"))]);
                        }
                    }
                }
                answered = clicks.len();
            }
        })
    };
    let run = setup.run(script("assert(timespace.pull_levers() == 2) assert(timespace.pull_levers() == 0)")).await;
    server.abort();
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    let sent: Vec<String> = injected(&setup.game).into_iter().map(|(direction, text)| format!("{direction} {text}")).collect();
    let expected =
        [format!("get 1 {me} 52"), format!("get 1 {me} 50"), format!("get 1 {me} 50"), format!("guri 5 1 {me} 100 1"), "#git^50".into()];
    assert_eq!(sent, expected.map(|text| format!("sent {text}")), "the nearest first; the cancelled one again");
    assert!(setup.game.called("player.pickUp").is_empty(), "the game's pick-up does nothing when NosVibeBOT calls it");
    let logs = setup.logs();
    for line in [
        format!(
            "Lever 52: sent 'get 1 {me} 52'; the server answered 'delay 300 1 #git^52', standing still for 0.3 s while the game fills the bar"
        ),
        "Lever 52: pulled, the game sent '#git^52'".into(),
        format!("Lever 50: the game cancelled the bar ('guri 5 1 {me} -1 1'): the character moved or was busy"),
        format!(
            "Lever 50: the game did not finish the bar within 2.3 s (it sent nothing of it), so NosVibeBOT did as the game does: sent 'guri 5 1 {me} 100 1' and '#git^50'"
        ),
    ] {
        assert!(logs.iter().any(|(_, text)| *text == line), "no '{line}' in {logs:#?}");
    }

    // It sends packets, so a macro not seen to do it may not.
    let run = setup.run(script("local t = timespace t['pull_' .. 'levers']()")).await;
    assert_eq!(run.state, RunState::Failed);
}

fn member(character: &str, client_id: &str) -> MacroMember {
    MacroMember { character: character.into(), client_id: client_id.into() }
}

fn party(tank: Program, healer: Program) -> MacroConfig {
    MacroConfig { characters: vec![MacroCharacter::new("Tank", tank), MacroCharacter::new("Healer", healer)], ..MacroConfig::default() }
}

/// A macro of several characters plays each with its own character at the same time, holds
/// the bots of all of them, and has them meet where they sync.
#[tokio::test]
async fn characters_play_at_the_same_time_and_meet() {
    let setup = setup();
    let potion = GameRef { vnum: 1012, name: String::new(), icon: 0 };
    let tank = vec![Step::Sync { name: "go".into() }, Step::Wait { ms: 300, max_ms: None }, Step::Log { text: "tank done".into() }];
    let healer = vec![
        Step::Wait { ms: 200, max_ms: None },
        Step::UseItem { item: potion },
        Step::Sync { name: "go".into() },
        Step::Wait { ms: 300, max_ms: None },
    ];
    let members = vec![member("tank", "c"), member("healer", "d")];
    let body = party(Program::Steps { steps: tank }, Program::Steps { steps: healer });
    let (run_id, mut done) = setup.engine.start(&setup.dyn_host, "c", config("p", body), members.clone(), "test").unwrap();
    let held = setup.host.holds.lock().unwrap().clone();
    assert_eq!(held, vec![run_id.clone(), run_id.clone()], "both bots are held");
    let started = std::time::Instant::now();
    done.wait_for(|done| *done).await.unwrap();
    let run = setup.find(&run_id);
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    assert_eq!(run.members, members);
    assert_eq!(run.steps, vec![3, 4]);
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(480) && took < Duration::from_millis(800),
        "the tank waited for the healer, then both waited together: {took:?}"
    );
    assert_eq!(setup.game.world.lock().unwrap().bags[0].items[0].quantity, 4);
    assert!(setup.logs().contains(&(LogLevel::Info, "[Tank] tank done".into())), "{:?}", setup.logs());

    // A character waiting for one that ends without coming goes on.
    let never = vec![Step::If {
        checks: vec![Check::Dead { not: false }],
        any: false,
        then: vec![Step::Sync { name: "x".into() }],
        otherwise: vec![],
    }];
    let waits = vec![Step::Sync { name: "x".into() }];
    let run = setup.run_with(party(Program::Steps { steps: waits }, Program::Steps { steps: never }), members.clone()).await;
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);

    let source = r#"
        assert(party.tank.character == "tank" and party.member("healer").client_id == "d")
        assert(#party.all() == 2 and party.healer.player.hp() == 80)
        local order = {}
        together(function() wait(0.2) table.insert(order, "slow") end, function() table.insert(order, "fast") end)
        assert(order[1] == "fast" and order[2] == "slow")
        local ok = pcall(party.member, "mage")
        assert(not ok)
    "#;
    let body = party(Program::Script { source: source.into() }, Program::Steps { steps: Vec::new() });
    let run = setup.run_with(body, members.clone()).await;
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);

    // An error tells whose it is, and ends the others.
    let body = party(
        Program::Script { source: "while true do wait(0.05) end".into() },
        Program::Script { source: "wait(0.1)\nfail('out of mana')".into() },
    );
    let run = setup.run_with(body, members.clone()).await;
    assert_eq!((run.state, run.error.as_deref(), run.character), (RunState::Failed, Some("[Healer] out of mana"), Some(1)));

    // Every character needs a character to play it, each a different one.
    let empty = || party(Program::Steps { steps: Vec::new() }, Program::Steps { steps: Vec::new() });
    let missing = setup.engine.start(&setup.dyn_host, "c", config("p", empty()), vec![member("tank", "c")], "test");
    assert!(missing.unwrap_err().to_string().contains("Healer"));
    let twice = setup.engine.start(&setup.dyn_host, "c", config("p", empty()), vec![member("tank", "c"), member("healer", "c")], "test");
    assert!(twice.unwrap_err().to_string().contains("two characters"));
    // A macro of one character is played by the client it is started on.
    assert_eq!(setup.run(script("assert(party.character.player.name() == 'Hero' and #party.all() == 1)")).await.state, RunState::Finished);
}

/// One function of `together` waiting does not let another compute for as long as it likes.
#[tokio::test]
async fn a_wait_beside_a_busy_loop_does_not_hide_it() {
    let setup = setup();
    let run = setup.run(script("together(function() wait(60) end, function() while true do end end)")).await;
    assert_eq!(run.state, RunState::Failed);
    assert!(run.error.unwrap().contains("without waiting"));
}

/// A time no clock can count is the longest wait there is, not the end of the engine.
#[tokio::test]
async fn a_wait_too_long_to_count_still_ends_when_stopped() {
    let setup = setup();
    let source = "wait_until(function() return false end, 1e300) wait(1e300)";
    let (run_id, mut done) = setup.engine.start(&setup.dyn_host, "c", config("m", script(source)), Vec::new(), "test").unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(setup.find(&run_id).state, RunState::Running);
    assert_eq!(setup.engine.stop("c", Some(&run_id)), 1);
    done.wait_for(|done| *done).await.unwrap();
    assert_eq!(setup.find(&run_id).state, RunState::Stopped);
}

/// However much a macro prints, a line of its log stays short.
#[tokio::test]
async fn long_lines_of_log_are_cut() {
    let setup = setup();
    let run = setup.run(script("print(string.rep('é', 1000000))")).await;
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    let longest = setup.logs().iter().map(|(_, text)| text.len()).max().unwrap();
    assert!(longest < MAX_LOG_BYTES + 64, "{longest}");
    assert!(setup.logs().iter().any(|(_, text)| text.ends_with("more bytes left out)")));
}

/// Items are picked up as a click on them does: next to them, with `get`. The game's own
/// pick-up does nothing when NosVibeBOT calls it.
#[tokio::test]
async fn items_are_picked_up() {
    let setup = setup();
    setup.game.world.lock().unwrap().items =
        vec![ground_item(60, 2000, 13, 10), ground_item(61, 2001, 16, 12), ground_item(62, 2002, 90, 90)];
    let run =
        setup.run(script("assert(pick_up_all({ radius = 10 }) == 2) assert(not player.pick_up(999)) assert(player.pick_up(62))")).await;
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    assert!(setup.game.world.lock().unwrap().items.is_empty());
    assert_eq!(injected(&setup.game), ["get 1 7 60", "get 1 7 61", "get 1 7 62"].map(|text| ("sent".to_owned(), text.to_owned())));
    assert!(setup.game.called("player.pickUp").is_empty());

    // Out of time, nothing more is walked to or asked for.
    setup.game.world.lock().unwrap().items = vec![ground_item(63, 2000, 13, 10)];
    let run = setup.run(script("assert(pick_up_all({ radius = 200, timeout = 0 }) == 0)")).await;
    assert_eq!(run.state, RunState::Finished, "{:?}", run.error);
    assert_eq!(injected(&setup.game).len(), 3);
}

/// A macro that is deleted stops running.
#[tokio::test]
async fn a_forgotten_macro_stops() {
    let setup = setup();
    let (gone, mut done) =
        setup.engine.start(&setup.dyn_host, "c", config("gone", alongside(script("wait(30)"))), Vec::new(), "test").unwrap();
    let (kept, _) = setup.engine.start(&setup.dyn_host, "c", config("kept", alongside(script("wait(0.4)"))), Vec::new(), "test").unwrap();
    setup.engine.forget(&["gone".to_owned()]);
    done.wait_for(|done| *done).await.unwrap();
    assert_eq!(setup.find(&gone).state, RunState::Stopped);
    assert_eq!(setup.find(&kept).state, RunState::Running);
}

/// Each character of a party waits for the packets of its own client, and the run's log
/// tells of all of them.
#[tokio::test]
async fn characters_of_a_party_hear_their_own_packets() {
    let setup = setup();
    let healer = "local text = packets.wait_for('dlg', { timeout = 2 }) print('heard', text)";
    let body = party(Program::Script { source: "wait(0.1)".into() }, Program::Script { source: healer.into() });
    let (run_id, mut done) =
        setup.engine.start(&setup.dyn_host, "c", config("p", body), vec![member("tank", "c"), member("healer", "d")], "test").unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    // The tank's packet is not the healer's.
    setup.engine.packets("c", &[received("dlg of the tank", false)]);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(setup.find(&run_id).state, RunState::Running);
    setup.engine.packets("d", &[received("dlg of the healer", false)]);
    done.wait_for(|done| *done).await.unwrap();
    assert_eq!(setup.find(&run_id).state, RunState::Finished);
    assert!(setup.logs().contains(&(LogLevel::Info, "[Healer] heard dlg of the healer".into())), "{:?}", setup.logs());
}

/// The condition of an armed macro of several characters can be about any of them.
#[tokio::test]
async fn a_trigger_checks_the_characters_of_a_party() {
    let setup = setup();
    let hurt = Check::Of { character: "Healer".into(), check: Box::new(Check::PlayerHp { cmp: Cmp::Below, value: 90 }) };
    let trigger = Trigger::Condition { checks: vec![hurt], any: false, cooldown_seconds: 60 };
    let mut body = party(Program::Script { source: "print('healing')".into() }, Program::Steps { steps: Vec::new() });
    body.trigger = trigger;
    for character in &mut body.characters {
        character.bot.route = true;
    }
    let members = vec![member("tank", "c"), member("healer", "d")];
    setup.engine.arm(&setup.dyn_host, "c", "p", Some(config("p", body)), members).unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    setup.engine.arm(&setup.dyn_host, "c", "p", None, Vec::new()).unwrap();
    assert!(setup.logs().contains(&(LogLevel::Info, "[Tank] healing".into())), "{:?}", setup.logs());
}

/// A point of a route names a macro by its id. The character need not have it at hand: the
/// player's configs have it.
#[tokio::test]
async fn a_route_point_runs_a_macro_of_the_library() {
    let setup = setup();
    setup.host.stored.lock().unwrap().push(config("stored", alongside(script("print('from the library')"))));
    let (_, mut done) = setup.engine.start_by_id(&setup.dyn_host, "c", "stored", "route point").unwrap();
    tokio::time::timeout(Duration::from_secs(20), done.wait_for(|done| *done)).await.expect("the macro did not end").unwrap();
    assert!(setup.logs().iter().any(|(_, text)| text == "from the library"), "{:?}", setup.logs());

    // The one the character has at hand is the one that runs, if both are there.
    setup.host.macros.lock().unwrap().push(config("stored", alongside(script("print('at hand')"))));
    let (_, mut done) = setup.engine.start_by_id(&setup.dyn_host, "c", "stored", "route point").unwrap();
    tokio::time::timeout(Duration::from_secs(20), done.wait_for(|done| *done)).await.expect("the macro did not end").unwrap();
    assert!(setup.logs().iter().any(|(_, text)| text == "at hand"), "{:?}", setup.logs());

    // A macro that was deleted is said to be gone, and one for a party cannot run from a route.
    let gone = setup.engine.start_by_id(&setup.dyn_host, "c", "deleted", "route point").unwrap_err();
    assert!(gone.to_string().contains("no longer among the player's configs"), "{gone}");
    let both = Program::Steps { steps: Vec::new() };
    setup.host.stored.lock().unwrap().push(config("party", party(both.clone(), both)));
    assert!(setup.engine.start_by_id(&setup.dyn_host, "c", "party", "route point").is_err());
}

/// An armed macro is the config as the player last left it: an edit reaches it without
/// arming it again, and deleting the config disarms it.
#[tokio::test]
async fn an_armed_macro_follows_its_config_and_goes_with_it() {
    let setup = setup();
    let trigger = || Trigger::Condition { checks: vec![Check::PlayerHp { cmp: Cmp::Below, value: 90 }], any: false, cooldown_seconds: 60 };
    let old = config("low", MacroConfig { trigger: trigger(), ..alongside(script("print('as it was armed')")) });
    let new = config("low", MacroConfig { trigger: trigger(), ..alongside(script("print('as it was edited')")) });
    setup.engine.arm(&setup.dyn_host, "c", "low", Some(old), Vec::new()).unwrap();
    setup.engine.update(&[new, config("another", script("print('not armed')"))]);
    tokio::time::sleep(Duration::from_millis(1500)).await;

    let texts: HashSet<String> = setup.logs().into_iter().map(|(_, text)| text).collect();
    assert!(texts.contains("as it was edited"), "{texts:?}");
    assert!(!texts.contains("as it was armed") && !texts.contains("not armed"), "{texts:?}");
    assert_eq!(setup.engine.describe("c").armed.len(), 1);

    setup.engine.forget(&["low".to_owned()]);
    assert!(setup.engine.describe("c").armed.is_empty());
}
