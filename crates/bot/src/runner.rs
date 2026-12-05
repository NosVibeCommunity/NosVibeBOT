//! Plays a [`BotConfig`] on one game client: looks at the game a few times a second and
//! decides what the character does next.
//!
//! The bot only ever asks the game to do what a player would do with mouse and keyboard
//! (see `apps/dll/src/game/actions.hpp`); the game finds the ways and walks the character
//! into range by itself. So the bot gives an order, then watches what becomes of it.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use nosvibebot_configs::bot::{BotConfig, DropConfig, PointKind, Route, RoutePoint};
use nosvibebot_game::packets::{PacketDirection, PacketRule};
use nosvibebot_game::{
    Area, Bag, BagType, Companion, CompanionKind, Entity, EntityKey, EntityType, Item, Monster, Npc, Player, Position, Skill, SkillTarget,
};
use nosvibebot_gamefiles::{GameFiles, MapGrid, Spot};
use tokio::{
    sync::watch,
    time::{Instant, MissedTickBehavior, interval},
};

use super::{
    Directive, Holds,
    rules::{Fight, Situation, distance, may_attack, pick_target},
};
use nosvibebot_link::{CallFailure, ErrorCode, GameLink, api, call};

/// How often the bot looks at the game and decides.
const TICK: Duration = Duration::from_millis(200);
/// A walk is ordered again if the character has not moved for this long.
const WALK_RETRY: Duration = Duration::from_secs(1);
/// How often in a row the game may find no way to a point before the bot gives up.
const MAX_WALK_FAILURES: u32 = 5;
/// A kill point is done once no monster has been around it for this long.
const CLEAR_TIME: Duration = Duration::from_secs(1);
/// The shortest time between two casts.
const CAST_GAP: Duration = Duration::from_millis(500);
/// How long a cast gets to show up as a cooldown before the next skill is chosen.
const CAST_SETTLE: Duration = Duration::from_millis(900);
/// How long a pet's or partner's skill is passed over after it could not cast it.
const COMPANION_SKILL_RETRY: Duration = Duration::from_secs(2);
/// The shortest time between two uses of items.
const ITEM_GAP: Duration = Duration::from_secs(1);
/// How long an item is left alone after the game could not use it (none is left).
const ITEM_RETRY: Duration = Duration::from_secs(5);
/// How often the pets and the partner are told again whom to attack.
const COMPANION_ORDER_EVERY: Duration = Duration::from_secs(2);
/// "Enemies in range" counts at least this far, in cells, for skills with a short reach.
const MIN_REACH: f32 = 2.0;
/// A walk point the bot only passes through counts as reached this many cells before it,
/// so that the next walk is ordered while the character is still moving: about as far as
/// a character gets between two looks at the game.
const PASS_DISTANCE: f32 = 2.5;
/// How long the game gets to change the map once the character stands on a portal.
const PORTAL_TIME: Duration = Duration::from_secs(8);
/// Without a route, the character goes back once it is this far from where it started.
const HOLD_DISTANCE: f32 = 2.0;
/// How long the game gets to pick up an item before it is asked again, while the character
/// is still on its way.
const PICKUP_TIME: Duration = Duration::from_secs(4);
/// How long the server gets to answer once the character stands still: if the item still
/// lies there by then, the bot asks again, as a player clicking again would.
const PICKUP_ANSWER_TIME: Duration = Duration::from_millis(400);
/// How long the bot waits before asking again for an item the game would not go for.
const PICKUP_RETRY: Duration = Duration::from_secs(1);
/// How often the bot asks the game for one item before it leaves the item where it lies.
const MAX_PICKUP_TRIES: u32 = 6;
/// The pause between picking up one item and going for the next, in milliseconds: some
/// time from the first to the second, so the pickups do not come like clockwork.
const PICKUP_PAUSE_MS: (u64, u64) = (200, 500);
/// The Amulets of Return the bot looks for, in this order: the game's own and the one of
/// the item shop. Both lie in the etc bag, and neither is used up.
///
/// Using one takes two questions, each a box with Confirm and Cancel:
/// 1. "Use the item.", which the game asks itself (client 0.9.3.3263: `kUseItem` opens that
///    box instead of sending `u_i` for an item whose `item_data` byte 0x42 is set; its
///    Confirm sends `u_i 1 <character id> <bag> <slot> 0 0 `, the packet it built);
/// 2. "Would you like to return to the place …?", which the server asks with `rp <map> <x>
///    <y> #u_i^1^<character id>^<bag>^<slot>^1`; its Confirm sends that last word, and the
///    server answers with the dance (`delay 5000 7 #u_i^…^2`), whose bar the game fills by
///    itself, sending `#u_i^…^2` at its end.
///
/// The bot answers both as their Confirm does, and has the DLL drop `rp` meanwhile, so no
/// box is left on the screen.
const RETURN_AMULETS: [u32; 2] = [2071, 10011];
/// What the server asks before an Amulet of Return takes the character back.
const RETURN_QUESTION: &str = "rp";
/// How long the bot takes to answer the server's question, in milliseconds: about as long
/// as a click on Confirm.
const ANSWER_MS: (u64, u64) = (500, 1000);
/// How long the dance of an Amulet of Return gets to take the character away. A dance that
/// nothing hit is over by then: the character is where it saved its place, even if that is
/// where it danced.
const DANCE_TIME: Duration = Duration::from_secs(10);
/// How long the dance takes before the amulet takes the character anywhere (the server's
/// `delay 5000`): a move before that was a walk that broke it off.
const DANCE_LEAST: Duration = Duration::from_millis(4500);
/// How many dances may be broken off before the bot gives up on going back.
const MAX_DANCES: u32 = 8;

/// Starts a macro of the character by its id, for a point of a route. Answers what turns
/// true once the macro ended.
pub type MacroStarter = Arc<dyn Fn(&str) -> Result<watch::Receiver<bool>> + Send + Sync>;

/// Has the DLL drop the packets of these rules for the bot, in place of those it asked for
/// before (none: nothing). Whoever runs the bot drops the bot's rules once it stopped.
pub type PacketBlocker = Arc<dyn Fn(Vec<PacketRule>) -> Pin<Box<dyn Future<Output = Result<()>> + Send>> + Send + Sync>;

/// Runs the bot until it is done (the end of a route that does not repeat) or cannot go
/// on. `config` may change at any time; `report` is told what the bot is doing, in words.
/// `files` are the game's data files, where the cell grids of the maps are read from.
/// While a macro `holds` the bot, it does what the macro says; `macros` starts the macros of
/// route points; `blocker` hides from the game what the bot answers in its place.
pub async fn run(
    link: Arc<dyn GameLink>,
    files: Option<Arc<GameFiles>>,
    config: watch::Receiver<BotConfig>,
    holds: Holds,
    macros: MacroStarter,
    blocker: PacketBlocker,
    report: impl Fn(&str),
) -> Result<()> {
    let mut bot = Bot::new(link, files, holds, macros, blocker, report);
    let mut tick = interval(TICK);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let config = config.borrow().clone();
        if let Step::Finished = bot.step(&config).await? {
            return Ok(());
        }
    }
}

enum Step {
    Continue,
    Finished,
}

/// What the bot sees of the game at one moment.
struct World {
    player: Player,
    map_id: u32,
    /// The cells of the map's portals: a walk that ends on one goes through.
    portals: Vec<Area>,
    monsters: Vec<Monster>,
    /// The items lying on the map; only read when the bot picks items up.
    items: Vec<Item>,
    /// The character's own pets and partner.
    companions: Vec<Npc>,
    skills: Vec<Skill>,
    /// The pets and the partner with their skills; only read when the rotation has some.
    companion_skills: Vec<Companion>,
}

