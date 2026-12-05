//! The API of macros: what the Luau of their steps finds in its globals (see
//! `compile.rs`).
//!
//! Everything that waits for the game is asynchronous on the Rust side: a macro waiting for
//! its character to arrive somewhere holds no thread.

use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};

use mlua::{
    Error as LuaError, Function, IntoLuaMulti, Lua, LuaSerdeExt, MultiValue, Result as LuaResult, Table, Value, Variadic,
    serde::SerializeOptions,
};
use nosvibebot_configs::{
    bot::{BotConfig, CombatConfig},
    macros::{BotHelp, CLEAR_SECONDS, LogLevel, Permission, SPAWN_SECONDS},
};
use nosvibebot_game::{
    CompanionKind, Entity, EntityKey, EntityType, InventoryItem, Monster, Npc, Portal, Position, Skill, SkillTarget,
    packets::PacketDirection,
};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;

use super::{
    ctx::{Ctx, Exit},
    timespace::Starter,
};
use nosvibebot_bot::{
    Directive,
    rules::{Fight, Situation, distance, may_attack, pick_target},
};
use nosvibebot_link::api;

/// How often waiting functions look at the game again.
const POLL: Duration = Duration::from_millis(200);
/// A walk is ordered again when the character has not moved for this long.
const WALK_RETRY: Duration = Duration::from_secs(1);
/// How often in a row the game may find no way before `walk_to` gives up.
const MAX_WALK_FAILURES: u32 = 5;
const WALK_TIMEOUT: Duration = Duration::from_secs(60);
/// A point of a path the character passes through counts as reached this many cells before
/// it, so that it walks on without stopping.
const PASS_DISTANCE: f32 = 2.5;
/// How long the game gets to change the map once the character stands on a portal.
const PORTAL_TIME: Duration = Duration::from_secs(4);
/// How often the character walks off a portal and back on when it did not take it.
const PORTAL_STEPS_AGAIN: u32 = 3;
/// How long stepping next to a cell may take.
const STEP_OFF_TIME: Duration = Duration::from_secs(5);
/// How long a picked up item may still lie there.
const PICKUP_TIME: Duration = Duration::from_secs(4);
/// How long walking to an item to pick up may take.
const PICKUP_WALK_TIME: Duration = Duration::from_secs(15);
/// How near an item the character stands before it picks it up.
const PICKUP_REACH: f32 = 1.0;
const KILL_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a cast gets to start before the next one.
const CAST_TIME: Duration = Duration::from_millis(600);
/// An area is clear once no monster has been in it for this long.
const CLEAR_TIME: Duration = Duration::from_secs(1);
/// "Enemies in reach" counts at least this far, for skills with a short reach.
const MIN_REACH: f32 = 2.0;

/// How game data becomes Lua tables: absent fields are absent, not `null`.
fn options() -> SerializeOptions {
    SerializeOptions::new().serialize_none_to_null(false).serialize_unit_to_null(false).set_array_metatable(false)
}

fn to_lua<T: Serialize + ?Sized>(lua: &Lua, value: &T) -> LuaResult<Value> {
    lua.to_value_with(value, options())
}

fn runtime(message: impl Into<String>) -> LuaError {
    LuaError::runtime(message.into())
}

/// Puts the whole API into the globals of a Luau state.
pub fn install(lua: &Lua, ctx: Arc<Ctx>) -> LuaResult<()> {
    let globals = lua.globals();
    install_flow(lua, &globals, &ctx)?;
    for pair in game_api(lua, &ctx, true)?.pairs::<String, Value>() {
        let (name, value) = pair?;
        globals.set(name, value)?;
    }
    install_party(lua, &globals, &ctx)?;
    install_team(lua, &globals, &ctx)?;
    Ok(())
}

/// Registers an asynchronous function under `name`.
fn add<A, R, F, Fut>(lua: &Lua, table: &Table, name: &str, ctx: &Arc<Ctx>, function: F) -> LuaResult<()>
where
    A: mlua::FromLuaMulti + Send + 'static,
    R: IntoLuaMulti + Send + 'static,
    F: Fn(Lua, Arc<Ctx>, A) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = LuaResult<R>> + Send + 'static,
{
    let ctx = ctx.clone();
    table.set(
        name,
        lua.create_async_function(move |lua, args: A| {
            // Calling the API is waiting: only what a macro computes in between counts.
            ctx.guard.waited();
            let call = function(lua, ctx.clone(), args);
            let ctx = ctx.clone();
            async move {
                let result = call.await;
                ctx.guard.waited();
                result
            }
        })?,
    )
}

/// Registers a function that does not wait for anything.
fn add_sync<A, R, F>(lua: &Lua, table: &Table, name: &str, ctx: &Arc<Ctx>, function: F) -> LuaResult<()>
where
    A: mlua::FromLuaMulti,
    R: IntoLuaMulti,
    F: Fn(&Lua, &Ctx, A) -> LuaResult<R> + Send + Sync + 'static,
{
    let ctx = ctx.clone();
    table.set(name, lua.create_function(move |lua, args: A| function(lua, &ctx, args))?)
}

// ---- waiting, ending, logging --------------------------------------------------------

/// A random number from `min` to `max` (either way round), for waits that are not always
/// the same. Not for anything that must be unguessable.
pub(super) fn between(min: f64, max: f64) -> f64 {
    use std::hash::{BuildHasher, Hasher};
    // Every RandomState has keys of its own; hashing the time with them is random enough.
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos()));
    let unit = (hasher.finish() >> 11) as f64 / (1u64 << 53) as f64;
    let (low, high) = if min <= max { (min, max) } else { (max, min) };
    low + (high - low) * unit
}

fn install_flow(lua: &Lua, globals: &Table, ctx: &Arc<Ctx>) -> LuaResult<()> {
    add(lua, globals, "wait", ctx, |_, ctx, (seconds, max): (f64, Option<f64>)| async move {
        ensure_finite(seconds, "wait() takes a number of seconds")?;
        let seconds = match max {
            Some(max) => {
                ensure_finite(max, "wait(min, max) takes two numbers of seconds")?;
                between(seconds, max)
            }
            None => seconds,
        };
        ctx.sleep(seconds_of(seconds)).await;
        Ok(())
    })?;
    add(lua, globals, "wait_until", ctx, |_, ctx, (check, timeout): (Function, Option<f64>)| async move {
        let deadline = deadline(timeout)?;
        loop {
            let holds: Value = check.call_async(()).await?;
            if !matches!(holds, Value::Nil | Value::Boolean(false)) {
                return Ok(true);
            }
            if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                return Ok(false);
            }
            ctx.sleep(POLL).await;
        }
    })?;
    add_sync(lua, globals, "stop", ctx, |_, _, message: Option<String>| -> LuaResult<()> { Err(LuaError::external(Exit::Stop(message))) })?;
    add_sync(lua, globals, "fail", ctx, |_, _, message: Option<String>| -> LuaResult<()> {
        Err(LuaError::external(Exit::Fail(message.unwrap_or_else(|| "the macro failed".into()))))
    })?;
    for (name, level) in [("print", LogLevel::Info), ("log", LogLevel::Info), ("warn", LogLevel::Warn), ("notify", LogLevel::Notify)] {
        add_sync(lua, globals, name, ctx, move |_, ctx, values: Variadic<Value>| {
            let parts: LuaResult<Vec<String>> = values.iter().map(Value::to_string).collect();
            ctx.log(level, parts?.join(" "));
            Ok(())
        })?;
    }
    add_sync(lua, globals, "elapsed", ctx, |_, ctx, ()| Ok(ctx.started.elapsed().as_secs_f64()))?;
    add_sync(lua, globals, "compare", ctx, |_, _, (value, op, number): (Option<f64>, String, f64)| {
        let Some(value) = value else { return Ok(false) };
        Ok(match op.as_str() {
            "<" => value < number,
            "<=" => value <= number,
            "==" => value == number,
            "~=" | "!=" => value != number,
            ">=" => value >= number,
            ">" => value > number,
            other => return Err(runtime(format!("compare() does not know '{other}': use <, <=, ==, ~=, >= or >"))),
        })
    })?;
    add_sync(lua, globals, "distance", ctx, |_, _, args: MultiValue| {
        let mut args = Args::new(args);
        let (a, b) = (args.cell("distance()")?, args.cell("distance()")?);
        Ok(distance(a, b))
    })?;
    add_sync(lua, globals, "__step", ctx, |_, ctx, step: u32| {
        if let Some(at) = ctx.run.as_ref().and_then(|run| run.steps.get(ctx.character)) {
            at.store(step, std::sync::atomic::Ordering::Relaxed);
            ctx.client.touch();
        }
        Ok(())
    })?;
    add(lua, globals, "sync", ctx, |_, ctx, name: String| async move {
        if let Some(run) = &ctx.run {
            run.syncs.meet(&name, ctx.character).await;
        }
        Ok(())
    })?;
    Ok(())
}

fn ensure_finite(value: f64, message: &str) -> LuaResult<()> {
    match value.is_finite() {
        true => Ok(()),
        false => Err(runtime(message)),
    }
}

/// The longest a macro can wait for anything at once: what is longer (or endless) counts
/// as this, which a `Duration` and a point in time can still hold.
const LONGEST_SECONDS: f64 = 365.0 * 24.0 * 3600.0;

/// A time a macro gave in seconds, whatever number it is: none for a negative one or one
/// that is no number, `LONGEST_SECONDS` for one too long to count.
// Not `clamp`, which answers what is no number with itself, and that has no `Duration`.
#[allow(clippy::manual_clamp)]
fn seconds_of(seconds: f64) -> Duration {
    Duration::from_secs_f64(seconds.max(0.0).min(LONGEST_SECONDS))
}

/// When a wait of `timeout` seconds ends; `None` for no timeout.
fn deadline(timeout: Option<f64>) -> LuaResult<Option<Instant>> {
    match timeout {
        None => Ok(None),
        Some(seconds) if seconds.is_finite() && seconds >= 0.0 => Ok(Some(Instant::now() + seconds_of(seconds))),
        Some(_) => Err(runtime("a timeout is a number of seconds")),
    }
}

// ---- arguments -------------------------------------------------------------------------

/// The arguments of a call, taken one after the other.
struct Args(std::collections::VecDeque<Value>);

impl Args {
    fn new(values: MultiValue) -> Self {
        Self(values.into_iter().collect())
    }

    fn next(&mut self) -> Value {
        self.0.pop_front().unwrap_or(Value::Nil)
    }

    /// A cell: `x, y`, or a table with `x` and `y`, or anything with a `position`.
    fn cell(&mut self, what: &str) -> LuaResult<Position> {
        match self.next() {
            Value::Table(table) => cell_of(&table).ok_or_else(|| runtime(format!("{what}: this table is not a cell"))),
            first => {
                let x = number(&first);
                let y = number(&self.next());
                match (x, y) {
                    (Some(x), Some(y)) => Ok(Position { x: coordinate(x)?, y: coordinate(y)? }),
                    _ => Err(runtime(format!("{what} takes a cell: x, y or a table with x and y"))),
                }
            }
        }
    }

    fn table(&mut self) -> Option<Table> {
        match self.next() {
            Value::Table(table) => Some(table),
            _ => None,
        }
    }
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(i) => Some(*i as f64),
        Value::Number(n) => Some(*n),
        _ => None,
    }
}

