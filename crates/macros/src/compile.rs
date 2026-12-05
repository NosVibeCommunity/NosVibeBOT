//! Steps to Luau: what a macro made of cards runs as. Players never see it.

use std::fmt::Write;

use nosvibebot_configs::{
    bot::MonsterKind,
    macros::{BotAction, CLEAR_SECONDS, CastTarget, Check, Cmp, GameRef, MacroCharacter, PathPoint, SPAWN_SECONDS, Step, character_key},
};
use nosvibebot_game::{BagType, packets::PacketDirection};

/// The Luau a character of a macro runs.
pub fn source(character: &MacroCharacter) -> String {
    match character.program.script() {
        Some(source) => source.to_owned(),
        None => to_lua(character.program.steps()),
    }
}

/// The Luau of a macro made of steps. Every step is announced with `__step(n)` before it
/// runs, `n` counting the steps from 1 in the order of [`visit`], so that the UI
/// can show which one runs.
pub fn to_lua(steps: &[Step]) -> String {
    let mut out = String::from("-- Made from the steps of a macro.\n");
    let mut counter = 0;
    block(&mut out, steps, 0, &mut counter);
    out
}

fn block(out: &mut String, steps: &[Step], depth: usize, counter: &mut u32) {
    for step in steps {
        *counter += 1;
        let pad = "  ".repeat(depth);
        let _ = writeln!(out, "{pad}__step({counter})");
        statement(out, step, depth, counter);
    }
}