/// Where the bot stands on the map it is on.
struct Place {
    map_id: u32,
    /// The points of the route this progress is about; empty without a route.
    points: Vec<RoutePoint>,
    index: usize,
    /// The cell the bot is walking to for `points[index]`, once chosen.
    goal: Option<Position>,
    phase: Phase,
    walk: Walk,
    /// Where the character was when the bot came to this map.
    anchor: Position,
    /// Whether this round already waited for monsters at the first point.
    waited_for_monsters: bool,
}

enum Phase {
    Travel,
    /// At a kill point. `clear_since` is when its last monster was gone.
    Fight {
        clear_since: Option<Instant>,
    },
    Rest {
        until: Instant,
    },
    /// On a portal since then, waiting for the game to change the map.
    Portal {
        since: Instant,
    },
    /// Waiting for the macro of the point to end.
    Macro {
        done: watch::Receiver<bool>,
    },
    /// Past the last point: going back with an Amulet of Return.
    Return(Homing),
}

/// Going back with an Amulet of Return. The character dances a while before the amulet
/// takes it away; a monster's hit (or anything that moves it) breaks the dance off.
#[derive(Default)]
struct Homing {
    /// Since when the server is asking whether to go back, how long the bot takes to
    /// answer, and its answer.
    asked: Option<(Instant, Duration, String)>,
    dance: Option<Dance>,
    /// How many dances were broken off so far.
    broken: u32,
}

/// A dance that is going on: since when, where, and the character's HP when it began.
struct Dance {
    since: Instant,
    at: Position,
    hp: u32,
}

/// The walk the bot last ordered.
#[derive(Default)]
struct Walk {
    ordered: Option<Order>,
    failures: u32,
    /// The way to the goal, from the cell grid of the map.
    plan: Option<Plan>,
}

/// A walk the game was told to make.
struct Order {
    /// When, and where the character was then (or when it was last seen moving).
    at: Instant,
    from: Position,
    /// The cell it was sent to.
    to: Position,
}

/// How the character gets to a goal without walking into a wall: the game walks a short
/// straight way as it is told, but told to go far, it heads straight for the cell and
/// stops at the first wall. So it is sent to one turn of the way at a time.
struct Plan {
    goal: Position,
    /// The turns still ahead, the goal last; empty if the character is sent straight to
    /// the goal (the grid shows no way there, or the game would not walk to a turn).
    legs: VecDeque<Position>,
}

impl Plan {
    /// No turn of the way on a portal, which would take the character through it.
    fn new(grid: &MapGrid, here: Position, goal: Position, portals: &[Area]) -> Self {
        let on_portal = |(x, y): Spot| portals.iter().any(|area| area.contains(Position { x, y }));
        let legs = grid.way_avoiding(spot(here), spot(goal), on_portal).unwrap_or_default();
        Self { goal, legs: legs.into_iter().map(|(x, y)| Position { x, y }).collect() }
    }
}

fn spot(position: Position) -> Spot {
    (position.x, position.y)
}

/// The item the bot told the game to pick up.
struct Pickup {
    id: u32,
    at: Instant,
    tries: u32,
    /// The game would not go for it (no way there, say); asked again after `PICKUP_RETRY`.
    refused: bool,
    /// How long after it is gone the bot goes for another item.
    pause: Duration,
    /// When the bot first saw it gone.
    gone: Option<Instant>,
}

/// A skill the bot told the game to cast.
struct Cast {
    /// The pet or the partner; the character when absent.
    caster: Option<CompanionKind>,
    vnum: u32,
    at: Instant,
}

#[derive(PartialEq, Eq, Hash)]
enum RuleKey {
    /// A skill, and who casts it.
    Skill(Option<CompanionKind>, u32),
    Item(u32),
}

/// The skill of the rotation to cast now, and who casts it.
struct Choice<'a> {
    caster: Option<CompanionKind>,
    skill: &'a Skill,
    /// The key of the pet or partner it is on.
    slot: u8,
}

struct Bot<R> {
    link: Arc<dyn GameLink>,
    holds: Holds,
    macros: MacroStarter,
    blocker: PacketBlocker,
    /// Whether the DLL drops the server's question of an Amulet of Return for the bot.
    hides_question: bool,
    /// Whether a macro held the bot when it last looked.
    was_held: bool,
    /// Told by a macro to fight: since when nothing was left to fight or pick up.
    clear_since: Option<Instant>,
    files: Option<Arc<GameFiles>>,
    /// The cell grid of the map `grid_map`, if the game files have it.
    grid: Option<Arc<MapGrid>>,
    grid_map: Option<u32>,
    report: R,
    /// What `report` was last told.
    said: String,
    random: Random,
    place: Option<Place>,
    /// Id of the monster being attacked.
    target: Option<u32>,
    companions_ordered: Option<Instant>,
    /// The cast that has not shown up as a cooldown yet.
    cast: Option<Cast>,
    last_cast: Option<Instant>,
    /// Skills of the pet or the partner it could not cast, and until when they are passed over.
    skills_on_hold: HashMap<RuleKey, Instant>,
    last_item: Option<Instant>,
    /// When each rule was last applied, for `Condition::Every`.
    used: HashMap<RuleKey, Instant>,
    /// Items the game could not use, and until when they are left alone.
    items_on_hold: HashMap<u32, Instant>,
    pickup: Option<Pickup>,
    /// Items on this map the game could not pick up, which the bot leaves where they lie.
    unreachable_items: HashSet<u32>,
    /// The map `unreachable_items` are on.
    items_map: u32,
}

impl<R: Fn(&str)> Bot<R> {
    fn new(
        link: Arc<dyn GameLink>,
        files: Option<Arc<GameFiles>>,
        holds: Holds,
        macros: MacroStarter,
        blocker: PacketBlocker,
        report: R,
    ) -> Self {
        Self {
            link,
            holds,
            macros,
            blocker,
            hides_question: false,
            was_held: false,
            clear_since: None,
            files,
            grid: None,
            grid_map: None,
            report,
            said: String::new(),
            random: Random::new(),
            place: None,
            target: None,
            companions_ordered: None,
            cast: None,
            last_cast: None,
            skills_on_hold: HashMap::new(),
            last_item: None,
            used: HashMap::new(),
            items_on_hold: HashMap::new(),
            pickup: None,
            unreachable_items: HashSet::new(),
            items_map: 0,
        }
    }