fn coordinate(value: f64) -> LuaResult<u16> {
    match value.is_finite() && (0.0..=f64::from(u16::MAX)).contains(&value) {
        true => Ok(value.round() as u16),
        false => Err(runtime(format!("{value} is not a cell of a map"))),
    }
}

fn cell_of(table: &Table) -> Option<Position> {
    let x = number(&table.get::<Value>("x").ok()?);
    let y = number(&table.get::<Value>("y").ok()?);
    match (x, y) {
        (Some(x), Some(y)) => Some(Position { x: coordinate(x).ok()?, y: coordinate(y).ok()? }),
        _ => table.get::<Table>("position").ok().and_then(|position| cell_of(&position)),
    }
}

/// The entity an argument names: a table of one (with its `type` and `id`), or an id of
/// the kind `kind`.
fn entity_key(value: &Value, kind: EntityType, what: &str) -> LuaResult<EntityKey> {
    match value {
        Value::Table(table) => {
            let id = number(&table.get::<Value>("id")?).ok_or_else(|| runtime(format!("{what}: the table has no id")))?;
            let kind = match table.get::<Option<String>>("type")?.as_deref() {
                None => kind,
                Some("monster") => EntityType::Monster,
                Some("npc") => EntityType::Npc,
                Some("player") => EntityType::Player,
                Some("item") => EntityType::Item,
                Some(other) => return Err(runtime(format!("{what}: '{other}' is not a kind of entity"))),
            };
            Ok(EntityKey { kind, id: id as u32 })
        }
        value => match number(value) {
            Some(id) => Ok(EntityKey { kind, id: id as u32 }),
            None => Err(runtime(format!("{what} takes an entity, or its id"))),
        },
    }
}

/// An item or a skill named by its vnum or by its name (exactly, ignoring case, or else
/// a part of it).
enum Named {
    Vnum(u32),
    Name(String),
}

impl Named {
    fn from(value: &Value, what: &str) -> LuaResult<Self> {
        if let Some(vnum) = number(value) {
            return Ok(Self::Vnum(vnum as u32));
        }
        match value {
            Value::String(name) => Ok(Self::Name(name.to_str()?.to_lowercase())),
            Value::Table(table) => match number(&table.get::<Value>("vnum")?) {
                Some(vnum) => Ok(Self::Vnum(vnum as u32)),
                None => Err(runtime(format!("{what}: the table has no vnum"))),
            },
            _ => Err(runtime(format!("{what} takes a vnum or a name"))),
        }
    }

    /// The first of `things` this names.
    fn find<'a, T>(&self, things: &'a [T], vnum: impl Fn(&T) -> u32, name: impl Fn(&T) -> &str) -> Option<&'a T> {
        match self {
            Self::Vnum(wanted) => things.iter().find(|thing| vnum(thing) == *wanted),
            Self::Name(wanted) => things
                .iter()
                .find(|thing| name(thing).to_lowercase() == *wanted)
                .or_else(|| things.iter().find(|thing| name(thing).to_lowercase().contains(wanted.as_str()))),
        }
    }

    fn matches(&self, vnum: u32, name: &str) -> bool {
        match self {
            Self::Vnum(wanted) => vnum == *wanted,
            Self::Name(wanted) => name.to_lowercase() == *wanted,
        }
    }
}

// ---- looking around ------------------------------------------------------------------------

/// Which entities a query is about. Every field may be left out.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Filter {
    /// At most this many cells away from `from`.
    radius: Option<f64>,
    /// Where distances are measured from; the character by default.
    from: Option<CellArg>,
    /// Only of these kinds.
    vnum: OneOrMany,
    /// Only with this in their name, ignoring case.
    name: Option<String>,
    /// Only bosses (`true`), or no bosses (`false`).
    boss: Option<bool>,
    hp_below: Option<f64>,
    hp_above: Option<f64>,
    /// Monsters: only those the bot's combat config lets it attack.
    attackable: bool,
    /// Items: also those dropped for somebody else.
    others: bool,
    /// The nearest this many.
    limit: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct CellArg {
    x: f64,
    y: f64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    #[default]
    None,
    One(f64),
    Many(Vec<f64>),
}

impl OneOrMany {
    fn admits(&self, vnum: u32) -> bool {
        match self {
            Self::None => true,
            Self::One(one) => *one as u32 == vnum,
            Self::Many(many) => many.is_empty() || many.iter().any(|wanted| *wanted as u32 == vnum),
        }
    }
}

impl Filter {
    fn from_lua(lua: &Lua, value: Option<Table>) -> LuaResult<Self> {
        match value {
            None => Ok(Self::default()),
            Some(table) => lua.from_value(Value::Table(table)).map_err(|e| runtime(format!("not a filter: {e}"))),
        }
    }

    fn center(&self, player: Position) -> LuaResult<Position> {
        match &self.from {
            Some(cell) => Ok(Position { x: coordinate(cell.x)?, y: coordinate(cell.y)? }),
            None => Ok(player),
        }
    }

    fn admits(&self, vnum: u32, name: &str, hp: Option<u8>) -> bool {
        self.vnum.admits(vnum)
            && self.name.as_ref().is_none_or(|part| name.to_lowercase().contains(&part.to_lowercase()))
            && self.hp_below.is_none_or(|below| hp.is_some_and(|hp| f64::from(hp) < below))
            && self.hp_above.is_none_or(|above| hp.is_some_and(|hp| f64::from(hp) > above))
    }
}

/// What can be looked for on the map.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Monsters,
    Players,
    Npcs,
    Items,
}

/// The entities of a kind that pass `filter`, the nearest first, each with its distance.
async fn query(ctx: &Ctx, kind: Kind, filter: &Filter) -> LuaResult<Vec<(f32, Entity)>> {
    let player = ctx.player().await?;
    let center = filter.center(player.position)?;
    let combat = match filter.attackable {
        true => Some(ctx.host.bot_config(&ctx.client_id).combat),
        false => None,
    };
    let mut found: Vec<(f32, Entity)> = ctx
        .entities()
        .await?
        .into_iter()
        .filter(|entity| match (kind, entity) {
            (Kind::Monsters, Entity::Monster(monster)) => {
                monster.hp.percent > 0
                    && filter.admits(u32::from(monster.vnum), &monster.name, Some(monster.hp.percent))
                    && filter.boss.is_none_or(|boss| boss == monster.is_boss)
                    && combat.as_ref().is_none_or(|combat| may_attack(combat, monster))
            }
            (Kind::Players, Entity::Player(other)) => other.id != player.id && filter.admits(other.id, &other.name, Some(other.hp.percent)),
            (Kind::Npcs, Entity::Npc(npc)) => filter.admits(u32::from(npc.vnum), &npc.name, Some(npc.hp.percent)),
            (Kind::Items, Entity::Item(item)) => {
                filter.admits(u32::from(item.vnum), &item.name, None)
                    && (filter.others || item.owner_id.is_none_or(|owner| owner == player.id))
            }
            _ => false,
        })
        .map(|entity| (distance(entity.position(), center), entity))
        .filter(|(far, _)| filter.radius.is_none_or(|radius| f64::from(*far) <= radius))
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let Some(limit) = filter.limit {
        found.truncate(limit.max(0.0) as usize);
    }
    Ok(found)
}

/// An entity as a Lua table, with its `distance` from where it was looked for.
fn entity_table(lua: &Lua, (far, entity): &(f32, Entity)) -> LuaResult<Value> {
    let value = to_lua(lua, entity)?;
    if let Value::Table(table) = &value {
        table.set("distance", f64::from(*far))?;
    }
    Ok(value)
}

fn entity_list(lua: &Lua, found: &[(f32, Entity)]) -> LuaResult<Table> {
    lua.create_sequence_from(found.iter().map(|entry| entity_table(lua, entry)).collect::<LuaResult<Vec<_>>>()?)
}

/// The monsters the bot may attack within `radius` cells of the character (the combat
/// config's radius by default).
async fn enemies(ctx: &Ctx, radius: Option<f64>) -> LuaResult<Vec<(f32, Entity)>> {
    let radius = radius.unwrap_or_else(|| f64::from(ctx.host.bot_config(&ctx.client_id).combat.radius));
    let filter = Filter { radius: Some(radius), attackable: true, ..Filter::default() };
    query(ctx, Kind::Monsters, &filter).await
}

fn install_queries(lua: &Lua, api: &Table, ctx: &Arc<Ctx>) -> LuaResult<()> {
    for (plural, single, count, kind) in [
        ("monsters", "nearest_monster", "count_monsters", Kind::Monsters),
        ("players", "nearest_player", "count_players", Kind::Players),
        ("npcs", "nearest_npc", "count_npcs", Kind::Npcs),
        ("ground_items", "nearest_ground_item", "count_ground_items", Kind::Items),
    ] {
        add(lua, api, plural, ctx, move |lua, ctx, filter: Option<Table>| async move {
            let filter = Filter::from_lua(&lua, filter)?;
            entity_list(&lua, &query(&ctx, kind, &filter).await?)
        })?;
        add(lua, api, single, ctx, move |lua, ctx, filter: Option<Table>| async move {
            let filter = Filter::from_lua(&lua, filter)?;
            match query(&ctx, kind, &filter).await?.first() {
                Some(nearest) => entity_table(&lua, nearest),
                None => Ok(Value::Nil),
            }
        })?;
        add(lua, api, count, ctx, move |lua, ctx, filter: Option<Table>| async move {
            let filter = Filter::from_lua(&lua, filter)?;
            Ok(query(&ctx, kind, &filter).await?.len())
        })?;
    }
    add(lua, api, "enemies", ctx, |lua, ctx, radius: Option<f64>| async move { entity_list(&lua, &enemies(&ctx, radius).await?) })?;
    add(lua, api, "count_enemies", ctx, |_, ctx, radius: Option<f64>| async move { Ok(enemies(&ctx, radius).await?.len()) })?;
    add(lua, api, "nearest_enemy", ctx, |lua, ctx, radius: Option<f64>| async move {
        match enemies(&ctx, radius).await?.first() {
            Some(nearest) => entity_table(&lua, nearest),
            None => Ok(Value::Nil),
        }
    })?;
    add(lua, api, "entity", ctx, |lua, ctx, (kind, id): (String, u32)| async move {
        let kind: EntityType = serde_json::from_value(serde_json::Value::String(kind.clone()))
            .map_err(|_| runtime(format!("'{kind}' is not a kind of entity: monster, player, npc or item")))?;
        let player = ctx.player().await?;
        let found = ctx.entities().await?.into_iter().find(|entity| entity.key() == EntityKey { kind, id });
        match found {
            Some(entity) => entity_table(&lua, &(distance(entity.position(), player.position), entity)),
            None => Ok(Value::Nil),
        }
    })?;
    Ok(())
}

// ---- the character -----------------------------------------------------------------------

/// How a walk ended.
#[derive(PartialEq, Eq)]
enum Walked {
    Arrived,
    /// The character is on another map now: it stepped on a portal on the way.
    MapChanged,
    Failed,
}