fn statement(out: &mut String, step: &Step, depth: usize, counter: &mut u32) {
    let pad = "  ".repeat(depth);
    let line = |out: &mut String, text: &str| {
        let _ = writeln!(out, "{pad}{text}");
    };
    match step {
        Step::WalkTo { x, y } => {
            line(out, &format!("if not player.walk_to({x}, {y}) then fail({}) end", text(&format!("Cannot walk to {x}, {y}"))))
        }
        Step::UsePortal { x, y } => line(
            out,
            &format!(
                "if not map.use_portal({{ x = {x}, y = {y} }}) then fail({}) end",
                text(&format!("The portal at {x}, {y} did not lead anywhere"))
            ),
        ),
        Step::WaitForMap { map_id, map_name, timeout_seconds } => {
            let what = if map_name.is_empty() { format!("map {map_id}") } else { format!("{map_name} (map {map_id})") };
            line(
                out,
                &format!(
                    "if not map.wait_for({map_id}{}) then fail({}) end",
                    timeout(*timeout_seconds),
                    text(&format!("Never got to {what}"))
                ),
            )
        }
        Step::Wait { ms, max_ms } => match max_ms {
            Some(max) if max > ms => line(out, &format!("wait({}, {})", seconds(*ms), seconds(*max))),
            _ => line(out, &format!("wait({})", seconds(*ms))),
        },
        Step::MapSteps { map_id, map_name, spawn_seconds, steps } => {
            let mut options = Vec::new();
            if let Some(id) = map_id {
                options.push(format!("id = {id}"));
            }
            if *spawn_seconds != SPAWN_SECONDS {
                options.push(format!("spawn = {spawn_seconds}"));
            }
            let options = if options.is_empty() { String::new() } else { format!("{{ {} }}", options.join(", ")) };
            let what = match (map_id, map_name.is_empty()) {
                (Some(id), true) => format!("map {id}"),
                (Some(id), false) => format!("{map_name} (map {id})"),
                (None, _) => "the map".to_owned(),
            };
            line(out, &format!("if not map.arrive({options}) then fail({}) end", text(&format!("Never got to {what}"))));
            line(out, "do");
            block(out, steps, depth + 1, counter);
            line(out, "end")
        }
        Step::UseItem { item } => line(
            out,
            &format!("if not inventory.use({}) then warn({}) end", vnum(item), text(&format!("Could not use {}", label(item, "the item")))),
        ),
        Step::CastSkill { skill, target, member } => {
            let target = match target {
                CastTarget::Character => "\"self\"".to_owned(),
                CastTarget::NearestEnemy => "nearest_enemy()".to_owned(),
                CastTarget::Member => format!("party.member({}).player.get()", text(&character_key(member))),
            };
            line(
                out,
                &format!(
                    "if not skills.cast({}, {target}) then warn({}) end",
                    vnum(skill),
                    text(&format!("Could not cast {}", label(skill, "the skill")))
                ),
            )
        }
        Step::KillMonsters { radius, monsters, timeout_seconds } => {
            let mut options = format!("radius = {radius}");
            if !monsters.is_empty() {
                let _ = write!(options, ", vnum = {}", monster_list(monsters));
            }
            if *timeout_seconds > 0 {
                let _ = write!(options, ", timeout = {timeout_seconds}");
            }
            line(out, &format!("kill_all({{ {options} }})"))
        }
        Step::PickUpItems { radius } => line(out, &format!("pick_up_all({{ radius = {radius} }})")),
        Step::WalkPath { points, .. } => {
            // Walked a part at a time: the cells up to a portal, then through the portal.
            let mut cells: Vec<String> = Vec::new();
            let flush = |out: &mut String, cells: &mut Vec<String>, to: Option<&PathPoint>| {
                if cells.is_empty() {
                    return;
                }
                let last = to.map_or_else(String::new, |cell| format!(" to {}, {}", cell.x, cell.y));
                let _ = writeln!(
                    out,
                    "{pad}if not player.walk_path({{ {} }}) then fail({}) end",
                    cells.join(", "),
                    text(&format!("Cannot walk the path{last}"))
                );
                cells.clear();
            };
            let mut previous: Option<&PathPoint> = None;
            for point in points {
                if point.portal {
                    flush(out, &mut cells, previous);
                    line(
                        out,
                        &format!(
                            "if not map.use_portal({{ x = {}, y = {} }}) then fail({}) end",
                            point.x,
                            point.y,
                            text(&format!("The portal at {}, {} did not lead anywhere", point.x, point.y))
                        ),
                    );
                } else {
                    cells.push(format!("{{ x = {}, y = {} }}", point.x, point.y));
                }
                previous = Some(point);
            }
            flush(out, &mut cells, previous);
        }
        Step::GoTo { character } => {
            let key = text(&character_key(character));
            line(out, "do");
            line(out, &format!("  local __them = party.member({key})"));
            line(out, "  if __them.map.id() ~= map.id() then");
            line(out, &format!("    warn({})", text(&format!("{character} is on another map"))));
            line(out, "  else");
            line(out, "    local __x, __y = __them.player.position()");
            line(
                out,
                &format!(
                    "    if not player.walk_to(__x, __y, {{ tolerance = 2 }}) then warn({}) end",
                    text(&format!("Cannot get to {character}"))
                ),
            );
            line(out, "  end");
            line(out, "end")
        }
        Step::Sync { name } => line(out, &format!("sync({})", text(name))),
        Step::BotHelp { help } => line(
            out,
            &format!("bot.help({{ items = {}, fight = {}, pick_up = {}, route = {} }})", help.items, help.fight, help.pick_up, help.route),
        ),
        Step::Fight { radius, timeout_seconds, clear_seconds } => {
            let mut options = Vec::new();
            if *radius > 0 {
                options.push(format!("radius = {radius}"));
            }
            if *timeout_seconds > 0 {
                options.push(format!("timeout = {timeout_seconds}"));
            }
            if *clear_seconds != CLEAR_SECONDS {
                options.push(format!("clear = {clear_seconds}"));
            }
            let options = if options.is_empty() { String::new() } else { format!("{{ {} }}", options.join(", ")) };
            line(out, &format!("if not bot.fight({options}) then warn(\"Still fighting when the time was up\") end"))
        }
        Step::TalkToNpc { npc } => {
            line(out, &format!("local npc = nearest_npc({{ vnum = {} }})", vnum(npc)));
            line(
                out,
                &format!(
                    "if not npc or not player.talk_to(npc) then fail({}) end",
                    text(&format!("Cannot talk to {}", label(npc, "the NPC")))
                ),
            )
        }
        Step::Rest { rest } => line(out, &format!("player.rest({rest})")),
        Step::Bot { action } => line(
            out,
            match action {
                BotAction::Start => "bot.start()",
                BotAction::Stop => "bot.stop()",
                BotAction::Standby | BotAction::Pause => "bot.standby()",
                BotAction::Route => "bot.follow_route()",
                BotAction::Resume => "bot.resume()",
            },
        ),
        Step::SendPacket { direction, text: packet } => {
            let function = match direction {
                PacketDirection::Sent => "packets.send",
                PacketDirection::Received => "packets.fake_receive",
            };
            line(out, &format!("{function}({})", text(packet)))
        }
        Step::WaitForPacket { direction, header, contains, timeout_seconds } => {
            let mut options = format!("direction = {}", text(direction_name(*direction)));
            if !contains.is_empty() {
                let _ = write!(options, ", contains = {}", text(contains));
            }
            if *timeout_seconds > 0 {
                let _ = write!(options, ", timeout = {timeout_seconds}");
            }
            line(
                out,
                &format!(
                    "if not packets.wait_for({}, {{ {options} }}) then fail({}) end",
                    text(header),
                    text(&format!("No '{header}' packet came"))
                ),
            )
        }
        Step::Log { text: message } => line(out, &format!("print({})", text(message))),
        Step::Notify { text: message } => line(out, &format!("notify({})", text(message))),
        Step::If { checks, any, then, otherwise } => {
            line(out, &format!("if {} then", condition(checks, *any)));
            block(out, then, depth + 1, counter);
            if !otherwise.is_empty() {
                line(out, "else");
                block(out, otherwise, depth + 1, counter);
            }
            line(out, "end")
        }
        Step::Repeat { times, steps } => {
            match times {
                0 => line(out, "while true do"),
                n => line(out, &format!("for _ = 1, {n} do")),
            }
            block(out, steps, depth + 1, counter);
            // A loop of steps that take no time must not keep the app busy.
            line(out, "  wait(0.1)");
            line(out, "end")
        }
        Step::While { checks, any, steps } => {
            line(out, &format!("while {} do", condition(checks, *any)));
            block(out, steps, depth + 1, counter);
            line(out, "  wait(0.1)");
            line(out, "end")
        }
        Step::WaitUntil { checks, any, timeout_seconds } => line(
            out,
            &format!(
                "if not wait_until(function() return {} end{}) then fail(\"Waited in vain\") end",
                condition(checks, *any),
                timeout(*timeout_seconds)
            ),
        ),
        Step::Stop => line(out, "stop()"),
        Step::SkipDialogs { skip } => line(out, &format!("dialogs.skip({skip})")),
        Step::EnterTimeSpace { stone, start, timeout_seconds } => {
            let mut options = Vec::new();
            if let Some(stone) = stone {
                options.push(format!("stone = {{ x = {}, y = {} }}", stone.x, stone.y));
            }
            if !start {
                options.push("start = false".into());
            }
            if *timeout_seconds > 0 {
                options.push(format!("timeout = {timeout_seconds}"));
            }
            let options = if options.is_empty() { String::new() } else { format!("{{ {} }}", options.join(", ")) };
            line(out, &format!("if not timespace.enter({options}) then fail(\"Could not enter the time-space\") end"))
        }
        Step::StartTimeSpace { timeout_seconds } => match timeout_seconds {
            0 => line(out, "timespace.start()"),
            seconds => line(out, &format!("if not timespace.start({seconds}) then fail(\"The time-space did not start\") end")),
        },
        Step::PullLevers { radius } => match radius {
            0 => line(out, "timespace.pull_levers()"),
            radius => line(out, &format!("timespace.pull_levers({{ radius = {radius} }})")),
        },
        Step::FinishTimeSpace { leave_only } => {
            if !leave_only {
                line(out, "if not timespace.reward() then fail(\"The time-space is not over: no score came\") end");
                // The server hands the reward over before the character is gone.
                line(out, "wait(2)");
            }
            line(out, "if not timespace.leave() then fail(\"Could not leave the time-space\") end")
        }
    }
}