    async fn step(&mut self, own: &BotConfig) -> Result<Step> {
        let (holder, directive, held_config) = {
            let control = self.holds.lock().unwrap();
            (control.holders.first().map(|(_, name)| name.clone()), control.directive, control.config.clone())
        };
        let config = held_config.as_ref().unwrap_or(own);
        if let Some(name) = holder
            && !directive.plays_route()
        {
            // The macro may want the server's question of an Amulet of Return to show.
            if self.hides_question {
                self.hide_question(false).await;
            }
            self.was_held = true;
            return self.directed(config, directive, &name).await;
        }
        self.clear_since = None;
        if std::mem::take(&mut self.was_held) {
            // The macro may have taken the character anywhere: start over from where it is,
            // unless the bot was waiting for that macro at a point of its route.
            let waited = matches!(self.place.as_ref().map(|place| &place.phase), Some(Phase::Macro { .. }));
            if !waited {
                self.place = None;
            }
            self.pickup = None;
        }
        let Some(world) = self.observe(config).await? else {
            self.place = None;
            self.say("Waiting for a character to enter the game");
            return Ok(Step::Continue);
        };
        if world.player.hp.percent == 0 {
            // Whatever it was doing is over; it starts again from where it is revived.
            self.place = None;
            self.target = None;
            self.say("Waiting for the character to be revived");
            return Ok(Step::Continue);
        }

        // Nothing may break off the dance of an Amulet of Return, nor come between using it
        // and the answer to the server's question: no item, no walk to a drop.
        let phase = self.place.as_ref().map(|place| &place.phase);
        let dancing = matches!(phase, Some(Phase::Return(Homing { dance: Some(_), .. } | Homing { asked: Some(_), .. })));
        let busy = dancing || matches!(phase, Some(Phase::Portal { .. } | Phase::Macro { .. }));
        if !dancing {
            self.use_items(config, &world).await?;
        }

        if let Some(drops) = &config.drops
            && !busy
            && self.pick_up(config, drops, &world).await?
        {
            return Ok(Step::Continue);
        }

        let route = config.routes.iter().find(|route| route.map_id == world.map_id && !route.points.is_empty());
        let points = route.map(|route| route.points.as_slice()).unwrap_or_default();
        let mut place = match self.place.take() {
            Some(place) if place.map_id == world.map_id && place.points == points => place,
            // The Amulet of Return took the character to another map: a route walked once is done.
            Some(Place { map_id, phase: Phase::Return(Homing { dance: Some(_), .. }), .. })
                if map_id != world.map_id
                    && config.routes.iter().find(|route| route.map_id == map_id).is_some_and(|route| !route.repeat) =>
            {
                return Ok(Step::Finished);
            }
            // A new map, or a route that was edited: start over.
            _ => {
                self.target = None;
                Place::start(&world, points)
            }
        };
        if self.grid_map != Some(world.map_id) {
            self.grid_map = Some(world.map_id);
            self.grid = self.load_grid(world.map_id).await;
        }
        if self.hides_question && !matches!(place.phase, Phase::Return(_)) {
            self.hide_question(false).await;
        }
        let step = match route {
            Some(route) => self.follow(config, route, &world, &mut place).await,
            None => self.hold(config, &world, &mut place).await.map(|()| Step::Continue),
        };
        self.place = Some(place);
        step
    }

    /// What a macro that has the bot has it do: what it helps with (using items, fighting and
    /// picking up around the character), or fighting where the character is until nothing is
    /// left.
    async fn directed(&mut self, config: &BotConfig, directive: Directive, macro_name: &str) -> Result<Step> {
        let Some(world) = self.observe(config).await? else {
            self.say("Waiting for a character to enter the game");
            return Ok(Step::Continue);
        };
        if world.player.hp.percent == 0 {
            self.target = None;
            self.say("Waiting for the character to be revived");
            return Ok(Step::Continue);
        }
        let help = directive.help;
        if help.items {
            self.use_items(config, &world).await?;
        }

        let radius = match directive.fight {
            Some(radius) => Some(radius.unwrap_or(config.combat.radius)),
            None if help.fight => Some(config.combat.radius),
            None => None,
        };
        if let Some(radius) = radius {
            let here = world.player.position;
            let enemies = enemies_within(config, &world, here, f32::from(radius));
            if !enemies.is_empty() {
                self.clear_since = None;
                self.holds.lock().unwrap().settled = false;
                return self.fight(config, &world, &enemies).await.map(|()| Step::Continue);
            }
        }
        self.target = None;
        if (directive.fight.is_some() || help.pick_up)
            && let Some(drops) = &config.drops
            && self.pick_up(config, drops, &world).await?
        {
            self.clear_since = None;
            return Ok(Step::Continue);
        }
        self.pickup = None;
        if directive.fight.is_none() {
            self.clear_since = None;
            let doing: Vec<&str> = [(help.items, "using items"), (help.fight, "fighting around"), (help.pick_up, "picking up")]
                .into_iter()
                .filter_map(|(on, what)| on.then_some(what))
                .collect();
            let doing = if doing.is_empty() { "doing nothing by itself".to_owned() } else { doing.join(", ") };
            self.say(&format!("Helping the macro '{macro_name}': {doing}"));
            return Ok(Step::Continue);
        }
        if self.clear_since.get_or_insert_with(Instant::now).elapsed() >= CLEAR_TIME {
            self.holds.lock().unwrap().settled = true;
            self.say(&format!("Nothing left to fight here (macro '{macro_name}')"));
        } else {
            self.say(&format!("Fighting here for the macro '{macro_name}'"));
        }
        Ok(Step::Continue)
    }

    /// The cell grid of a map from the game files; `None` if they cannot be read.
    async fn load_grid(&self, map_id: u32) -> Option<Arc<MapGrid>> {
        let files = self.files.clone()?;
        match tokio::task::spawn_blocking(move || files.grid(map_id)).await {
            Ok(Ok(grid)) => grid.map(Arc::new),
            Ok(Err(e)) => {
                tracing::warn!("cannot read the cells of map {map_id}: {e}");
                None
            }
            Err(_) => None,
        }
    }

    /// Reads the game; `None` while no character is in it.
    async fn observe(&self, config: &BotConfig) -> Result<Option<World>> {
        let Some(player) = lenient(call::<api::player::Get>(self.link.as_ref(), ()).await)? else { return Ok(None) };
        let Some(map) = lenient(call::<api::map::Get>(self.link.as_ref(), ()).await)? else { return Ok(None) };

        let mut kinds = vec![EntityType::Monster, EntityType::Npc];
        if config.drops.is_some() {
            kinds.push(EntityType::Item);
        }
        let kinds = api::entities::ListParams { types: Some(kinds) };
        let entities = lenient(call::<api::entities::List>(self.link.as_ref(), kinds).await)?.unwrap_or_default();
        let (mut monsters, mut items, mut companions) = (Vec::new(), Vec::new(), Vec::new());
        for entity in entities {
            match entity {
                Entity::Monster(monster) => monsters.push(monster),
                Entity::Item(item) => items.push(item),
                Entity::Npc(npc) if npc.owner_id == Some(player.id) && (npc.is_pet || npc.is_partner) => companions.push(npc),
                _ => {}
            }
        }
        let skills = match config.skills.is_empty() {
            true => Vec::new(),
            false => lenient(call::<api::skills::List>(self.link.as_ref(), ()).await)?.unwrap_or_default(),
        };
        let companion_skills = match config.skills.iter().any(|rule| rule.enabled && rule.caster.is_some()) {
            false => Vec::new(),
            true => lenient(call::<api::companions::List>(self.link.as_ref(), ()).await)?.unwrap_or_default(),
        };
        let portals = map.portals.iter().map(|portal| portal.area).collect();
        Ok(Some(World { player, map_id: map.id, portals, monsters, items, companions, skills, companion_skills }))
    }

    /// Uses the first item whose rule applies now.
    async fn use_items(&mut self, config: &BotConfig, world: &World) -> Result<()> {
        if self.last_item.is_some_and(|at| at.elapsed() < ITEM_GAP) {
            return Ok(());
        }
        let companions: Vec<&Npc> = world.companions.iter().collect();
        // A rule without conditions would use up the item as fast as the game allows.
        for rule in config.items.iter().filter(|rule| rule.enabled && !rule.conditions.is_empty()) {
            if self.items_on_hold.get(&rule.vnum).is_some_and(|until| Instant::now() < *until) {
                continue;
            }
            let since_last_use = self.used.get(&RuleKey::Item(rule.vnum)).map(Instant::elapsed);
            let situation = Situation { player: &world.player, companions: &companions, since_last_use, fight: None };
            if !situation.allows(&rule.conditions, rule.matching) {
                continue;
            }
            let params = api::inventory::UseParams { vnum: rule.vnum };
            match lenient(call::<api::inventory::Use>(self.link.as_ref(), params).await)? {
                Some(()) => {
                    let now = Instant::now();
                    self.used.insert(RuleKey::Item(rule.vnum), now);
                    self.last_item = Some(now);
                    return Ok(());
                }
                None => {
                    self.items_on_hold.insert(rule.vnum, Instant::now() + ITEM_RETRY);
                }
            }
        }
        Ok(())
    }