/// Walks the character to `goal` and waits until it is at most `tolerance` cells from it.
async fn walk_until(ctx: &Ctx, goal: Position, tolerance: f32, timeout: Duration) -> LuaResult<Walked> {
    let started = Instant::now();
    let map = ctx.map().await?.id;
    let mut ordered: Option<(Instant, Position)> = None;
    let mut failures = 0;
    loop {
        let (Ok(player), Ok(now_on)) = (ctx.player().await, ctx.map().await) else {
            // Between two maps, the game has no character for a moment.
            if started.elapsed() >= timeout {
                return Ok(Walked::Failed);
            }
            ctx.sleep(POLL).await;
            continue;
        };
        if now_on.id != map {
            return Ok(Walked::MapChanged);
        }
        let here = player.position;
        if distance(here, goal) <= tolerance {
            return Ok(Walked::Arrived);
        }
        if started.elapsed() >= timeout {
            return Ok(Walked::Failed);
        }
        let order = match ordered {
            None => true,
            Some((at, from)) => at.elapsed() >= WALK_RETRY && (from == here || player.destination.is_none()),
        };
        if order {
            match ctx.act::<api::player::Walk>(api::Cell { x: goal.x, y: goal.y }).await? {
                Some(false) => failures += 1,
                Some(true) => failures = 0,
                None => {}
            }
            if failures >= MAX_WALK_FAILURES {
                return Ok(Walked::Failed);
            }
            ordered = Some((Instant::now(), here));
        } else if let Some((_, from)) = ordered
            && from != here
        {
            ordered = Some((Instant::now(), here));
        }
        ctx.sleep(POLL).await;
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct WalkOptions {
    timeout: Option<f64>,
    tolerance: Option<f64>,
}

fn install_player(lua: &Lua, api: &Table, ctx: &Arc<Ctx>) -> LuaResult<()> {
    let player = lua.create_table()?;
    add(lua, &player, "get", ctx, |lua, ctx, ()| async move {
        // Like the entities of the queries, so that it can be the target of a skill or an item.
        let value = to_lua(&lua, &ctx.player().await?)?;
        if let Value::Table(table) = &value {
            table.set("type", "player")?;
        }
        Ok(value)
    })?;
    add(lua, &player, "id", ctx, |_, ctx, ()| async move { Ok(ctx.player().await?.id) })?;
    add(lua, &player, "name", ctx, |_, ctx, ()| async move { Ok(ctx.player().await?.name) })?;
    add(lua, &player, "level", ctx, |_, ctx, ()| async move { Ok(ctx.player().await?.level) })?;
    add(lua, &player, "hero_level", ctx, |_, ctx, ()| async move { Ok(ctx.player().await?.hero_level) })?;
    add(lua, &player, "hp", ctx, |_, ctx, ()| async move { Ok(ctx.player().await?.hp.percent) })?;
    add(lua, &player, "mp", ctx, |_, ctx, ()| async move { Ok(ctx.player().await?.mp.percent) })?;
    add(lua, &player, "gold", ctx, |_, ctx, ()| async move { Ok(ctx.player().await?.gold.unwrap_or(0)) })?;
    add(lua, &player, "position", ctx, |_, ctx, ()| async move {
        let Position { x, y } = ctx.player().await?.position;
        Ok((x, y))
    })?;
    add(lua, &player, "is_resting", ctx, |_, ctx, ()| async move { Ok(ctx.player().await?.is_resting) })?;
    add(lua, &player, "is_moving", ctx, |_, ctx, ()| async move { Ok(ctx.player().await?.destination.is_some()) })?;
    add(lua, &player, "is_dead", ctx, |_, ctx, ()| async move { Ok(ctx.player().await?.hp.percent == 0) })?;
    add(lua, &player, "distance_to", ctx, |_, ctx, args: MultiValue| async move {
        let goal = Args::new(args).cell("player.distance_to()")?;
        Ok(distance(ctx.player().await?.position, goal))
    })?;
    add(lua, &player, "walk", ctx, |_, ctx, args: MultiValue| async move {
        let goal = Args::new(args).cell("player.walk()")?;
        Ok(ctx.act::<api::player::Walk>(api::Cell { x: goal.x, y: goal.y }).await?.unwrap_or(false))
    })?;
    add(lua, &player, "walk_to", ctx, |lua, ctx, args: MultiValue| async move {
        let mut args = Args::new(args);
        let goal = args.cell("player.walk_to()")?;
        let options: WalkOptions = match args.table() {
            Some(table) => lua.from_value(Value::Table(table)).map_err(|e| runtime(format!("player.walk_to(): {e}")))?,
            None => WalkOptions::default(),
        };
        let timeout = options.timeout.map_or(WALK_TIMEOUT, seconds_of);
        let tolerance = options.tolerance.unwrap_or(1.0) as f32;
        Ok(walk_until(&ctx, goal, tolerance, timeout).await? == Walked::Arrived)
    })?;
    add(lua, &player, "walk_path", ctx, |lua, ctx, (points, options): (Table, Option<Table>)| async move {
        let mut cells = Vec::new();
        for point in points.sequence_values::<Table>() {
            cells.push(cell_of(&point?).ok_or_else(|| runtime("player.walk_path() takes a list of cells"))?);
        }
        let options: WalkOptions = match options {
            Some(table) => lua.from_value(Value::Table(table)).map_err(|e| runtime(format!("player.walk_path(): {e}")))?,
            None => WalkOptions::default(),
        };
        let timeout = options.timeout.map_or(WALK_TIMEOUT, seconds_of);
        let last = cells.len().saturating_sub(1);
        for (index, cell) in cells.into_iter().enumerate() {
            // Points on the way are passed through; the last one is walked to.
            let tolerance = if index == last { options.tolerance.unwrap_or(1.0) as f32 } else { PASS_DISTANCE };
            if walk_until(&ctx, cell, tolerance, timeout).await? != Walked::Arrived {
                return Ok(false);
            }
        }
        Ok(true)
    })?;
    add(lua, &player, "stop", ctx, |_, ctx, ()| async move { Ok(ctx.act::<api::player::Stop>(()).await?.is_some()) })?;
    add(lua, &player, "rest", ctx, |_, ctx, rest: Option<bool>| async move {
        Ok(ctx.act::<api::player::Rest>(api::player::RestParams { rest }).await?.is_some())
    })?;
    add(lua, &player, "pick_up", ctx, |_, ctx, item: Value| async move {
        let key = entity_key(&item, EntityType::Item, "player.pick_up()")?;
        pick_up(&ctx, key.id, None).await
    })?;
    add(lua, &player, "talk_to", ctx, |_, ctx, npc: Value| async move {
        let key = entity_key(&npc, EntityType::Npc, "player.talk_to()")?;
        Ok(ctx.act::<api::player::Collect>(api::player::CollectParams { id: key.id }).await?.is_some())
    })?;
    add(lua, &player, "target", ctx, |_, ctx, entity: Value| async move {
        let key = entity_key(&entity, EntityType::Monster, "player.target()")?;
        Ok(ctx.act::<api::player::Target>(key).await?.is_some())
    })?;
    api.set("player", player)
}

/// Picks up an item and waits until it is gone from the map: walks next to it and sends
/// what a click on it there sends, `get 1 <character id> <item id>`. As for the levers of
/// time-spaces (see `pull_lever`), the game's own pick-up (`player.pickUp`) does nothing
/// when it is called from outside the game's code. With `until`, all of it is over by then:
/// the character stops where it is, and nothing is asked of the server any more.
async fn pick_up(ctx: &Ctx, id: u32, until: Option<Instant>) -> LuaResult<bool> {
    let left = |most: Duration| until.map_or(most, |until| until.saturating_duration_since(Instant::now()).min(most));
    let key = EntityKey { kind: EntityType::Item, id };
    let Some(position) = ctx.entities().await?.iter().find(|entity| entity.key() == key).map(Entity::position) else { return Ok(false) };
    let walked = walk_until(ctx, position, PICKUP_REACH, left(PICKUP_WALK_TIME)).await?;
    if until.is_some_and(|until| Instant::now() >= until) {
        if walked != Walked::Arrived {
            ctx.act::<api::player::Stop>(()).await?;
        }
        return Ok(false);
    }
    if walked != Walked::Arrived {
        return Ok(false);
    }
    let me = ctx.player().await?.id;
    if !send(ctx, &format!("get 1 {me} {id}")).await? {
        return Ok(false);
    }
    let (started, wait) = (Instant::now(), left(PICKUP_TIME));
    while started.elapsed() < wait {
        ctx.sleep(POLL).await;
        if !ctx.entities().await?.iter().any(|entity| entity.key() == key) {
            return Ok(true);
        }
    }
    Ok(false)
}

// ---- the map ---------------------------------------------------------------------------------

fn install_map(lua: &Lua, api: &Table, ctx: &Arc<Ctx>) -> LuaResult<()> {
    let map = lua.create_table()?;
    add(lua, &map, "id", ctx, |_, ctx, ()| async move { Ok(ctx.map().await?.id) })?;
    add(lua, &map, "name", ctx, |_, ctx, ()| async move { Ok(ctx.map().await?.name) })?;
    add(lua, &map, "get", ctx, |lua, ctx, ()| async move { to_lua(&lua, &ctx.map().await?) })?;
    add(lua, &map, "portals", ctx, |lua, ctx, ()| async move { portal_list(&lua, &ctx).await })?;
    add(lua, &map, "portal_to", ctx, |lua, ctx, map_id: u32| async move {
        let portals = sorted_portals(&ctx).await?;
        match portals.iter().find(|(_, portal)| portal.target_map == Some(map_id)) {
            Some(portal) => portal_table(&lua, portal),
            None => Ok(Value::Nil),
        }
    })?;
    add(lua, &map, "nearest_portal", ctx, |lua, ctx, ()| async move {
        match sorted_portals(&ctx).await?.first() {
            Some(portal) => portal_table(&lua, portal),
            None => Ok(Value::Nil),
        }
    })?;
    add(lua, &map, "use_portal", ctx, |_, ctx, target: Value| async move { use_portal(&ctx, target).await })?;
    add(lua, &map, "wait_for", ctx, |_, ctx, (map_id, timeout): (Option<u32>, Option<f64>)| async move {
        let deadline = deadline(timeout)?;
        let from = ctx.map().await.ok().map(|map| map.id);
        loop {
            if let Ok(map) = ctx.map().await {
                let arrived = match map_id {
                    Some(wanted) => map.id == wanted,
                    None => Some(map.id) != from,
                };
                if arrived {
                    return Ok(true);
                }
            }
            if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                return Ok(false);
            }
            ctx.sleep(POLL).await;
        }
    })?;
    add(lua, &map, "arrive", ctx, |lua, ctx, options: Option<Table>| async move {
        let options: ArriveOptions = match options {
            Some(table) => lua.from_value(Value::Table(table)).map_err(|e| runtime(format!("map.arrive(): {e}")))?,
            None => ArriveOptions::default(),
        };
        if let Some(wanted) = options.id {
            let until = Instant::now() + seconds_option(options.timeout, ARRIVE_TIME);
            while !ctx.map().await.is_ok_and(|map| map.id == wanted) {
                if Instant::now() >= until {
                    return Ok(false);
                }
                ctx.sleep(POLL).await;
            }
        }
        // The server may bring the monsters of a map (a room of a time-space) a moment later.
        let until = Instant::now() + seconds_option(options.spawn, Duration::from_secs(u64::from(SPAWN_SECONDS)));
        while !ctx.entities().await?.iter().any(|entity| matches!(entity, Entity::Monster(_))) && Instant::now() < until {
            ctx.sleep(POLL).await;
        }
        Ok(true)
    })?;
    add(lua, &map, "is_walkable", ctx, |_, ctx, args: MultiValue| async move {
        let cell = Args::new(args).cell("map.is_walkable()")?;
        let map_id = ctx.map().await?.id;
        let grid = ctx.host.grid(&ctx.client_id, map_id).await;
        ctx.guard.waited();
        Ok(grid.map(|grid| grid.is_walkable(cell.x, cell.y)))
    })?;
    api.set("map", map)
}

/// The portals of the map, the nearest to the character first.
async fn sorted_portals(ctx: &Ctx) -> LuaResult<Vec<(f32, Portal)>> {
    let here = ctx.player().await?.position;
    let mut portals: Vec<(f32, Portal)> =
        ctx.map().await?.portals.into_iter().map(|portal| (distance(portal.position, here), portal)).collect();
    portals.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(portals)
}

fn portal_table(lua: &Lua, (far, portal): &(f32, Portal)) -> LuaResult<Value> {
    let value = to_lua(lua, portal)?;
    if let Value::Table(table) = &value {
        table.set("distance", f64::from(*far))?;
    }
    Ok(value)
}

async fn portal_list(lua: &Lua, ctx: &Ctx) -> LuaResult<Table> {
    let portals = sorted_portals(ctx).await?;
    lua.create_sequence_from(portals.iter().map(|portal| portal_table(lua, portal)).collect::<LuaResult<Vec<_>>>()?)
}

/// Walks onto a portal and waits until the game has changed the map. The portal is the
/// one leading to a map id, the one at a cell, or the nearest.
async fn use_portal(ctx: &Ctx, target: Value) -> LuaResult<bool> {
    let portals = sorted_portals(ctx).await?;
    let portal = match &target {
        Value::Nil => portals.first(),
        Value::Table(table) => {
            let cell = cell_of(table).ok_or_else(|| runtime("map.use_portal(): this table is not a cell or a portal"))?;
            portals.iter().min_by(|a, b| distance(a.1.position, cell).total_cmp(&distance(b.1.position, cell)))
        }
        value => {
            let map_id = number(value).ok_or_else(|| runtime("map.use_portal() takes a map id, a portal or a cell"))? as u32;
            portals.iter().find(|(_, portal)| portal.target_map == Some(map_id))
        }
    };
    // Without a known portal there, the cell itself is walked onto.
    let goal = match (portal, &target) {
        (Some((_, portal)), _) => portal.position,
        (None, Value::Table(table)) => match cell_of(table) {
            Some(cell) => cell,
            None => return Ok(false),
        },
        (None, _) => return Ok(false),
    };
    // The last portal of a time-space leads nowhere: the server ends the time-space there
    // with its score, which counts as getting through.
    let mut listener = ctx.packets.listen(ctx.host.clone());
    match walk_until(ctx, goal, 0.0, WALK_TIMEOUT).await? {
        Walked::MapChanged => return Ok(true),
        Walked::Failed => return Ok(scored(ctx, &mut listener)),
        Walked::Arrived => {}
    }
    let from = ctx.map().await?.id;
    let others: Vec<Position> = portals.iter().map(|(_, portal)| portal.position).filter(|position| *position != goal).collect();
    for attempt in 0..=PORTAL_STEPS_AGAIN {
        let started = Instant::now();
        while started.elapsed() < PORTAL_TIME {
            if scored(ctx, &mut listener) {
                return Ok(true);
            }
            ctx.sleep(POLL).await;
            if ctx.map().await.is_ok_and(|map| map.id != from) {
                return Ok(true);
            }
        }
        if attempt == PORTAL_STEPS_AGAIN {
            break;
        }
        // The game asks to go through a portal when a walk ends on it, and a portal may
        // not take the character yet (a time-space that is being started): walk off it and
        // back on, which asks again.
        let Some(off) = step_off(ctx, goal, &others).await? else { break };
        if off == Walked::MapChanged {
            return Ok(true);
        }
        match walk_until(ctx, goal, 0.0, WALK_TIMEOUT).await? {
            Walked::MapChanged => return Ok(true),
            Walked::Failed => return Ok(false),
            Walked::Arrived => {}
        }
    }
    Ok(scored(ctx, &mut listener))
}

/// Notes the score of a time-space among the packets that came (`score`, sent when the
/// character steps on the last portal; it ends the time-space). True if it came.
fn scored(ctx: &Ctx, listener: &mut super::PacketListener) -> bool {
    while let Some(packet) = listener.try_recv() {
        if packet.direction == PacketDirection::Received && packet.text.split(' ').next() == Some("score") {
            let shown: String = packet.text.chars().take(80).collect();
            ctx.log(LogLevel::Info, format!("The time-space ended here: the server sent '{shown}…'"));
            *ctx.score.lock().unwrap() = Some(packet.text);
            return true;
        }
    }
    false
}

/// Walks onto a cell next to `cell` that can be walked on and is not one of `avoid`;
/// `None` if there is none.
async fn step_off(ctx: &Ctx, cell: Position, avoid: &[Position]) -> LuaResult<Option<Walked>> {
    let grid = ctx.host.grid(&ctx.client_id, ctx.map().await?.id).await;
    ctx.guard.waited();
    const AROUND: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)];
    for (dx, dy) in AROUND {
        let (Ok(x), Ok(y)) = (u16::try_from(i32::from(cell.x) + dx), u16::try_from(i32::from(cell.y) + dy)) else { continue };
        let next = Position { x, y };
        if avoid.contains(&next) || grid.as_ref().is_some_and(|grid| !grid.is_walkable(x, y)) {
            continue;
        }
        match walk_until(ctx, next, 0.0, STEP_OFF_TIME).await? {
            Walked::Failed => continue,
            walked => return Ok(Some(walked)),
        }
    }
    Ok(None)
}