/// What the table of a member of a party has: the API about one character.
pub const MEMBER_NAMES: [&str; 26] = [
    "player",
    "map",
    "skills",
    "inventory",
    "companions",
    "bot",
    "monsters",
    "nearest_monster",
    "count_monsters",
    "players",
    "nearest_player",
    "count_players",
    "npcs",
    "nearest_npc",
    "count_npcs",
    "ground_items",
    "nearest_ground_item",
    "count_ground_items",
    "enemies",
    "count_enemies",
    "nearest_enemy",
    "entity",
    "attack",
    "kill",
    "kill_all",
    "pick_up_all",
];

/// A Luau expression that holds when all (or `any`) of the checks hold; `true` for none.
pub fn condition(checks: &[Check], any: bool) -> String {
    if checks.is_empty() {
        return "true".into();
    }
    let parts: Vec<String> = checks.iter().map(check).collect();
    match parts.len() {
        1 => parts.into_iter().next().unwrap_or_default(),
        _ => parts.iter().map(|part| format!("({part})")).collect::<Vec<_>>().join(if any { " or " } else { " and " }),
    }
}

fn check(check: &Check) -> String {
    let compare = |value: &str, cmp: Cmp, number: u32| format!("{value} {} {number}", cmp.lua());
    let negated = |not: bool, expression: &str| if not { format!("not {expression}") } else { expression.to_owned() };
    match check {
        Check::PlayerHp { cmp, value } => compare("player.hp()", *cmp, *value),
        Check::PlayerMp { cmp, value } => compare("player.mp()", *cmp, *value),
        Check::PlayerLevel { cmp, value } => compare("player.level()", *cmp, *value),
        Check::Gold { cmp, value } => compare("player.gold()", *cmp, *value),
        Check::PetHp { cmp, value } => format!("compare(companions.hp(\"pet\"), \"{}\", {value})", cmp.lua()),
        Check::PartnerHp { cmp, value } => format!("compare(companions.hp(\"partner\"), \"{}\", {value})", cmp.lua()),
        Check::FreeSlots { bag, cmp, value } => compare(&format!("inventory.free_slots({})", text(bag_name(*bag))), *cmp, *value),
        Check::ItemCount { item, cmp, value } => compare(&format!("inventory.count({})", vnum(item)), *cmp, *value),
        Check::MonstersAround { radius, monsters, cmp, value } => {
            let kinds = if monsters.is_empty() { String::new() } else { format!(", vnum = {}", monster_list(monsters)) };
            compare(&format!("count_monsters({{ radius = {radius}{kinds} }})"), *cmp, *value)
        }
        Check::PlayersAround { radius, cmp, value } => compare(&format!("count_players({{ radius = {radius} }})"), *cmp, *value),
        Check::ItemsAround { radius, cmp, value } => compare(&format!("count_ground_items({{ radius = {radius} }})"), *cmp, *value),
        Check::OnMap { map_id, map_name, not } => {
            let name = if map_name.is_empty() { String::new() } else { format!(" {}", comment(map_name)) };
            format!("map.id() {} {map_id}{name}", if *not { "~=" } else { "==" })
        }
        Check::SkillReady { skill, not } => negated(*not, &format!("skills.is_ready({})", vnum(skill))),
        Check::BotRunning { not } => negated(*not, "bot.is_running()"),
        Check::Resting { not } => negated(*not, "player.is_resting()"),
        Check::Dead { not } => negated(*not, "player.is_dead()"),
        Check::Of { character, check: inner } => {
            // The names of the API become those of the other character inside.
            let names = MEMBER_NAMES.join(", ");
            let values = MEMBER_NAMES.iter().map(|name| format!("__m.{name}")).collect::<Vec<_>>().join(", ");
            format!(
                "(function() local __m = party.member({}); local {names} = {values}; return {} end)()",
                text(&character_key(character)),
                self::check(inner)
            )
        }
    }
}