    /// Goes for the nearest item the drop config wants, if there is one and nothing comes
    /// first. Answers whether the bot is busy with an item, so does nothing else this time.
    async fn pick_up(&mut self, config: &BotConfig, drops: &DropConfig, world: &World) -> Result<bool> {
        if self.items_map != world.map_id {
            self.items_map = world.map_id;
            self.unreachable_items.clear();
            self.pickup = None;
        }
        let here = world.player.position;
        if !drops.during_fight && !enemies_around(config, world, here).is_empty() {
            return Ok(false);
        }

        let me = world.player.id;
        let wanted = |item: &&Item| {
            drops.wants(u32::from(item.vnum))
                && (drops.others || item.owner_id.is_none_or(|owner| owner == me))
                && !self.unreachable_items.contains(&item.id)
                && distance(item.position, here) <= f32::from(drops.radius)
        };
        let nearest = world.items.iter().filter(wanted).min_by(|a, b| distance(a.position, here).total_cmp(&distance(b.position, here)));
        let Some(item) = nearest else {
            self.pickup = None;
            return Ok(false);
        };
        self.say(&format!("Picking up {}", item.name));

        // The game is still on its way to the item it was asked for.
        let tries = match &mut self.pickup {
            Some(pickup) if pickup.id == item.id => {
                // Arrived (or never had to walk) and the item is still there: the `get` did
                // not happen, so there is no point in waiting out the walk's time.
                let waited = pickup.at.elapsed();
                let stopped = world.player.destination.is_none() && waited >= PICKUP_ANSWER_TIME;
                let pending = match pickup.refused {
                    true => waited < PICKUP_RETRY,
                    false => waited < PICKUP_TIME && !stopped,
                };
                if pending {
                    return Ok(true);
                }
                if pickup.tries >= MAX_PICKUP_TRIES {
                    self.unreachable_items.insert(item.id);
                    self.pickup = None;
                    return Ok(true);
                }
                pickup.tries
            }
            // The last item was just picked up: a moment before the next, as a player would.
            Some(pickup) => {
                if pickup.gone.get_or_insert_with(Instant::now).elapsed() < pickup.pause {
                    return Ok(true);
                }
                0
            }
            None => 0,
        };
        self.target = None;
        let params = api::player::PickUpParams { id: item.id };
        // Refused (no way there, say) counts as a try too: an item the game never goes for
        // is left where it lies after a few, instead of being asked for on every look.
        let refused = lenient(call::<api::player::PickUp>(self.link.as_ref(), params).await)?.is_none();
        let (least, most) = PICKUP_PAUSE_MS;
        let pause = Duration::from_millis(least + self.random.below(most - least + 1));
        self.pickup = Some(Pickup { id: item.id, at: Instant::now(), tries: tries + 1, refused, pause, gone: None });
        Ok(true)
    }

    /// Takes the next step along a route.
    async fn follow(&mut self, config: &BotConfig, route: &Route, world: &World, place: &mut Place) -> Result<Step> {
        let point = route.points[place.index].clone();
        let cell = Position { x: point.x, y: point.y };
        let label = format!("point {} of {}", place.index + 1, route.points.len());

        match &mut place.phase {
            Phase::Rest { until } => {
                if Instant::now() >= *until {
                    place.advance(route);
                } else {
                    self.say(&format!("Waiting at {label}"));
                }
            }
            Phase::Portal { since } => {
                // The game asks for the other map by itself when a walk ends on a portal;
                // once it is there, the bot starts over with the route of that map.
                ensure!(since.elapsed() < PORTAL_TIME, "the portal at {label} ({}, {}) did not lead to another map", cell.x, cell.y);
                self.say(&format!("Going through the portal at {label}"));
            }
            Phase::Return(_) => return self.go_back(config, route, world, place).await,
            Phase::Macro { done } => {
                // A macro that was stopped drops its end of the channel.
                if *done.borrow() || done.has_changed().is_err() {
                    return Ok(place.leave(route));
                }
                self.say(&format!("Waiting for the macro at {label}"));
            }
            Phase::Travel => {
                let goal = *place.goal.get_or_insert_with(|| self.goal_of(&point, route));
                let waits = place.index == 0 && route.wait_for_monsters && !place.waited_for_monsters;
                // Nothing to do at the point: no need to come to a halt on it.
                // The amulet is used standing still, so the last point is walked onto then.
                let passing = point.kind == PointKind::Walk
                    && !waits
                    && !place.returns(route)
                    && place.rest_after(route).is_some_and(|rest| rest == 0);
                let here = world.player.position;
                // Close by, but with a wall in between, is not there yet.
                if here != goal && !(passing && distance(here, goal) <= PASS_DISTANCE && self.in_sight(here, goal)) {
                    return self.head_for(route, world, place).await;
                }

                if waits && enemies_around(config, world, cell).is_empty() {
                    self.say("Waiting for monsters at the first point");
                    return Ok(Step::Continue);
                }
                place.waited_for_monsters = true;
                match point.kind {
                    PointKind::Kill => place.phase = Phase::Fight { clear_since: None },
                    PointKind::Portal => place.phase = Phase::Portal { since: Instant::now() },
                    PointKind::Macro => {
                        let id = point.macro_id.as_deref().with_context(|| format!("{label} says to run a macro, but not which"))?;
                        let done = (self.macros)(id).with_context(|| format!("cannot run the macro of {label}"))?;
                        self.say(&format!("Running the macro at {label}"));
                        place.phase = Phase::Macro { done };
                    }
                    PointKind::Walk => {
                        if let Step::Finished = place.leave(route) {
                            return Ok(Step::Finished);
                        }
                        if let Phase::Travel = place.phase {
                            // On to the next point at once, without standing still in between.
                            return self.head_for(route, world, place).await;
                        }
                    }
                }
            }
            Phase::Fight { clear_since } => {
                let enemies = enemies_around(config, world, cell);
                if enemies.is_empty() {
                    self.target = None;
                    if clear_since.get_or_insert_with(Instant::now).elapsed() >= CLEAR_TIME {
                        return Ok(place.leave(route));
                    }
                    self.say(&format!("Nothing left at {label}"));
                } else {
                    *clear_since = None;
                    self.fight(config, world, &enemies).await?;
                }
            }
        }
        Ok(Step::Continue)
    }

    /// The cell to walk to for a point: one near it if the route says so. A portal only
    /// works from the cells right around it, so it is walked onto exactly.
    fn goal_of(&mut self, point: &RoutePoint, route: &Route) -> Position {
        let cell = Position { x: point.x, y: point.y };
        match point.kind {
            PointKind::Portal => cell,
            PointKind::Walk | PointKind::Kill | PointKind::Macro => self.random.near(cell, route.randomize, self.grid.as_deref()),
        }
    }