// ---- skills and fighting ---------------------------------------------------------------------

fn usable(skill: &Skill) -> bool {
    skill.castable && skill.cooldown.is_none() && skill.target.is_some_and(|target| target != SkillTarget::Cell)
}

async fn find_skill(ctx: &Ctx, value: &Value, what: &str) -> LuaResult<Option<Skill>> {
    let named = Named::from(value, what)?;
    let skills = ctx.skills().await?;
    Ok(named.find(&skills, |skill| skill.vnum, |skill| &skill.name).cloned())
}

/// Whom a skill is cast on: `nil` or `"self"` for the character (or the game's own
/// target), an entity, or the id of a monster.
fn cast_target(value: &Value) -> LuaResult<Option<EntityKey>> {
    match value {
        Value::Nil => Ok(None),
        Value::String(text) if text.to_str()?.as_ref() as &str == "self" => Ok(None),
        value => entity_key(value, EntityType::Monster, "skills.cast()").map(Some),
    }
}

async fn cast(ctx: &Ctx, skill: &Skill, target: Option<EntityKey>, select: bool) -> LuaResult<bool> {
    if !usable(skill) {
        return Ok(false);
    }
    let target = target.filter(|_| skill.target != Some(SkillTarget::Caster));
    let params = api::skills::UseParams { cast_id: skill.cast_id, target, select };
    Ok(ctx.act::<api::skills::Use>(params).await?.is_some())
}

fn install_skills(lua: &Lua, api: &Table, ctx: &Arc<Ctx>) -> LuaResult<()> {
    let skills = lua.create_table()?;
    add(lua, &skills, "list", ctx, |lua, ctx, ()| async move { to_lua(&lua, &ctx.skills().await?) })?;
    add(lua, &skills, "get", ctx, |lua, ctx, skill: Value| async move {
        match find_skill(&ctx, &skill, "skills.get()").await? {
            Some(skill) => to_lua(&lua, &skill),
            None => Ok(Value::Nil),
        }
    })?;
    add(lua, &skills, "is_ready", ctx, |_, ctx, skill: Value| async move {
        Ok(find_skill(&ctx, &skill, "skills.is_ready()").await?.is_some_and(|skill| skill.castable && skill.cooldown.is_none()))
    })?;
    add(lua, &skills, "cooldown", ctx, |_, ctx, skill: Value| async move {
        let skill = find_skill(&ctx, &skill, "skills.cooldown()").await?;
        Ok(skill.and_then(|skill| skill.cooldown).map_or(0.0, |cooldown| f64::from(cooldown.remaining_ms) / 1000.0))
    })?;
    add(lua, &skills, "cast", ctx, |_, ctx, (skill, target): (Value, Value)| async move {
        let Some(skill) = find_skill(&ctx, &skill, "skills.cast()").await? else { return Ok(false) };
        let select = ctx.host.bot_config(&ctx.client_id).combat.select_target;
        cast(&ctx, &skill, cast_target(&target)?, select).await
    })?;
    api.set("skills", skills)?;

    add(lua, api, "attack", ctx, |_, ctx, target: Value| async move {
        let key = entity_key(&target, EntityType::Monster, "attack()")?;
        attack(&ctx, key).await
    })?;
    add(lua, api, "kill", ctx, |lua, ctx, (target, options): (Value, Option<Table>)| async move {
        let key = entity_key(&target, EntityType::Monster, "kill()")?;
        let timeout = timeout_option(&lua, options, "kill()")?.unwrap_or(KILL_TIMEOUT);
        kill(&ctx, key, timeout).await
    })?;
    add(lua, api, "kill_all", ctx, |lua, ctx, options: Option<Table>| async move {
        let options: AreaOptions = match options {
            Some(table) => lua.from_value(Value::Table(table)).map_err(|e| runtime(format!("kill_all(): {e}")))?,
            None => AreaOptions::default(),
        };
        kill_all(&ctx, options).await
    })?;
    add(lua, api, "pick_up_all", ctx, |lua, ctx, options: Option<Table>| async move {
        let options: AreaOptions = match options {
            Some(table) => lua.from_value(Value::Table(table)).map_err(|e| runtime(format!("pick_up_all(): {e}")))?,
            None => AreaOptions::default(),
        };
        pick_up_all(&ctx, options).await
    })?;
    Ok(())
}

fn timeout_option(lua: &Lua, options: Option<Table>, what: &str) -> LuaResult<Option<Duration>> {
    let Some(options) = options else { return Ok(None) };
    let options: WalkOptions = lua.from_value(Value::Table(options)).map_err(|e| runtime(format!("{what}: {e}")))?;
    Ok(options.timeout.map(seconds_of))
}