fn monster_list(monsters: &[MonsterKind]) -> String {
    let entries: Vec<String> = monsters
        .iter()
        .map(|monster| match monster.name.is_empty() {
            true => monster.vnum.to_string(),
            false => format!("{} {}", monster.vnum, comment(&monster.name)),
        })
        .collect();
    format!("{{ {} }}", entries.join(", "))
}

/// A vnum, with what it is as a comment.
fn vnum(thing: &GameRef) -> String {
    match thing.name.is_empty() {
        true => thing.vnum.to_string(),
        false => format!("{} {}", thing.vnum, comment(&thing.name)),
    }
}

fn label(thing: &GameRef, otherwise: &str) -> String {
    match thing.name.is_empty() {
        true => otherwise.to_owned(),
        false => thing.name.clone(),
    }
}

/// An inline comment that nothing in `text` can end early: no two `]` of it are left next
/// to each other, nor one next to those that close the comment.
fn comment(text: &str) -> String {
    format!("--[[{}]]", text.replace(']', "] ").replace(['\n', '\r'], " "))
}

fn timeout(seconds: u32) -> String {
    match seconds {
        0 => String::new(),
        seconds => format!(", {seconds}"),
    }
}

fn seconds(ms: u32) -> String {
    let whole = ms / 1000;
    match ms % 1000 {
        0 => whole.to_string(),
        rest => format!("{whole}.{}", format!("{rest:03}").trim_end_matches('0')),
    }
}