    /// Walks towards the point the route is at.
    async fn head_for(&mut self, route: &Route, world: &World, place: &mut Place) -> Result<Step> {
        let point = route.points[place.index].clone();
        let cell = Position { x: point.x, y: point.y };
        let label = format!("point {} of {}", place.index + 1, route.points.len());
        let goal = *place.goal.get_or_insert_with(|| self.goal_of(&point, route));

        self.say(&format!("Walking to {label}"));
        let found = self.walk(goal, world, &mut place.walk, route.walk_with_companions).await?;
        if found == Some(false) && goal != cell {
            // The random cell cannot be reached; the point itself should be.
            place.goal = Some(cell);
        } else if place.walk.failures >= MAX_WALK_FAILURES {
            bail!("the game finds no way to {label} ({}, {})", cell.x, cell.y);
        }
        Ok(Step::Continue)
    }

    /// Past the last point: uses an Amulet of Return and waits while the character dances. If
    /// the dance is broken off, the bot fights what is around, then dances again.
    async fn go_back(&mut self, config: &BotConfig, route: &Route, world: &World, place: &mut Place) -> Result<Step> {
        let Phase::Return(homing) = &mut place.phase else { return Ok(Step::Continue) };
        let here = world.player.position;
        let hp = world.player.hp.current.unwrap_or(u32::from(world.player.hp.percent));
        if let Some(dance) = &homing.dance {
            // Taken back to where the character saved its place: it does not move while it
            // dances, and at the end of the dance the amulet moves it by any distance; or the
            // dance ran to its end unhit, on the very cell it was saved at. (On another map the bot starts over
            // with the route of that map, or is done; see `step`.)
            let (hit, moved, danced) = (hp < dance.hp, here != dance.at, dance.since.elapsed());
            // (A move at the end of the dance is the amulet's, also if something hits the
            // character where it arrives: a dance that was broken off moves nobody.)
            if (moved && danced >= DANCE_LEAST) || (!hit && !moved && danced >= DANCE_TIME) {
                if !route.repeat {
                    return Ok(Step::Finished);
                }
                *place = Place::start(world, &route.points);
                return Ok(Step::Continue);
            }
            if !hit && !moved {
                self.say("Dancing with the Amulet of Return");
                return Ok(Step::Continue);
            }
            // Hit, or walked off before the amulet could take it: broken off.
            homing.dance = None;
            homing.broken += 1;
            ensure!(homing.broken < MAX_DANCES, "the Amulet of Return did not take the character back after {MAX_DANCES} dances");
        }
        if homing.broken > 0 {
            let enemies = enemies_around(config, world, here);
            if !enemies.is_empty() {
                return self.fight(config, world, &enemies).await.map(|()| Step::Continue);
            }
        }
        self.target = None;
        if world.player.destination.is_some() {
            self.say("Stopping to use the Amulet of Return");
            return Ok(Step::Continue);
        }
        if let Some((since, after, answer)) = &homing.asked {
            if since.elapsed() < *after {
                return Ok(Step::Continue);
            }
            // The server's question, answered as its Confirm does: the dance begins.
            if self.send(answer.clone()).await? {
                homing.dance = Some(Dance { since: Instant::now(), at: here, hp });
                self.say("Dancing with the Amulet of Return");
            }
            homing.asked = None;
            return Ok(Step::Continue);
        }

        let bags = lenient(call::<api::inventory::Get>(self.link.as_ref(), ()).await)?.unwrap_or_default();
        let Some((bag, slot)) = amulet_in(&bags) else {
            let [own, shop] = RETURN_AMULETS;
            bail!("the character has no Amulet of Return ({own} or {shop}) in its etc bag to go back with");
        };
        if !self.hides_question {
            self.hide_question(true).await;
        }
        // The game's own question, answered as its Confirm does: word for word what the
        // game builds (with the space at the end), `u_i <entity type, 1 for a player>
        // <character id> <bag> <slot> 0 0`.
        let me = world.player.id;
        if self.send(format!("u_i 1 {me} {bag} {slot} 0 0 ")).await? {
            let (least, most) = ANSWER_MS;
            let after = Duration::from_millis(least + self.random.below(most - least + 1));
            homing.asked = Some((Instant::now(), after, format!("#u_i^1^{me}^{bag}^{slot}^1")));
            self.say("Using the Amulet of Return");
        }
        Ok(Step::Continue)
    }

    /// Sends a packet to the server as if the game had built it; false if the game could not.
    async fn send(&self, text: String) -> Result<bool> {
        let params = api::packets::InjectParams { direction: PacketDirection::Sent, text };
        Ok(lenient(call::<api::packets::Inject>(self.link.as_ref(), params).await)?.is_some())
    }

    /// Has the DLL drop the server's question of an Amulet of Return, or no longer. If it
    /// cannot, the box shows and is left on the screen, which does not stop the bot.
    async fn hide_question(&mut self, hide: bool) {
        let rules = match hide {
            true => vec![PacketRule { direction: PacketDirection::Received, header: RETURN_QUESTION.into() }],
            false => Vec::new(),
        };
        match (self.blocker)(rules).await {
            Ok(()) => self.hides_question = hide,
            // Asked again with the next step.
            Err(e) => tracing::warn!("the bot cannot have the game drop '{RETURN_QUESTION}' or no longer: {e:#}"),
        }
    }

    /// Without a route: fights what comes near the place the character started at.
    async fn hold(&mut self, config: &BotConfig, world: &World, place: &mut Place) -> Result<()> {
        let enemies = enemies_around(config, world, place.anchor);
        if !enemies.is_empty() {
            place.walk = Walk::default();
            return self.fight(config, world, &enemies).await;
        }
        self.target = None;
        if distance(world.player.position, place.anchor) > HOLD_DISTANCE {
            self.say("Going back to where it started");
            self.walk(place.anchor, world, &mut place.walk, false).await?;
        } else {
            self.say("Waiting for monsters (this map has no route)");
        }
        Ok(())
    }

    /// Orders a walk towards `goal` unless the last order is still being carried out: to the
    /// next turn of the way the cell grid of the map shows, or straight to `goal` without
    /// one. Answers whether the game found a way to `goal`, if it was asked.
    async fn walk(&mut self, goal: Position, world: &World, walk: &mut Walk, with_companions: bool) -> Result<Option<bool>> {
        let here = world.player.position;
        let mut hop = self.hop(goal, here, walk, &world.portals);
        if let Some(order) = &mut walk.ordered
            && order.to == hop
        {
            if order.at.elapsed() < WALK_RETRY {
                return Ok(None);
            }
            if order.from != here {
                // On its way; look again in a moment.
                (order.at, order.from) = (Instant::now(), here);
                return Ok(None);
            }
            // It stands where it stood: something put it off the way (a fight, an item it
            // went for), or the game did not walk. A way from where it stands, then.
            walk.plan = None;
            hop = self.hop(goal, here, walk, &world.portals);
        }

        let cell = api::Cell { x: hop.x, y: hop.y };
        let found = lenient(call::<api::player::Walk>(self.link.as_ref(), cell).await)?;
        if with_companions {
            lenient(call::<api::companions::Walk>(self.link.as_ref(), cell).await)?;
        }
        walk.ordered = Some(Order { at: Instant::now(), from: here, to: hop });
        if hop != goal {
            if found == Some(false)
                && let Some(plan) = &mut walk.plan
            {
                // The game will not walk to a turn the grid shows: straight to the goal, as
                // without a grid, and at once.
                plan.legs.clear();
                walk.ordered = None;
            }
            return Ok(None);
        }
        match found {
            Some(true) => walk.failures = 0,
            Some(false) => walk.failures += 1,
            None => {}
        }
        Ok(found)
    }