/// The skill the character attacks a monster with now: the first of the bot's skills
/// config that is ready and whose conditions hold, or else the first skill of the bar that
/// is ready and is cast on others.
async fn pick_skill(ctx: &Ctx, config: &BotConfig, target: &Monster) -> LuaResult<Option<Skill>> {
    let skills = ctx.skills().await?;
    let player = ctx.player().await?;
    if config.skills.iter().any(|rule| rule.caster.is_none()) {
        let entities = ctx.entities().await?;
        let monsters: Vec<&Monster> = entities
            .iter()
            .filter_map(|entity| match entity {
                Entity::Monster(monster) if may_attack(&config.combat, monster) => Some(monster),
                _ => None,
            })
            .collect();
        let companions: Vec<&Npc> = entities
            .iter()
            .filter_map(|entity| match entity {
                Entity::Npc(npc) if npc.owner_id == Some(player.id) && (npc.is_pet || npc.is_partner) => Some(npc),
                _ => None,
            })
            .collect();
        for rule in config.skills.iter().filter(|rule| rule.enabled && rule.caster.is_none()) {
            let Some(skill) = skills.iter().find(|skill| skill.vnum == rule.vnum && usable(skill)) else { continue };
            let reach = f32::from(skill.range).max(MIN_REACH);
            let enemies_in_reach = monsters.iter().filter(|monster| distance(monster.position, player.position) <= reach).count();
            let situation = Situation {
                player: &player,
                companions: &companions,
                since_last_use: None,
                fight: Some(Fight { enemies_in_reach, target_hp: target.hp.percent }),
            };
            if situation.allows(&rule.conditions, rule.matching) {
                return Ok(Some(skill.clone()));
            }
        }
        return Ok(None);
    }
    let on_others = |skill: &&Skill| usable(skill) && matches!(skill.target, Some(SkillTarget::Entity | SkillTarget::SelfOrEntity));
    Ok(skills.iter().find(on_others).cloned())
}

async fn monster(ctx: &Ctx, id: u32) -> LuaResult<Option<Monster>> {
    Ok(ctx.entities().await?.into_iter().find_map(|entity| match entity {
        Entity::Monster(monster) if monster.id == id && monster.hp.percent > 0 => Some(monster),
        _ => None,
    }))
}

/// Casts one skill on a monster. False if it is gone or no skill is ready.
async fn attack(ctx: &Ctx, key: EntityKey) -> LuaResult<bool> {
    let Some(target) = monster(ctx, key.id).await? else { return Ok(false) };
    let config = ctx.host.bot_config(&ctx.client_id);
    let Some(skill) = pick_skill(ctx, &config, &target).await? else { return Ok(false) };
    if config.combat.attack_with_companions {
        ctx.act::<api::companions::Attack>(key).await?;
    }
    cast(ctx, &skill, Some(key), config.combat.select_target).await
}

/// Attacks a monster until it is dead or gone. False if it was still there after `timeout`.
async fn kill(ctx: &Ctx, key: EntityKey, timeout: Duration) -> LuaResult<bool> {
    let started = Instant::now();
    loop {
        if monster(ctx, key.id).await?.is_none() {
            return Ok(true);
        }
        if started.elapsed() >= timeout {
            return Ok(false);
        }
        let cast = attack(ctx, key).await?;
        ctx.sleep(if cast { CAST_TIME } else { POLL }).await;
    }
}

/// Where `kill_all` and `pick_up_all` look.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct AreaOptions {
    /// Cells around where the character is when it starts; the combat config's radius
    /// (8 for items) by default.
    radius: Option<f64>,
    /// Only these monsters (or items).
    vnum: OneOrMany,
    /// Seconds; no limit by default.
    timeout: Option<f64>,
    /// Items: also those dropped for somebody else.
    others: bool,
}

/// Fights the monsters around until none is left. Answers how many it killed.
async fn kill_all(ctx: &Ctx, options: AreaOptions) -> LuaResult<u32> {
    let config = ctx.host.bot_config(&ctx.client_id);
    let radius = options.radius.unwrap_or_else(|| f64::from(config.combat.radius)) as f32;
    let anchor = ctx.player().await?.position;
    let deadline = deadline(options.timeout)?;
    let listed = !matches!(options.vnum, OneOrMany::None);
    let wanted = |monster: &Monster| {
        let kind = match listed {
            true => options.vnum.admits(u32::from(monster.vnum)),
            false => may_attack(&config.combat, monster),
        };
        kind && monster.hp.percent > 0 && distance(monster.position, anchor) <= radius
    };
    let (mut killed, mut clear_since) = (0, None::<Instant>);
    loop {
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Ok(killed);
        }
        let entities = ctx.entities().await?;
        let around: Vec<&Monster> = entities
            .iter()
            .filter_map(|entity| match entity {
                Entity::Monster(monster) if wanted(monster) => Some(monster),
                _ => None,
            })
            .collect();
        let here = ctx.player().await?.position;
        let combat = CombatConfig { priority: config.combat.priority.clone(), ..CombatConfig::default() };
        let Some(target) = pick_target(&combat, &around, here) else {
            if clear_since.get_or_insert_with(Instant::now).elapsed() >= CLEAR_TIME {
                return Ok(killed);
            }
            ctx.sleep(POLL).await;
            continue;
        };
        clear_since = None;
        let key = EntityKey { kind: EntityType::Monster, id: target.id };
        let left = deadline.map_or(KILL_TIMEOUT, |deadline| deadline.saturating_duration_since(Instant::now()).min(KILL_TIMEOUT));
        if kill(ctx, key, left).await? {
            killed += 1;
        }
    }
}

/// Picks up the items around that are the character's to take. Answers how many.
async fn pick_up_all(ctx: &Ctx, options: AreaOptions) -> LuaResult<u32> {
    let radius = options.radius.unwrap_or(8.0) as f32;
    let player = ctx.player().await?;
    let (anchor, me) = (player.position, player.id);
    let deadline = deadline(options.timeout)?;
    let mut unreachable = HashSet::new();
    let mut picked = 0;
    loop {
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Ok(picked);
        }
        let here = ctx.player().await?.position;
        let entities = ctx.entities().await?;
        let nearest = entities
            .iter()
            .filter_map(|entity| match entity {
                Entity::Item(item)
                    if options.vnum.admits(u32::from(item.vnum))
                        && (options.others || item.owner_id.is_none_or(|owner| owner == me))
                        && !unreachable.contains(&item.id)
                        && distance(item.position, anchor) <= radius =>
                {
                    Some(item)
                }
                _ => None,
            })
            .min_by(|a, b| distance(a.position, here).total_cmp(&distance(b.position, here)));
        let Some(item) = nearest else { return Ok(picked) };
        let id = item.id;
        match pick_up(ctx, id, deadline).await? {
            true => picked += 1,
            false => {
                unreachable.insert(id);
            }
        }
    }
}

// ---- the bags ----------------------------------------------------------------------------------

/// The items of the bags, each with the name of its bag.
async fn bag_items(ctx: &Ctx, bag: Option<&str>) -> LuaResult<Vec<(String, InventoryItem)>> {
    let bags = ctx.bags().await?;
    let mut items = Vec::new();
    for bag_of in bags {
        let name = serde_json::to_value(bag_of.bag_type).ok().and_then(|value| value.as_str().map(str::to_owned)).unwrap_or_default();
        if bag.is_none_or(|wanted| wanted == name) {
            items.extend(bag_of.items.into_iter().map(|item| (name.clone(), item)));
        }
    }
    Ok(items)
}

fn item_table(lua: &Lua, (bag, item): &(String, InventoryItem)) -> LuaResult<Value> {
    let value = to_lua(lua, item)?;
    if let Value::Table(table) = &value {
        table.set("bag", bag.as_str())?;
    }
    Ok(value)
}

/// The vnum of an item named by its vnum or by (a part of) its name among what the
/// character carries.
async fn item_vnum(ctx: &Ctx, value: &Value, what: &str) -> LuaResult<Option<u32>> {
    match Named::from(value, what)? {
        Named::Vnum(vnum) => Ok(Some(vnum)),
        named => {
            let items: Vec<InventoryItem> = bag_items(ctx, None).await?.into_iter().map(|(_, item)| item).collect();
            Ok(named.find(&items, |item| item.vnum, |item| &item.name).map(|item| item.vnum))
        }
    }
}

async fn count(ctx: &Ctx, value: &Value) -> LuaResult<u32> {
    let named = Named::from(value, "inventory.count()")?;
    let items = bag_items(ctx, None).await?;
    let by_name = items.iter().any(|(_, item)| named.matches(item.vnum, &item.name));
    // A part of a name counts when no item has that very name.
    let named = match (&named, by_name) {
        (Named::Name(part), false) => {
            let part = part.clone();
            return Ok(items
                .iter()
                .filter(|(_, item)| item.name.to_lowercase().contains(&part))
                .map(|(_, item)| u32::from(item.quantity))
                .sum());
        }
        _ => named,
    };
    Ok(items.iter().filter(|(_, item)| named.matches(item.vnum, &item.name)).map(|(_, item)| u32::from(item.quantity)).sum())
}

fn install_inventory(lua: &Lua, api: &Table, ctx: &Arc<Ctx>) -> LuaResult<()> {
    let inventory = lua.create_table()?;
    add(lua, &inventory, "bags", ctx, |lua, ctx, ()| async move { to_lua(&lua, &ctx.bags().await?) })?;
    add(lua, &inventory, "items", ctx, |lua, ctx, bag: Option<String>| async move {
        let items = bag_items(&ctx, bag.as_deref()).await?;
        lua.create_sequence_from(items.iter().map(|item| item_table(&lua, item)).collect::<LuaResult<Vec<_>>>()?)
    })?;
    add(lua, &inventory, "find", ctx, |lua, ctx, item: Value| async move {
        let named = Named::from(&item, "inventory.find()")?;
        let items = bag_items(&ctx, None).await?;
        let found = match &named {
            Named::Vnum(vnum) => items.iter().find(|(_, item)| item.vnum == *vnum),
            Named::Name(name) => items
                .iter()
                .find(|(_, item)| item.name.to_lowercase() == *name)
                .or_else(|| items.iter().find(|(_, item)| item.name.to_lowercase().contains(name.as_str()))),
        };
        match found {
            Some(found) => item_table(&lua, found),
            None => Ok(Value::Nil),
        }
    })?;
    add(lua, &inventory, "count", ctx, |_, ctx, item: Value| async move { count(&ctx, &item).await })?;
    add(lua, &inventory, "has", ctx, |_, ctx, (item, at_least): (Value, Option<u32>)| async move {
        Ok(count(&ctx, &item).await? >= at_least.unwrap_or(1))
    })?;
    add(lua, &inventory, "free_slots", ctx, |_, ctx, bag: Option<String>| async move { free_slots(&ctx, bag).await })?;
    add(lua, &inventory, "is_full", ctx, |_, ctx, bag: Option<String>| async move {
        Ok(free_slots(&ctx, bag).await?.is_some_and(|free| free == 0))
    })?;
    add(lua, &inventory, "use", ctx, |_, ctx, item: Value| async move {
        let Some(vnum) = item_vnum(&ctx, &item, "inventory.use()").await? else { return Ok(false) };
        Ok(ctx.act::<api::inventory::Use>(api::inventory::UseParams { vnum }).await?.is_some())
    })?;
    add(lua, &inventory, "use_on", ctx, |_, ctx, (item, target): (Value, Value)| async move {
        let Some(vnum) = item_vnum(&ctx, &item, "inventory.use_on()").await? else { return Ok(false) };
        let target = entity_key(&target, EntityType::Player, "inventory.use_on()")?;
        Ok(ctx.act::<api::inventory::UseOn>(api::inventory::UseOnParams { vnum, target }).await?.is_some())
    })?;
    api.set("inventory", inventory)
}

/// Free slots of a bag (the main bag by default); `None` for bags the game does not limit.
async fn free_slots(ctx: &Ctx, bag: Option<String>) -> LuaResult<Option<u32>> {
    let wanted = bag.unwrap_or_else(|| "main".into());
    let bags = ctx.bags().await?;
    let found = bags.iter().find(|bag| {
        serde_json::to_value(bag.bag_type).ok().and_then(|v| v.as_str().map(str::to_owned)).as_deref() == Some(wanted.as_str())
    });
    let Some(bag) = found else { return Err(runtime(format!("'{wanted}' is not a bag: main, etc, equipment, specialists or costumes"))) };
    Ok(bag.slots.map(|slots| u32::from(slots).saturating_sub(bag.items.len() as u32)))
}