fn direction_name(direction: PacketDirection) -> &'static str {
    match direction {
        PacketDirection::Sent => "sent",
        PacketDirection::Received => "received",
    }
}

pub fn bag_name(bag: BagType) -> &'static str {
    match bag {
        BagType::Equipment => "equipment",
        BagType::Main => "main",
        BagType::Etc => "etc",
        BagType::Specialists => "specialists",
        BagType::Costumes => "costumes",
    }
}

/// A Luau string literal.
pub fn text(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{{{:x}}}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use nosvibebot_configs::macros::{BotHelp, MacroConfig, Permission, Program};
    use nosvibebot_game::Position;

    use super::*;

    fn item(vnum: u32, name: &str) -> GameRef {
        GameRef { vnum, name: name.into(), icon: 0 }
    }

    /// Whatever a name says, it stays inside the comment it is written in.
    #[test]
    fn a_name_cannot_end_its_comment() {
        for name in ["]]", "]]]", "x]] os.exit() --[[", "]", "a]\n]b"] {
            let written = comment(name);
            let inside = &written["--[[".len()..written.len() - "]]".len()];
            assert!(!inside.contains("]]") && !inside.ends_with(']') && !inside.contains('\n'), "{written}");
        }
    }

    #[test]
    fn steps_become_numbered_lua() {
        let steps = vec![
            Step::WalkTo { x: 10, y: 20 },
            Step::If {
                checks: vec![
                    Check::PlayerHp { cmp: Cmp::Below, value: 30 },
                    Check::ItemCount { item: item(1012, "Potion"), cmp: Cmp::AtLeast, value: 1 },
                ],
                any: false,
                then: vec![Step::UseItem { item: item(1012, "Potion") }],
                otherwise: vec![Step::Wait { ms: 1500, max_ms: None }],
            },
            Step::Repeat { times: 3, steps: vec![Step::Log { text: "a \"quoted\"\nline".into() }] },
        ];
        let lua = to_lua(&steps);
        assert!(lua.contains("__step(1)\nif not player.walk_to(10, 20) then fail(\"Cannot walk to 10, 20\") end"), "{lua}");
        assert!(lua.contains("if (player.hp() < 30) and (inventory.count(1012 --[[Potion]]) >= 1) then"), "{lua}");
        assert!(lua.contains("  __step(3)\n  if not inventory.use(1012 --[[Potion]])"), "{lua}");
        assert!(lua.contains("else\n  __step(4)\n  wait(1.5)"), "{lua}");
        assert!(lua.contains("for _ = 1, 3 do\n  __step(6)\n  print(\"a \\\"quoted\\\"\\nline\")"), "{lua}");
    }

    #[test]
    fn a_comment_cannot_be_closed_by_a_name() {
        let check = Check::ItemCount { item: item(1, "x]]os.exit()"), cmp: Cmp::Above, value: 0 };
        assert_eq!(condition(&[check], false), "inventory.count(1 --[[x] ] os.exit()]]) > 0");
    }

    #[test]
    fn the_bot_fights_and_paths_are_walked() {
        let steps = vec![
            Step::WalkPath { map_id: None, map_name: String::new(), points: vec![PathPoint::cell(1, 2), PathPoint::cell(3, 4)] },
            Step::Fight { radius: 0, timeout_seconds: 0, clear_seconds: CLEAR_SECONDS },
            Step::Fight { radius: 6, timeout_seconds: 60, clear_seconds: 0 },
            Step::Bot { action: BotAction::Standby },
        ];
        let lua = to_lua(&steps);
        assert!(lua.contains("player.walk_path({ { x = 1, y = 2 }, { x = 3, y = 4 } })"), "{lua}");
        assert!(lua.contains("if not bot.fight() then"), "{lua}");
        assert!(lua.contains("bot.fight({ radius = 6, timeout = 60, clear = 0 })"), "{lua}");
        assert!(lua.contains("bot.standby()"), "{lua}");
    }

    #[test]
    fn maps_are_arrived_on_and_waits_are_random() {
        let room = |map_id, spawn_seconds| Step::MapSteps {
            map_id,
            map_name: if map_id.is_some() { "Mission Map".into() } else { String::new() },
            spawn_seconds,
            steps: vec![Step::Wait { ms: 1000, max_ms: Some(2500) }, Step::Wait { ms: 1000, max_ms: Some(500) }],
        };
        let lua = to_lua(&[room(Some(4100), SPAWN_SECONDS), room(None, 0)]);
        let first = "__step(1)\nif not map.arrive({ id = 4100 }) then fail(\"Never got to Mission Map (map 4100)\") end\ndo\n  __step(2)\n  wait(1, 2.5)\n  __step(3)\n  wait(1)\nend\n";
        assert!(lua.contains(first), "{lua}");
        assert!(lua.contains("__step(4)\nif not map.arrive({ spawn = 0 }) then fail(\"Never got to the map\") end"), "{lua}");

        // Older macros, without the newer fields, read with their defaults.
        let old: Vec<Step> = serde_json::from_str(
            r#"[{ "type": "fight", "radius": 25 }, { "type": "wait", "ms": 2000 }, { "type": "map_steps", "steps": [] }]"#,
        )
        .unwrap();
        assert_eq!(old[0], Step::Fight { radius: 25, timeout_seconds: 0, clear_seconds: CLEAR_SECONDS });
        assert_eq!(old[1], Step::Wait { ms: 2000, max_ms: None });
        assert_eq!(old[2], Step::MapSteps { map_id: None, map_name: String::new(), spawn_seconds: SPAWN_SECONDS, steps: Vec::new() });
    }

    #[test]
    fn time_spaces_are_entered_and_dialogs_skipped() {
        let steps = vec![
            Step::SkipDialogs { skip: true },
            Step::EnterTimeSpace { stone: Some(Position { x: 30, y: 41 }), start: true, timeout_seconds: 0 },
            Step::EnterTimeSpace { stone: None, start: false, timeout_seconds: 20 },
            Step::StartTimeSpace { timeout_seconds: 0 },
            Step::StartTimeSpace { timeout_seconds: 5 },
            Step::PullLevers { radius: 0 },
            Step::PullLevers { radius: 12 },
            Step::FinishTimeSpace { leave_only: false },
            Step::FinishTimeSpace { leave_only: true },
        ];
        let lua = to_lua(&steps);
        assert!(lua.contains("dialogs.skip(true)"), "{lua}");
        assert!(
            lua.contains("if not timespace.enter({ stone = { x = 30, y = 41 } }) then fail(\"Could not enter the time-space\") end"),
            "{lua}"
        );
        assert!(lua.contains("timespace.enter({ start = false, timeout = 20 })"), "{lua}");
        assert!(lua.contains("__step(4)\ntimespace.start()\n"), "{lua}");
        assert!(lua.contains("if not timespace.start(5) then fail(\"The time-space did not start\") end"), "{lua}");
        assert!(lua.contains("timespace.pull_levers()\n") && lua.contains("timespace.pull_levers({ radius = 12 })"), "{lua}");
        assert!(lua.contains("__step(8)\nif not timespace.reward() then fail(\"The time-space is not over: no score came\") end\nwait(2)\nif not timespace.leave() then"), "{lua}");
        assert!(lua.contains("__step(9)\nif not timespace.leave() then"), "{lua}");

        // They send packets of their own.
        let permissions = |step: Step| MacroConfig::of_steps(vec![step]).permissions();
        assert_eq!(permissions(Step::SkipDialogs { skip: true }), vec![Permission::Packets]);
        assert_eq!(permissions(Step::FinishTimeSpace { leave_only: true }), vec![Permission::Packets]);
        assert_eq!(permissions(Step::PullLevers { radius: 0 }), vec![Permission::Packets]);

        // An entry without a stone or a timeout, as the UI makes it, starts by default.
        let read: Step = serde_json::from_value(serde_json::json!({ "type": "enter_time_space" })).unwrap();
        assert_eq!(read, Step::EnterTimeSpace { stone: None, start: true, timeout_seconds: 0 });
    }

    #[test]
    fn characters_meet_and_help_each_other() {
        let steps = vec![
            Step::GoTo { character: "Tank".into() },
            Step::Sync { name: "cleared".into() },
            Step::CastSkill { skill: item(5, "Heal"), target: CastTarget::Member, member: "Tank".into() },
            Step::If {
                checks: vec![Check::Of { character: "Tank".into(), check: Box::new(Check::PlayerHp { cmp: Cmp::Below, value: 50 }) }],
                any: false,
                then: vec![],
                otherwise: vec![],
            },
            Step::BotHelp { help: BotHelp { items: true, fight: true, pick_up: false, route: false } },
        ];
        let lua = to_lua(&steps);
        assert!(lua.contains("local __them = party.member(\"tank\")"), "{lua}");
        assert!(lua.contains("sync(\"cleared\")"), "{lua}");
        assert!(lua.contains("skills.cast(5 --[[Heal]], party.member(\"tank\").player.get())"), "{lua}");
        assert!(lua.contains("if (function() local __m = party.member(\"tank\"); local player, map,"), "{lua}");
        assert!(lua.contains("return player.hp() < 50 end)() then"), "{lua}");
        assert!(lua.contains("bot.help({ items = true, fight = true, pick_up = false, route = false })"), "{lua}");

        let mut config = MacroConfig::of_steps(steps);
        let tank = vec![Step::Sync { name: "loot".into() }, Step::Repeat { times: 2, steps: vec![Step::Sync { name: "cleared".into() }] }];
        config.characters.push(MacroCharacter::new("Tank", Program::Steps { steps: tank }));
        assert_eq!(config.syncs(), vec![vec!["cleared".to_owned()], vec!["cleared".to_owned(), "loot".to_owned()]]);
    }

    #[test]
    fn a_path_goes_through_portals() {
        let mut portal = PathPoint::cell(9, 9);
        portal.portal = true;
        let steps = vec![Step::WalkPath {
            map_id: Some(1),
            map_name: String::new(),
            points: vec![PathPoint::cell(1, 2), portal, PathPoint::cell(3, 4)],
        }];
        let lua = to_lua(&steps);
        assert!(
            lua.contains("if not player.walk_path({ { x = 1, y = 2 } }) then fail(\"Cannot walk the path to 1, 2\") end\nif not map.use_portal({ x = 9, y = 9 })"),
            "{lua}"
        );
        assert!(lua.contains("player.walk_path({ { x = 3, y = 4 } })"), "{lua}");
    }
}