    /// Where to send the character next on its way to `goal`: the next turn of the way
    /// across the cell grid of the map, or `goal` itself if there is no grid or no way.
    fn hop(&self, goal: Position, here: Position, walk: &mut Walk, portals: &[Area]) -> Position {
        let Some(grid) = self.grid.as_deref() else { return goal };
        let plan = match &mut walk.plan {
            Some(plan) if plan.goal == goal => plan,
            plan => plan.insert(Plan::new(grid, here, goal, portals)),
        };
        // Past the turns it is at, or nearly at with the one after in sight: on to the
        // next without coming to a halt.
        while let [next, after, ..] = plan.legs.make_contiguous() {
            let (next, after) = (*next, *after);
            if here == next || (distance(here, next) <= PASS_DISTANCE && grid.in_sight(spot(here), spot(after))) {
                plan.legs.pop_front();
            } else {
                break;
            }
        }
        plan.legs.front().copied().unwrap_or(goal)
    }

    /// Whether the character can walk straight from `from` to `to`, as far as the cell grid
    /// of the map shows; without one, it is taken that it can.
    fn in_sight(&self, from: Position, to: Position) -> bool {
        self.grid.as_deref().is_none_or(|grid| grid.in_sight(spot(from), spot(to)))
    }

    /// Attacks one of `enemies`: keeps the monster it is on, or picks the next one, and
    /// casts the first skill of the rotation that is ready.
    async fn fight(&mut self, config: &BotConfig, world: &World, enemies: &[&Monster]) -> Result<()> {
        let kept = self.target.and_then(|id| enemies.iter().copied().find(|monster| monster.id == id));
        let target = match kept {
            Some(target) => target,
            None => {
                let Some(target) = pick_target(&config.combat, enemies, world.player.position) else { return Ok(()) };
                self.target = Some(target.id);
                self.companions_ordered = None;
                self.cast = None;
                target
            }
        };
        let key = EntityKey { kind: EntityType::Monster, id: target.id };
        self.say(&format!("Attacking {} ({} around)", target.name, enemies.len()));

        if config.combat.attack_with_companions && self.companions_ordered.is_none_or(|at| at.elapsed() >= COMPANION_ORDER_EVERY) {
            lenient(call::<api::companions::Attack>(self.link.as_ref(), key).await)?;
            self.companions_ordered = Some(Instant::now());
        }

        // One skill at a time: a new order would replace the one the game is carrying out.
        if let Some(cast) = &self.cast {
            let happened = skills_of(world, cast.caster)
                .is_some_and(|(skills, _)| skills.iter().any(|(skill, _)| skill.vnum == cast.vnum && skill.cooldown.is_some()));
            if !happened && cast.at.elapsed() < CAST_SETTLE {
                return Ok(());
            }
            self.cast = None;
        }
        if self.last_cast.is_some_and(|at| at.elapsed() < CAST_GAP) {
            return Ok(());
        }
        let Some(choice) = self.next_skill(config, world, enemies, target) else { return Ok(()) };
        let (caster, vnum) = (choice.caster, choice.skill.vnum);

        let cast = match caster {
            None => {
                let params = api::skills::UseParams {
                    cast_id: choice.skill.cast_id,
                    target: (choice.skill.target != Some(SkillTarget::Caster)).then_some(key),
                    select: config.combat.select_target,
                };
                lenient(call::<api::skills::Use>(self.link.as_ref(), params).await)?
            }
            Some(companion) => {
                let at_others = matches!(choice.skill.target, Some(SkillTarget::Entity | SkillTarget::SelfOrEntity));
                // Selecting is the character's business: the companion is only given the target.
                let params =
                    api::companions::UseSkillParams { companion, slot: choice.slot, target: at_others.then_some(key), select: false };
                lenient(call::<api::companions::UseSkill>(self.link.as_ref(), params).await)?
            }
        };
        match (cast, caster) {
            (Some(()), _) => {
                let now = Instant::now();
                self.used.insert(RuleKey::Skill(caster, vnum), now);
                self.cast = Some(Cast { caster, vnum, at: now });
                self.last_cast = Some(now);
            }
            // The monster is gone, or the game is busy: look again.
            (None, None) => self.target = None,
            // The companion could not cast it now: go on with the rest of the rotation.
            (None, Some(_)) => {
                self.skills_on_hold.insert(RuleKey::Skill(caster, vnum), Instant::now() + COMPANION_SKILL_RETRY);
            }
        }
        Ok(())
    }

    /// The first skill of the rotation that is ready and whose conditions hold, whoever of
    /// the character, its pet and its partner casts it.
    fn next_skill<'a>(&self, config: &BotConfig, world: &'a World, enemies: &[&Monster], target: &Monster) -> Option<Choice<'a>> {
        let companions: Vec<&Npc> = world.companions.iter().collect();
        config.skills.iter().filter(|rule| rule.enabled).find_map(|rule| {
            let key = RuleKey::Skill(rule.caster, rule.vnum);
            if self.skills_on_hold.get(&key).is_some_and(|until| Instant::now() < *until) {
                return None;
            }
            // A pet or partner that is not out casts nothing.
            let (skills, caster) = skills_of(world, rule.caster)?;
            // A skill cast on a place needs a click on the map, which the bot cannot give.
            let usable = |(skill, _): &(&Skill, u8)| {
                skill.vnum == rule.vnum
                    && skill.castable
                    && skill.cooldown.is_none()
                    && skill.target.is_some_and(|target| target != SkillTarget::Cell)
            };
            let (skill, slot) = skills.into_iter().find(usable)?;
            let reach = f32::from(skill.range).max(MIN_REACH);
            let in_reach = |monster: &&&Monster| distance(monster.position, caster) <= reach;
            let situation = Situation {
                player: &world.player,
                companions: &companions,
                since_last_use: self.used.get(&key).map(Instant::elapsed),
                fight: Some(Fight { enemies_in_reach: enemies.iter().filter(in_reach).count(), target_hp: target.hp.percent }),
            };
            situation.allows(&rule.conditions, rule.matching).then_some(Choice { caster: rule.caster, skill, slot })
        })
    }

    /// Reports what the bot is doing, if that changed.
    fn say(&mut self, activity: &str) {
        if self.said != activity {
            self.said = activity.to_owned();
            (self.report)(activity);
        }
    }
}

impl Place {
    /// Begins at the point of the route nearest to the character.
    fn start(world: &World, points: &[RoutePoint]) -> Self {
        let here = world.player.position;
        let from = |point: &RoutePoint| distance(Position { x: point.x, y: point.y }, here);
        let nearest = (0..points.len()).min_by(|a, b| from(&points[*a]).total_cmp(&from(&points[*b])));
        Self {
            map_id: world.map_id,
            points: points.to_vec(),
            index: nearest.unwrap_or(0),
            goal: None,
            phase: Phase::Travel,
            walk: Walk::default(),
            anchor: here,
            waited_for_monsters: false,
        }
    }

    /// How long the route rests at the current point, in milliseconds; `None` if the
    /// route ends there.
    fn rest_after(&self, route: &Route) -> Option<u64> {
        let last = self.index + 1 == route.points.len();
        if last && !route.repeat && !route.return_amulet {
            return None;
        }
        Some(u64::from(route.wait_at_point_ms) + if last { u64::from(route.wait_at_end_ms) } else { 0 })
    }