// ---- pets and partner ------------------------------------------------------------------------

fn companion_kind(kind: &str) -> LuaResult<CompanionKind> {
    match kind {
        "pet" => Ok(CompanionKind::Pet),
        "partner" => Ok(CompanionKind::Partner),
        other => Err(runtime(format!("'{other}' is not a companion: pet or partner"))),
    }
}

async fn companion_npcs(ctx: &Ctx) -> LuaResult<Vec<(f32, Entity)>> {
    let player = ctx.player().await?;
    Ok(ctx
        .entities()
        .await?
        .into_iter()
        .filter(|entity| matches!(entity, Entity::Npc(npc) if npc.owner_id == Some(player.id) && (npc.is_pet || npc.is_partner)))
        .map(|entity| (distance(entity.position(), player.position), entity))
        .collect())
}

fn install_companions(lua: &Lua, api: &Table, ctx: &Arc<Ctx>) -> LuaResult<()> {
    let companions = lua.create_table()?;
    add(lua, &companions, "list", ctx, |lua, ctx, ()| async move { to_lua(&lua, &ctx.read::<api::companions::List>(()).await?) })?;
    add(lua, &companions, "npcs", ctx, |lua, ctx, ()| async move { entity_list(&lua, &companion_npcs(&ctx).await?) })?;
    add(lua, &companions, "hp", ctx, |_, ctx, kind: String| async move {
        let partner = companion_kind(&kind)? == CompanionKind::Partner;
        Ok(companion_npcs(&ctx).await?.into_iter().find_map(|(_, entity)| match entity {
            Entity::Npc(npc) if npc.is_partner == partner => Some(npc.hp.percent),
            _ => None,
        }))
    })?;
    add(lua, &companions, "attack", ctx, |_, ctx, target: Value| async move {
        let key = entity_key(&target, EntityType::Monster, "companions.attack()")?;
        Ok(ctx.act::<api::companions::Attack>(key).await?.unwrap_or(0))
    })?;
    add(lua, &companions, "walk_to", ctx, |_, ctx, args: MultiValue| async move {
        let goal = Args::new(args).cell("companions.walk_to()")?;
        Ok(ctx.act::<api::companions::Walk>(api::Cell { x: goal.x, y: goal.y }).await?.unwrap_or(0))
    })?;
    add(lua, &companions, "use_skill", ctx, |_, ctx, (kind, slot, target): (String, u8, Value)| async move {
        let target = match target {
            Value::Nil => None,
            target => Some(entity_key(&target, EntityType::Monster, "companions.use_skill()")?),
        };
        let select = ctx.host.bot_config(&ctx.client_id).combat.select_target;
        let params = api::companions::UseSkillParams { companion: companion_kind(&kind)?, slot, target, select };
        Ok(ctx.act::<api::companions::UseSkill>(params).await?.is_some())
    })?;
    api.set("companions", companions)
}

// ---- the bot -----------------------------------------------------------------------------------

fn install_bot(lua: &Lua, api: &Table, ctx: &Arc<Ctx>) -> LuaResult<()> {
    let bot = lua.create_table()?;
    add_sync(lua, &bot, "is_running", ctx, |_, ctx, ()| Ok(ctx.host.bot_status(&ctx.client_id).running))?;
    add_sync(lua, &bot, "status", ctx, |_, ctx, ()| Ok(ctx.host.bot_status(&ctx.client_id).activity))?;
    add_sync(lua, &bot, "config", ctx, |lua, ctx, ()| to_lua(lua, &ctx.host.bot_config(&ctx.client_id)))?;
    add_sync(lua, &bot, "start", ctx, |_, ctx, ()| match ctx.host.start_bot(&ctx.client_id) {
        Ok(()) => Ok(true),
        Err(e) => {
            ctx.log(LogLevel::Warn, format!("the bot did not start: {e:#}"));
            Ok(false)
        }
    })?;
    add(lua, &bot, "stop", ctx, |_, ctx, ()| async move {
        let stopped = ctx.host.stop_bot(&ctx.client_id).await;
        ctx.guard.waited();
        stopped.map_err(|e| runtime(format!("{e:#}")))
    })?;
    for name in ["standby", "pause"] {
        add_sync(lua, &bot, name, ctx, |_, ctx, ()| {
            ctx.direct(|directive| *directive = Directive::help(BotHelp { items: true, fight: false, pick_up: false, route: false }))
        })?;
    }
    add_sync(lua, &bot, "follow_route", ctx, |_, ctx, ()| ctx.direct(|directive| directive.help.route = true))?;
    add_sync(lua, &bot, "help", ctx, |lua, ctx, options: Table| {
        let wanted: HelpOptions = lua.from_value(Value::Table(options)).map_err(|e| runtime(format!("bot.help(): {e}")))?;
        ctx.direct(|directive| {
            let help = &mut directive.help;
            help.items = wanted.items.unwrap_or(help.items);
            help.fight = wanted.fight.unwrap_or(help.fight);
            help.pick_up = wanted.pick_up.unwrap_or(help.pick_up);
            help.route = wanted.route.unwrap_or(help.route);
        })
    })?;
    add(lua, &bot, "fight", ctx, |lua, ctx, options: Option<Table>| async move {
        let options: FightOptions = match options {
            Some(table) => lua.from_value(Value::Table(table)).map_err(|e| runtime(format!("bot.fight(): {e}")))?,
            None => FightOptions::default(),
        };
        let radius = options.radius.map(|radius| radius.clamp(1.0, 255.0) as u8);
        let deadline = deadline(options.timeout)?;
        // Clear means clear for a while: monsters may spawn late, or in waves.
        let clear = seconds_of(options.clear.filter(|clear| clear.is_finite()).unwrap_or(f64::from(CLEAR_SECONDS)));
        ctx.direct(|directive| directive.fight = Some(radius))?;
        let mut clear_since: Option<Instant> = None;
        loop {
            ctx.sleep(POLL).await;
            let settled = ctx.host.bot_settled(&ctx.client_id);
            clear_since = if settled { clear_since.or_else(|| Some(Instant::now())) } else { None };
            let done = clear_since.is_some_and(|since| since.elapsed() >= clear);
            if done || deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                // Back to what the bot helps with.
                ctx.direct(|directive| directive.fight = None)?;
                return Ok(settled);
            }
        }
    })?;
    add_sync(lua, &bot, "resume", ctx, |_, ctx, ()| {
        let holder = ctx.holder();
        ctx.host.release_bot(&ctx.client_id, &format!("{holder}:pause"));
        ctx.host.release_bot(&ctx.client_id, &holder);
        Ok(())
    })?;
    api.set("bot", bot)
}

/// What `bot.help()` switches; what it leaves out stays as it is.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct HelpOptions {
    items: Option<bool>,
    fight: Option<bool>,
    pick_up: Option<bool>,
    route: Option<bool>,
}

/// How long `map.arrive()` waits for the character to be on its map by default.
const ARRIVE_TIME: Duration = Duration::from_secs(15);

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ArriveOptions {
    /// The map to be on; any by default.
    id: Option<u32>,
    /// Seconds to wait for that map; 15 by default.
    timeout: Option<f64>,
    /// Seconds to wait for the first monsters; 3 by default.
    spawn: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct FightOptions {
    /// Cells around the character; the combat config's radius by default.
    radius: Option<f64>,
    /// Seconds; no limit by default.
    timeout: Option<f64>,
    /// Seconds nothing must be left for before the fight is over; 3 by default.
    clear: Option<f64>,
}

// ---- packets, login, friends -------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct PacketWait {
    contains: Option<String>,
    timeout: Option<f64>,
    direction: Option<PacketDirection>,
}

fn install_packets(lua: &Lua, api: &Table, ctx: &Arc<Ctx>) -> LuaResult<()> {
    let packets = lua.create_table()?;
    add(lua, &packets, "wait_for", ctx, |lua, ctx, (header, options): (String, Option<Table>)| async move {
        let options: PacketWait = match options {
            Some(table) => lua.from_value(Value::Table(table)).map_err(|e| runtime(format!("packets.wait_for(): {e}")))?,
            None => PacketWait::default(),
        };
        let direction = options.direction.unwrap_or(PacketDirection::Received);
        let deadline = deadline(options.timeout)?;
        let mut packets = ctx.packets.listen(ctx.host.clone());
        loop {
            let left = deadline.map(|deadline| deadline.saturating_duration_since(Instant::now()));
            let next = match left {
                Some(left) => tokio::time::timeout(left, packets.recv()).await,
                None => Ok(packets.recv().await),
            };
            ctx.guard.waited();
            let packet = match next {
                Err(_) => return Ok((Value::Nil, Value::Nil)),
                Ok(Ok(packet)) => packet,
                Ok(Err(RecvError::Lagged(_))) => continue,
                Ok(Err(RecvError::Closed)) => return Err(runtime("the client is gone")),
            };
            let matches = packet.direction == direction
                && packet.text.split(' ').next() == Some(header.as_str())
                && options.contains.as_ref().is_none_or(|part| packet.text.contains(part.as_str()));
            if matches {
                let words = lua.create_sequence_from(packet.text.split(' ').map(str::to_owned))?;
                return Ok((Value::String(lua.create_string(&packet.text)?), Value::Table(words)));
            }
        }
    })?;
    for (name, direction) in [("send", PacketDirection::Sent), ("fake_receive", PacketDirection::Received)] {
        add(lua, &packets, name, ctx, move |_, ctx, text: String| async move {
            ctx.require(Permission::Packets)?;
            ensure_packet(&text)?;
            Ok(ctx.act::<api::packets::Inject>(api::packets::InjectParams { direction, text }).await?.is_some())
        })?;
    }
    api.set("packets", packets)
}

fn ensure_packet(text: &str) -> LuaResult<()> {
    match text.trim().is_empty() || text.contains(['\n', '\r', '\0']) {
        true => Err(runtime("a packet is one line of text")),
        false => Ok(()),
    }
}

fn install_login(lua: &Lua, api: &Table, ctx: &Arc<Ctx>) -> LuaResult<()> {
    let login = lua.create_table()?;
    add(lua, &login, "screen", ctx, |lua, ctx, ()| async move { to_lua(&lua, &ctx.read::<api::login::Screen>(()).await?) })?;
    add(lua, &login, "servers", ctx, |lua, ctx, ()| async move { to_lua(&lua, &ctx.read::<api::login::Servers>(()).await?) })?;
    add(lua, &login, "characters", ctx, |lua, ctx, ()| async move { to_lua(&lua, &ctx.read::<api::login::Characters>(()).await?) })?;
    add(lua, &login, "select_server", ctx, |_, ctx, (server, channel): (u16, u16)| async move {
        ctx.require(Permission::Login)?;
        Ok(ctx.act::<api::login::SelectServer>(api::login::SelectServerParams { server, channel }).await?.is_some())
    })?;
    add(lua, &login, "select_character", ctx, |_, ctx, slot: u8| async move {
        ctx.require(Permission::Login)?;
        Ok(ctx.act::<api::login::SelectCharacter>(api::login::SelectCharacterParams { slot }).await?.is_some())
    })?;
    add(lua, &login, "logout", ctx, |_, ctx, ()| async move {
        ctx.require(Permission::Login)?;
        Ok(ctx.act::<api::login::Logout>(()).await?.is_some())
    })?;
    api.set("login", login)?;

    let friends = lua.create_table()?;
    add(lua, &friends, "list", ctx, |lua, ctx, ()| async move { to_lua(&lua, &ctx.read::<api::friends::List>(()).await?) })?;
    add(lua, &friends, "join_miniland", ctx, |_, ctx, id: u32| async move {
        Ok(ctx.act::<api::friends::JoinMiniland>(api::friends::JoinMinilandParams { id }).await?.is_some())
    })?;
    api.set("friends", friends)
}