    /// Done with the current point: rests there if the route says so, then goes on.
    fn leave(&mut self, route: &Route) -> Step {
        match self.rest_after(route) {
            None => return Step::Finished,
            Some(0) => self.advance(route),
            Some(rest) => self.phase = Phase::Rest { until: Instant::now() + Duration::from_millis(rest) },
        }
        Step::Continue
    }

    /// Whether the route goes back with an Amulet of Return once it is done with the
    /// current point.
    fn returns(&self, route: &Route) -> bool {
        route.return_amulet && self.index + 1 == route.points.len()
    }

    fn advance(&mut self, route: &Route) {
        self.goal = None;
        self.walk = Walk::default();
        if self.returns(route) {
            self.phase = Phase::Return(Homing::default());
            return;
        }
        self.index = (self.index + 1) % self.points.len();
        self.phase = Phase::Travel;
        if self.index == 0 {
            self.waited_for_monsters = false;
        }
    }
}

/// The skills of the character, or of its pet or partner, with the keys a companion's are
/// on, and where the caster stands; `None` while that companion is not out.
fn skills_of(world: &World, caster: Option<CompanionKind>) -> Option<(Vec<(&Skill, u8)>, Position)> {
    let Some(kind) = caster else {
        return Some((world.skills.iter().map(|skill| (skill, 0)).collect(), world.player.position));
    };
    let partner = kind == CompanionKind::Partner;
    let npc = world.companions.iter().find(|npc| npc.is_partner == partner && npc.hp.percent > 0)?;
    let companion = world.companion_skills.iter().find(|companion| companion.kind == kind)?;
    Some((companion.skills.iter().map(|known| (&known.skill, known.slot)).collect(), npc.position))
}

/// The monsters the bot may attack within the combat radius of `center`.
fn enemies_around<'a>(config: &BotConfig, world: &'a World, center: Position) -> Vec<&'a Monster> {
    enemies_within(config, world, center, f32::from(config.combat.radius))
}

/// The monsters the bot may attack within `radius` cells of `center`.
fn enemies_within<'a>(config: &BotConfig, world: &'a World, center: Position, radius: f32) -> Vec<&'a Monster> {
    let wanted = |monster: &&Monster| may_attack(&config.combat, monster) && distance(monster.position, center) <= radius;
    world.monsters.iter().filter(wanted).collect()
}

/// What the DLL answered; `None` if the game could not do it right now, which passes.
/// Anything else that goes wrong ends the bot.
fn lenient<T>(result: Result<T, CallFailure>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(CallFailure::Rejected(error)) if error.code == ErrorCode::Unavailable => Ok(None),
        Err(CallFailure::TimedOut) => Ok(None),
        Err(failure) => Err(failure.into()),
    }
}

/// The bag (as the game numbers them in `u_i`: 1 main, 2 etc) and slot of the first Amulet
/// of Return the character carries, in the order of `RETURN_AMULETS`.
fn amulet_in(bags: &[Bag]) -> Option<(u8, u16)> {
    RETURN_AMULETS.iter().find_map(|&vnum| {
        bags.iter().find_map(|bag| {
            let number = match bag.bag_type {
                BagType::Main => 1,
                BagType::Etc => 2,
                _ => return None,
            };
            bag.items.iter().find(|item| item.vnum == vnum).map(|item| (number, item.slot))
        })
    })
}

/// How many random cells are tried before the bot settles for the point itself.
const NEAR_TRIES: u32 = 12;

/// Enough randomness to not stand on the same cell every round.
struct Random(u64);

impl Random {
    fn new() -> Self {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |since| since.as_nanos() as u64);
        Self(nanos | 1)
    }

    /// A number from 0 to `below - 1` (xorshift).
    fn below(&mut self, below: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % below
    }

    /// A cell at most `spread` cells from `cell` in either direction, one that can be walked
    /// on if the `grid` of the map is known; `cell` itself if no such cell turns up.
    fn near(&mut self, cell: Position, spread: u8, grid: Option<&MapGrid>) -> Position {
        if spread == 0 {
            return cell;
        }
        for _ in 0..NEAR_TRIES {
            let mut shift = |value: u16| {
                let offset = self.below(u64::from(spread) * 2 + 1) as i32 - i32::from(spread);
                (i32::from(value) + offset).clamp(0, i32::from(u16::MAX)) as u16
            };
            let candidate = Position { x: shift(cell.x), y: shift(cell.y) };
            if grid.is_none_or(|grid| grid.is_walkable(candidate.x, candidate.y)) {
                return candidate;
            }
        }
        cell
    }
}

#[cfg(test)]
mod tests {
    use nosvibebot_configs::bot::{CombatConfig, ConditionMatch, SkillRule};
    use nosvibebot_game::InventoryItem;
    use nosvibebot_link::testkit::FakeGame;

    use super::*;

    /// A bot of the character of the fake game, which plays `config` until it is done.
    async fn play(game: &Arc<FakeGame>, config: BotConfig) -> Result<()> {
        play_with(game, config, no_blocker()).await
    }

    async fn play_with(game: &Arc<FakeGame>, config: BotConfig, blocker: PacketBlocker) -> Result<()> {
        let (_keep, config) = watch::channel(config);
        let no_macros: MacroStarter = Arc::new(|id| bail!("no macro {id}"));
        let run = run(game.clone(), None, config, Holds::default(), no_macros, blocker, |_| {});
        tokio::time::timeout(Duration::from_secs(120), run).await.expect("the bot did not end")
    }

    fn no_blocker() -> PacketBlocker {
        Arc::new(|_| Box::pin(async { Ok(()) }))
    }

    /// A blocker that keeps every change of the rules the bot asks for.
    fn recording(changes: &Arc<std::sync::Mutex<Vec<Vec<PacketRule>>>>) -> PacketBlocker {
        let changes = changes.clone();
        Arc::new(move |rules| {
            changes.lock().unwrap().push(rules);
            Box::pin(async { Ok(()) })
        })
    }

    /// A route on the map of the fake game that is walked once.
    fn route(points: Vec<RoutePoint>) -> BotConfig {
        BotConfig { routes: vec![Route { points, repeat: false, ..Route::new(1) }], ..BotConfig::default() }
    }

    fn shot() -> SkillRule {
        SkillRule {
            vnum: 220,
            caster: None,
            name: "Shot".into(),
            icon: 0,
            enabled: true,
            conditions: Vec::new(),
            matching: ConditionMatch::All,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_route_is_walked_point_by_point_to_its_end() {
        let game = FakeGame::new();
        let points = vec![RoutePoint::new(20, 10, PointKind::Walk), RoutePoint::new(30, 12, PointKind::Walk)];
        play(&game, route(points)).await.unwrap();

        let walks: Vec<(u64, u64)> =
            game.called("player.walk").iter().map(|cell| (cell["x"].as_u64().unwrap(), cell["y"].as_u64().unwrap())).collect();
        assert_eq!(walks.first(), Some(&(20, 10)));
        assert_eq!(walks.last(), Some(&(30, 12)));
        assert_eq!(game.world.lock().unwrap().player.position, Position { x: 30, y: 12 });
        // Monsters stand by the way, and a route of walk points leaves them alone.
        assert!(game.called("skills.use").is_empty());
        assert_eq!(game.world.lock().unwrap().monsters.len(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn the_monsters_around_a_kill_point_are_fought_and_the_others_left() {
        let game = FakeGame::new();
        let mut config = route(vec![RoutePoint::new(12, 10, PointKind::Kill)]);
        config.skills = vec![shot()];
        config.combat.radius = 5;
        play(&game, config).await.unwrap();

        // The two by the point are gone; the one across the map was never the bot's to fight.
        let left: Vec<u32> = game.world.lock().unwrap().monsters.iter().map(|monster| monster.id).collect();
        assert_eq!(left, vec![3]);
        assert_eq!(game.called("skills.use").len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_wall_between_two_points_is_walked_around() {
        let game = FakeGame::new();
        // The fake map, with a wall from the top down to y = 30 between the character (at
        // 10, 10) and the point.
        let mut entry = Vec::from_iter([100i16.to_le_bytes(), 100i16.to_le_bytes()].concat());
        entry.extend((0..100u16).flat_map(|y| (0..100u16).map(move |x| u8::from(x == 15 && y <= 30))));
        let grid = MapGrid::parse(&entry).unwrap();

        let (_keep, config) = watch::channel(route(vec![RoutePoint::new(20, 10, PointKind::Walk)]));
        let no_macros: MacroStarter = Arc::new(|id| bail!("no macro {id}"));
        let mut bot = Bot::new(game.clone(), None, Holds::default(), no_macros, no_blocker(), |_: &str| {});
        (bot.grid, bot.grid_map) = (Some(Arc::new(grid.clone())), Some(1));
        let walked = async {
            while let Step::Continue = bot.step(&config.borrow().clone()).await.unwrap() {
                tokio::time::sleep(TICK).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(120), walked).await.expect("the bot did not end");

        // From where it stood, each walk was a straight one the wall was not in the way of.
        let walks = game.called("player.walk");
        assert!(walks.len() >= 4, "down past the end of the wall and back up, in short legs: {walks:?}");
        let mut at = (10, 10);
        for cell in walks {
            let to = (cell["x"].as_u64().unwrap() as u16, cell["y"].as_u64().unwrap() as u16);
            assert!(grid.in_sight(at, to), "walked from {at:?} to {to:?} through the wall");
            at = to;
        }
        assert_eq!(game.world.lock().unwrap().player.position, Position { x: 20, y: 10 });
    }

    /// A route of one walk point by the two monsters near the character, which goes back
    /// with an Amulet of Return.
    fn returning() -> BotConfig {
        let mut config = route(vec![RoutePoint::new(13, 12, PointKind::Walk)]);
        config.routes[0].return_amulet = true;
        config.skills = vec![shot()];
        config.combat.radius = 5;
        config
    }

    #[tokio::test(start_paused = true)]
    async fn an_amulet_of_return_broken_off_by_monsters_is_used_again_once_they_are_dead() {
        let game = FakeGame::new();
        // Only the item shop's amulet.
        let amulet = InventoryItem { slot: 0, vnum: 10011, name: "Amulet of Return".into(), icon: 0, quantity: 1, kind: None };
        game.world.lock().unwrap().bags.push(Bag { bag_type: BagType::Etc, slots: Some(48), items: vec![amulet] });
        let blocked = Arc::default();
        play_with(&game, returning(), recording(&blocked)).await.unwrap();

        // Both questions answered as their Confirm does, without a box: the game's own, then,
        // a moment later, the server's (which the game is not shown).
        let sent: Vec<String> = game.called("packets.inject").iter().map(|params| params["text"].as_str().unwrap().to_owned()).collect();
        let once = ["u_i 1 7 2 0 0 0 ", "#u_i^1^7^2^0^1"];
        // The first dance, by the monsters, was broken off; the second, once they were dead,
        // took the character back. A route that does not loop ends there.
        assert_eq!(sent, [once, once].concat());
        let question = PacketRule { direction: PacketDirection::Received, header: "rp".into() };
        assert_eq!(*blocked.lock().unwrap(), [vec![question]]);
        assert!(game.called("inventory.use").is_empty(), "that only opens the box");
        let world = game.world.lock().unwrap();
        assert_eq!(world.player.position, world.saved_place);
        assert_eq!(world.monsters.iter().map(|monster| monster.id).collect::<Vec<_>>(), [3]);
        // Nothing walked it off while it danced.
        assert_eq!(game.called("player.walk").len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn an_amulet_of_return_that_takes_the_character_a_step_or_none_is_done_too() {
        for saved in [Position { x: 13, y: 13 }, Position { x: 13, y: 12 }] {
            let game = FakeGame::new();
            let amulet = InventoryItem { slot: 0, vnum: 2071, name: "Amulet of Return".into(), icon: 0, quantity: 1, kind: None };
            {
                let mut world = game.world.lock().unwrap();
                world.bags.push(Bag { bag_type: BagType::Etc, slots: Some(48), items: vec![amulet] });
                // Saved a step from the last point, or on it.
                world.saved_place = saved;
                world.monsters.clear();
            }
            let mut config = route(vec![RoutePoint::new(13, 12, PointKind::Walk)]);
            config.routes[0].return_amulet = true;
            play_with(&game, config, no_blocker()).await.unwrap();
            assert_eq!(game.world.lock().unwrap().player.position, saved);
            // One amulet, one answer: it did not take the return for a broken dance.
            assert_eq!(game.called("packets.inject").len(), 2, "saved at {saved:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_route_walked_once_is_done_when_the_amulet_of_return_takes_the_character_to_another_map() {
        let game = FakeGame::new();
        let amulet = InventoryItem { slot: 0, vnum: 2071, name: "Amulet of Return".into(), icon: 0, quantity: 1, kind: None };
        {
            let mut world = game.world.lock().unwrap();
            world.bags.push(Bag { bag_type: BagType::Etc, slots: Some(48), items: vec![amulet] });
            // Saved in a town without a route, and no monsters to break off the dance.
            world.saved_map = Some(2);
            world.monsters.clear();
        }
        let mut config = route(vec![RoutePoint::new(13, 12, PointKind::Walk)]);
        config.routes[0].return_amulet = true;
        play_with(&game, config, no_blocker()).await.unwrap();
        let world = game.world.lock().unwrap();
        assert_eq!((world.map.id, world.player.position), (2, world.saved_place));
        // It did not stay to wait for monsters there.
        assert_eq!(game.called("player.walk").len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_route_that_goes_back_without_an_amulet_of_return_ends_the_bot() {
        let game = FakeGame::new();
        let error = play(&game, returning()).await.unwrap_err();
        assert!(error.to_string().contains("no Amulet of Return"), "{error}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_point_the_game_finds_no_way_to_ends_the_bot() {
        let game = FakeGame::new();
        // The fake game finds no way to x = 999.
        let error = play(&game, route(vec![RoutePoint::new(999, 10, PointKind::Walk)])).await.unwrap_err();
        assert!(error.to_string().contains("finds no way"), "{error}");
        assert_eq!(game.world.lock().unwrap().player.position, Position { x: 10, y: 10 });
    }

    #[tokio::test(start_paused = true)]
    async fn a_bot_without_a_route_fights_where_it_stands() {
        let game = FakeGame::new();
        let config =
            BotConfig { skills: vec![shot()], combat: CombatConfig { radius: 5, ..CombatConfig::default() }, ..BotConfig::default() };
        let (_keep, config) = watch::channel(config);
        let no_macros: MacroStarter = Arc::new(|id| bail!("no macro {id}"));
        // Without a route the bot never ends by itself: it is watched for a while.
        let run = run(game.clone(), None, config, Holds::default(), no_macros, no_blocker(), |_| {});
        assert!(tokio::time::timeout(Duration::from_secs(30), run).await.is_err(), "the bot ended");

        let left: Vec<u32> = game.world.lock().unwrap().monsters.iter().map(|monster| monster.id).collect();
        assert_eq!(left, vec![3]);
        assert!(game.called("player.walk").is_empty(), "nothing made it leave where it stood");
    }
}