// ---- NPC dialogs and time-spaces -----------------------------------------------------------------
//
// What the client does, as read from client 0.9.3.3261 (see docs/MACROS.md#time-spaces-and-npc-dialogs):
// a walk that ends on the stone of a time-space sends a bare `wreq`, which the server answers
// with `rbr …` (the window describing the time-space); its Enter button sends `wreq 1`. The
// offer to start comes as `dlgi #rstart^… …` (see timespace.rs). Levers are items on the
// ground, pulled by picking them up (`get`). The reward of a finished time-space is taken
// with `rsel`, and `escape` leaves it.

/// How long `timespace.enter()` waits for the window of the time-space by default.
const TIME_SPACE_WINDOW: Duration = Duration::from_secs(30);
/// When the window has not come this long after the character stood on the stone, it is
/// asked for again, as the client asks when a walk ends on the stone.
const TIME_SPACE_ASK_AGAIN: Duration = Duration::from_secs(3);
/// How long the game gets to move the character into or out of a time-space.
const TIME_SPACE_MOVE: Duration = Duration::from_secs(15);
/// The levers of time-spaces that are not pulled yet: "Pull Lever (Before)" and "Wooden
/// Lever (Before)" (they become 1045 and 1054 once pulled).
const LEVERS: [u16; 2] = [1000, 1053];
/// How long taking the reward waits for the score of the time-space.
const TIME_SPACE_SCORE: Duration = Duration::from_secs(10);
/// How often the same lever is tried before it is left alone.
const LEVER_TRIES: u32 = 2;
/// How long the character stands before a lever is clicked: the game cancels the lever's
/// bar if the character is still moving.
const LEVER_SETTLE: Duration = Duration::from_millis(600);
/// How long the server gets to answer the click on a lever with its bar (`delay`).
const LEVER_ANSWER: Duration = Duration::from_secs(3);
/// How long past the end of the bar the game gets to send the bar's command.
const LEVER_GRACE: Duration = Duration::from_secs(2);

/// Pulls a lever the character stands by, as a click on it does (client 0.9.3.3261): the
/// game sends `get 1 <character id> <lever id>`; the server answers `delay <ms> <type>
/// <command>` (as `delay 2000 1 #git^3379527`); the game shows a bar for that long (the
/// character "dances"), sending `guri 5 1 <character id> <percent> <type>` every second,
/// then `guri 5 1 <character id> 100 <type>` and the command. If the character does
/// anything but stand meanwhile, it cancels the bar with `guri 5 1 <character id> -1
/// <type>`.
///
/// The click is sent as a packet: the game's own pick-up (`player.pickUp`) does nothing
/// when called from outside the game's code. The bar is left to the game; only if it does
/// not finish it is it finished as the game would. True if the command was sent.
async fn pull_lever(ctx: &Ctx, lever: u32) -> LuaResult<bool> {
    ctx.sleep(LEVER_SETTLE).await;
    let me = ctx.player().await?.id;
    let mut listener = ctx.packets.listen(ctx.host.clone());
    let get = format!("get 1 {me} {lever}");
    if !send(ctx, &get).await? {
        ctx.log(LogLevel::Warn, format!("Lever {lever}: the game could not send '{get}'"));
        return Ok(false);
    }
    let Some(delay) = next_received(ctx, &mut listener, "delay", Instant::now() + LEVER_ANSWER).await? else {
        ctx.log(
            LogLevel::Warn,
            format!(
                "Lever {lever}: sent '{get}', but the server did not answer with its bar ('delay') within {} s",
                LEVER_ANSWER.as_secs()
            ),
        );
        return Ok(false);
    };
    let Some(ProgressBar { ms, kind, command }) = progress_bar(&delay) else {
        ctx.log(LogLevel::Warn, format!("Lever {lever}: cannot read the server's '{delay}'"));
        return Ok(false);
    };
    ctx.log(
        LogLevel::Info,
        format!(
            "Lever {lever}: sent '{get}'; the server answered '{delay}', standing still for {:.1} s while the game fills the bar",
            f64::from(ms) / 1000.0
        ),
    );
    let wait = Duration::from_millis(u64::from(ms)) + LEVER_GRACE;
    match bar_end(ctx, &mut listener, &command, Instant::now() + wait).await? {
        BarEnd::Done => {
            ctx.log(LogLevel::Info, format!("Lever {lever}: pulled, the game sent '{command}'"));
            Ok(true)
        }
        BarEnd::Cancelled(cancel) => {
            ctx.log(LogLevel::Warn, format!("Lever {lever}: the game cancelled the bar ('{cancel}'): the character moved or was busy"));
            Ok(false)
        }
        BarEnd::TimedOut(progress) => {
            let progress = if progress.is_empty() { "nothing of it".to_owned() } else { progress.join(", ") };
            let full = format!("guri 5 1 {me} 100 {kind}");
            let sent = send(ctx, &full).await? && send(ctx, &command).await?;
            match sent {
                true => ctx.log(
                    LogLevel::Info,
                    format!("Lever {lever}: the game did not finish the bar within {:.1} s (it sent {progress}), so NosVibeBOT did as the game does: sent '{full}' and '{command}'", wait.as_secs_f64()),
                ),
                false => ctx.log(LogLevel::Warn, format!("Lever {lever}: the game did not finish the bar (it sent {progress}), and could not be made to")),
            }
            Ok(sent)
        }
    }
}

/// The server's `delay <ms> <type> <command>`: a bar the game fills for `ms`, then sends
/// `command`.
struct ProgressBar {
    ms: u32,
    kind: String,
    command: String,
}

fn progress_bar(text: &str) -> Option<ProgressBar> {
    match text.split(' ').collect::<Vec<_>>().as_slice() {
        ["delay", ms, kind, command, ..] if !command.is_empty() => {
            Some(ProgressBar { ms: ms.parse().ok()?, kind: (*kind).to_owned(), command: (*command).to_owned() })
        }
        _ => None,
    }
}

/// How the bar of a lever ended.
enum BarEnd {
    /// The game sent the bar's command.
    Done,
    /// The game cancelled it with this.
    Cancelled(String),
    /// Neither came in time; what the game sent of the bar until then.
    TimedOut(Vec<String>),
}

/// Watches the game fill a bar, until it sends `command`, cancels the bar, or `until`.
async fn bar_end(ctx: &Ctx, listener: &mut super::PacketListener, command: &str, until: Instant) -> LuaResult<BarEnd> {
    let mut progress = Vec::new();
    loop {
        let next = tokio::time::timeout(until.saturating_duration_since(Instant::now()), listener.recv()).await;
        ctx.guard.waited();
        let packet = match next {
            Err(_) => return Ok(BarEnd::TimedOut(progress)),
            Ok(Ok(packet)) if packet.direction == PacketDirection::Sent => packet,
            Ok(Ok(_) | Err(RecvError::Lagged(_))) => continue,
            Ok(Err(RecvError::Closed)) => return Err(runtime("the client is gone")),
        };
        if packet.text == command {
            return Ok(BarEnd::Done);
        }
        // guri 5 <entity type> <entity id> <percent, or -1 when cancelled> <type>
        if let ["guri", "5", _, _, percent, ..] = packet.text.split(' ').collect::<Vec<_>>().as_slice() {
            if *percent == "-1" {
                return Ok(BarEnd::Cancelled(packet.text));
            }
            progress.push(format!("{percent}%"));
        }
    }
}

/// Sends a packet to the server; false if the game could not.
async fn send(ctx: &Ctx, text: &str) -> LuaResult<bool> {
    Ok(ctx
        .act::<api::packets::Inject>(api::packets::InjectParams { direction: PacketDirection::Sent, text: text.to_owned() })
        .await?
        .is_some())
}

/// The text of the next packet from the server with this header, until `until`; `None`
/// when the time is up.
async fn next_received(ctx: &Ctx, listener: &mut super::PacketListener, header: &str, until: Instant) -> LuaResult<Option<String>> {
    loop {
        let next = tokio::time::timeout(until.saturating_duration_since(Instant::now()), listener.recv()).await;
        ctx.guard.waited();
        let packet = match next {
            Err(_) => return Ok(None),
            Ok(Ok(packet)) => packet,
            Ok(Err(RecvError::Lagged(_))) => continue,
            Ok(Err(RecvError::Closed)) => return Err(runtime("the client is gone")),
        };
        if packet.direction == PacketDirection::Received && packet.text.split(' ').next() == Some(header) {
            return Ok(Some(packet.text));
        }
    }
}

/// Waits until the character is on another map than `from`, at most `time`.
async fn map_change(ctx: &Ctx, from: u32, time: Duration) -> LuaResult<bool> {
    let until = Instant::now() + time;
    loop {
        if ctx.map().await.is_ok_and(|map| map.id != from) {
            return Ok(true);
        }
        if Instant::now() >= until {
            return Ok(false);
        }
        ctx.sleep(POLL).await;
    }
}

/// Has the run answer the offer to start a time-space from now on (anew, when `fresh`),
/// and answers whether it was started; with `wait`, waits that long for it.
async fn start_time_space(ctx: &Ctx, fresh: bool, wait: Option<Duration>) -> LuaResult<bool> {
    let current = ctx.starter.lock().unwrap().as_ref().filter(|_| !fresh).map(Starter::started);
    let mut started = match current {
        Some(started) => started,
        None => {
            let (run_id, name) = match &ctx.run {
                Some(run) => (run.run_id.clone(), run.name.clone()),
                None => (String::new(), "Triggers".into()),
            };
            let starter = Starter::arm(&ctx.packets, ctx.host.clone(), ctx.link.clone(), ctx.client.clone(), run_id, name)
                .await
                .map_err(|e| runtime(format!("cannot watch for the offer to start: {e:#}")))?;
            let started = starter.started();
            *ctx.starter.lock().unwrap() = Some(starter);
            started
        }
    };
    if *started.borrow() {
        return Ok(true);
    }
    let Some(wait) = wait.filter(|wait| !wait.is_zero()) else { return Ok(false) };
    let result = tokio::time::timeout(wait, started.wait_for(|started| *started)).await;
    ctx.guard.waited();
    Ok(matches!(result, Ok(Ok(_))))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct EnterOptions {
    stone: Option<CellArg>,
    start: Option<bool>,
    timeout: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct LeverOptions {
    radius: Option<f64>,
    vnum: OneOrMany,
}

fn seconds_option(value: Option<f64>, otherwise: Duration) -> Duration {
    value.map_or(otherwise, |seconds| if seconds.is_finite() { seconds_of(seconds) } else { Duration::ZERO })
}

fn install_dialogs(lua: &Lua, api: &Table, ctx: &Arc<Ctx>) -> LuaResult<()> {
    let dialogs = lua.create_table()?;
    add(lua, &dialogs, "skip", ctx, |_, ctx, on: Option<bool>| async move {
        ctx.require(Permission::Packets)?;
        if !on.unwrap_or(true) {
            ctx.dialogs.lock().unwrap().take();
            return Ok(());
        }
        if ctx.dialogs.lock().unwrap().is_none() {
            let (run_id, name) = match &ctx.run {
                Some(run) => (run.run_id.clone(), run.name.clone()),
                None => (String::new(), "Triggers".into()),
            };
            let skip = ctx
                .packets
                .skip_dialogs(ctx.host.clone(), ctx.client.clone(), run_id, name)
                .await
                .map_err(|e| runtime(format!("dialogs.skip(): {e:#}")))?;
            *ctx.dialogs.lock().unwrap() = Some(skip);
        }
        Ok(())
    })?;
    add_sync(lua, &dialogs, "is_skipping", ctx, |_, ctx, ()| Ok(ctx.dialogs.lock().unwrap().is_some()))?;
    api.set("dialogs", dialogs)
}

fn install_timespace(lua: &Lua, api: &Table, ctx: &Arc<Ctx>) -> LuaResult<()> {
    let timespace = lua.create_table()?;
    add(lua, &timespace, "enter", ctx, |lua, ctx, options: Option<Table>| async move {
        ctx.require(Permission::Packets)?;
        // The score of the last time-space, if its reward was never taken.
        ctx.score.lock().unwrap().take();
        let options: EnterOptions = match options {
            Some(table) => lua.from_value(Value::Table(table)).map_err(|e| runtime(format!("timespace.enter(): {e}")))?,
            None => EnterOptions::default(),
        };
        let window = seconds_option(options.timeout, TIME_SPACE_WINDOW);
        // Listening before walking: the window comes as soon as the walk ends on the stone.
        let mut listener = ctx.packets.listen(ctx.host.clone());
        let stone = match options.stone {
            Some(CellArg { x, y }) => Some(Position { x: coordinate(x)?, y: coordinate(y)? }),
            None => None,
        };
        if let Some(stone) = stone
            && walk_until(&ctx, stone, 0.0, WALK_TIMEOUT).await? != Walked::Arrived
        {
            return Ok(false);
        }
        let until = Instant::now() + window;
        let mut shown = next_received(&ctx, &mut listener, "rbr", (Instant::now() + TIME_SPACE_ASK_AGAIN).min(until)).await?;
        if shown.is_none() && stone.is_some() {
            // It stood there already, so the game did not ask: ask as it does.
            send(&ctx, "wreq").await?;
        }
        if shown.is_none() {
            shown = next_received(&ctx, &mut listener, "rbr", until).await?;
        }
        if shown.is_none() {
            return Ok(false);
        }
        drop(listener);
        let from = ctx.map().await?.id;
        // Watching for the offer to start before entering: it may come at once.
        if options.start.unwrap_or(true) {
            start_time_space(&ctx, true, None).await?;
        } else {
            ctx.starter.lock().unwrap().take();
        }
        Ok(send(&ctx, "wreq 1").await? && map_change(&ctx, from, TIME_SPACE_MOVE).await?)
    })?;
    add(lua, &timespace, "start", ctx, |_, ctx, timeout: Option<f64>| async move {
        ctx.require(Permission::Packets)?;
        start_time_space(&ctx, false, Some(seconds_option(timeout, Duration::ZERO))).await
    })?;
    add(lua, &timespace, "pull_levers", ctx, |lua, ctx, options: Option<Table>| async move {
        ctx.require(Permission::Packets)?;
        let options: LeverOptions = match options {
            Some(table) => lua.from_value(Value::Table(table)).map_err(|e| runtime(format!("timespace.pull_levers(): {e}")))?,
            None => LeverOptions::default(),
        };
        let levers: Vec<u16> = match options.vnum {
            OneOrMany::None => LEVERS.to_vec(),
            OneOrMany::One(vnum) => vec![vnum as u16],
            OneOrMany::Many(vnums) => vnums.into_iter().map(|vnum| vnum as u16).collect(),
        };
        let map = ctx.map().await?.id;
        let mut tries: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        let mut pulled = 0;
        loop {
            let here = ctx.player().await?.position;
            let lever = ctx
                .entities()
                .await?
                .into_iter()
                .filter_map(|entity| match entity {
                    Entity::Item(item) if levers.contains(&item.vnum) => Some(item),
                    _ => None,
                })
                .filter(|item| tries.get(&item.id).copied().unwrap_or(0) < LEVER_TRIES)
                .map(|item| (distance(here, item.position), item))
                .filter(|(far, _)| options.radius.is_none_or(|radius| f64::from(*far) <= radius))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, lever)) = lever else { break };
            *tries.entry(lever.id).or_default() += 1;
            if walk_until(&ctx, lever.position, 1.0, WALK_TIMEOUT).await? == Walked::MapChanged {
                break;
            }
            if pull_lever(&ctx, lever.id).await? {
                pulled += 1;
                // It may still be on the list as it was, until the server says otherwise.
                tries.insert(lever.id, LEVER_TRIES);
            }
            if ctx.map().await?.id != map {
                break;
            }
        }
        Ok(pulled)
    })?;
    add(lua, &timespace, "reward", ctx, |_, ctx, timeout: Option<f64>| async move {
        ctx.require(Permission::Packets)?;
        // The reward is there once the server sent the score; a portal step may have seen it.
        if ctx.score.lock().unwrap().take().is_none() {
            let wait = seconds_option(timeout, TIME_SPACE_SCORE);
            let mut listener = ctx.packets.listen(ctx.host.clone());
            if next_received(&ctx, &mut listener, "score", Instant::now() + wait).await?.is_none() {
                ctx.log(LogLevel::Warn, format!("No score came within {:.0} s: the time-space is not over", wait.as_secs_f64()));
                return Ok(false);
            }
        }
        send(&ctx, "rsel").await
    })?;
    add(lua, &timespace, "leave", ctx, |_, ctx, timeout: Option<f64>| async move {
        ctx.require(Permission::Packets)?;
        let from = ctx.map().await?.id;
        Ok(send(&ctx, "escape").await? && map_change(&ctx, from, seconds_option(timeout, TIME_SPACE_MOVE)).await?)
    })?;
    api.set("timespace", timespace)
}

// ---- all of it, and other characters -------------------------------------------------------------

/// What is about one client: the character, its map, bags, skills, companions and bot,
/// and looking around; with `own`, its packets, login and friends too. Without, it is what
/// `client()` gives for another character.
fn game_api(lua: &Lua, ctx: &Arc<Ctx>, own: bool) -> LuaResult<Table> {
    let api = lua.create_table()?;
    install_player(lua, &api, ctx)?;
    install_map(lua, &api, ctx)?;
    install_skills(lua, &api, ctx)?;
    install_inventory(lua, &api, ctx)?;
    install_companions(lua, &api, ctx)?;
    install_bot(lua, &api, ctx)?;
    install_queries(lua, &api, ctx)?;
    if own {
        install_packets(lua, &api, ctx)?;
        install_login(lua, &api, ctx)?;
        install_dialogs(lua, &api, ctx)?;
        install_timespace(lua, &api, ctx)?;
    }
    Ok(api)
}

/// The characters a macro plays: `party.<key>` for each of them (`party.self` where there are
/// none, as for the checks of triggers), `party.all()`, `party.member(key)`, `party.each(fn)`,
/// and `together(fn, …)` to do things at the same time.
fn install_team(lua: &Lua, globals: &Table, ctx: &Arc<Ctx>) -> LuaResult<()> {
    let names: std::collections::HashMap<String, String> =
        ctx.host.clients().into_iter().filter_map(|client| Some((client.id, client.game?.player.name))).collect();
    let roles: Vec<(String, Arc<Ctx>)> = match ctx.party.is_empty() {
        true => vec![("self".into(), ctx.clone())],
        false => ctx
            .party
            .iter()
            .map(|(role, client_id, link)| {
                let member = match *client_id == ctx.client_id {
                    true => ctx.clone(),
                    false => Arc::new(ctx.for_client(client_id.clone(), link.clone())),
                };
                (role.clone(), member)
            })
            .collect(),
    };
    let party = lua.create_table()?;
    let mut members: Vec<(String, Table)> = Vec::new();
    for (role, member) in roles {
        let table = game_api(lua, &member, false)?;
        table.set("character", role.as_str())?;
        table.set("client_id", member.client_id.as_str())?;
        table.set("name", names.get(&member.client_id).cloned())?;
        party.set(role.as_str(), table.clone())?;
        members.push((role, table));
    }

    let list: Vec<Table> = members.iter().map(|(_, table)| table.clone()).collect();
    let all = list.clone();
    party.set("all", lua.create_function(move |lua, ()| lua.create_sequence_from(all.clone()))?)?;
    party.set(
        "member",
        lua.create_function(move |_, role: String| match members.iter().find(|(known, _)| *known == role) {
            Some((_, table)) => Ok(table.clone()),
            None => Err(runtime(format!("this macro has no character '{role}'"))),
        })?,
    )?;
    add(lua, &party, "each", ctx, move |_, _, function: Function| {
        let list = list.clone();
        async move {
            futures_util::future::try_join_all(list.into_iter().map(|member| function.call_async::<()>(member))).await?;
            Ok(())
        }
    })?;
    globals.set("party", party)?;

    add(lua, globals, "together", ctx, |_, _, functions: Variadic<Function>| async move {
        futures_util::future::try_join_all(functions.iter().map(|function| function.call_async::<()>(()))).await?;
        Ok(())
    })
}

/// A character of this NosVibeBOT, as `clients()` lists them.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OtherClient {
    id: String,
    name: String,
    level: u8,
    map_id: u32,
    map_name: String,
    bot_running: bool,
}

fn install_party(lua: &Lua, globals: &Table, ctx: &Arc<Ctx>) -> LuaResult<()> {
    add_sync(lua, globals, "clients", ctx, |lua, ctx, ()| {
        ctx.require(Permission::Party)?;
        let clients: Vec<OtherClient> = ctx
            .host
            .clients()
            .into_iter()
            .filter_map(|client| {
                let game = client.game?;
                Some(OtherClient {
                    id: client.id,
                    name: game.player.name,
                    level: game.player.level,
                    map_id: game.map.id,
                    map_name: game.map.name,
                    bot_running: client.bot_running,
                })
            })
            .collect();
        to_lua(lua, &clients)
    })?;
    add_sync(lua, globals, "client", ctx, |lua, ctx, wanted: String| {
        ctx.require(Permission::Party)?;
        let found =
            ctx.host.clients().into_iter().find(|client| {
                client.id == wanted || client.game.as_ref().is_some_and(|game| game.player.name.eq_ignore_ascii_case(&wanted))
            });
        let Some(client) = found else { return Ok(Value::Nil) };
        let Some(link) = ctx.host.link(&client.id) else { return Ok(Value::Nil) };
        let other = Arc::new(ctx.for_client(client.id, link));
        Ok(Value::Table(game_api(lua, &other, false)?))
    })?;
    Ok(())
}
