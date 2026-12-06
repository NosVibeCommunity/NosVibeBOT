//! The methods an injected DLL offers, grouped by what they are about.
//!
//! Each method is a type implementing [`Method`], so a call is checked at compile time:
//! `session.call::<player::Get>(())` can only return a `Player`. The groups mirror
//! apps/dll/src/api — add a method on both sides, under the same name.

use nosvibebot_game::EntityKey;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// A cell of the map the character is on.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Cell {
    pub x: u16,
    pub y: u16,
}

pub trait Method {
    /// `"<group>.<name>"`, as the DLL registers it.
    const NAME: &'static str;
    type Params: Serialize;
    type Output: DeserializeOwned;
}

/// The DLL itself, independent of what the game is doing.
pub mod client {
    use super::*;

    pub struct Ping;

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Pong {
        /// How long the DLL has been running inside the game process.
        pub uptime_ms: u64,
    }

    impl Method for Ping {
        const NAME: &'static str = "client.ping";
        type Params = ();
        type Output = Pong;
    }
}

/// The layout of the game client: what the DLL needs to know to read it, from a layout file.
pub mod layout {
    use super::*;

    /// Validates a layout against the game and uses it. Fails with `unsupported_client`,
    /// listing the failed checks, if it does not match this build of the game. Every other
    /// method that reads the game fails with `layout_missing` until a layout is loaded.
    pub struct Load;

    #[derive(Debug, Serialize)]
    pub struct LoadParams {
        pub layout: serde_json::Value,
    }

    #[derive(Debug, Deserialize)]
    pub struct Loaded {
        /// The DLL kept the layout it already had (the same one, or a working one).
        pub unchanged: bool,
        /// Why a different layout was not taken.
        #[serde(default)]
        pub note: Option<String>,
    }

    impl Method for Load {
        const NAME: &'static str = "layout.load";
        type Params = LoadParams;
        type Output = Loaded;
    }
}

/// The character the client is logged in with.
pub mod player {
    use super::*;

    pub struct Get;

    impl Method for Get {
        const NAME: &'static str = "player.get";
        type Params = ();
        type Output = nosvibebot_game::Player;
    }

    /// Walks the character to a cell, as a click on the ground does. `false` if the game
    /// found no way there.
    pub struct Walk;

    impl Method for Walk {
        const NAME: &'static str = "player.walk";
        type Params = Cell;
        type Output = bool;
    }

    /// Ends the walk where the character is and drops the attack it was about to make.
    pub struct Stop;

    impl Method for Stop {
        const NAME: &'static str = "player.stop";
        type Params = ();
        type Output = ();
    }

    /// Picks up an item lying on the map, as a click on it does: the game walks there first.
    /// Fails with `unavailable` if the item is not on the map.
    pub struct PickUp;

    #[derive(Debug, Serialize)]
    pub struct PickUpParams {
        /// Id of the item on the map.
        pub id: u32,
    }

    impl Method for PickUp {
        const NAME: &'static str = "player.pickUp";
        type Params = PickUpParams;
        type Output = ();
    }

    /// Walks up to an NPC and asks the server for what it offers, as a click on it does: the
    /// gathering for a collectable such as a plant, a dialog for most others. Fails with
    /// `unavailable` if the NPC is not on the map.
    pub struct Collect;

    #[derive(Debug, Serialize)]
    pub struct CollectParams {
        /// Id of the NPC on the map.
        pub id: u32,
    }

    impl Method for Collect {
        const NAME: &'static str = "player.collect";
        type Params = CollectParams;
        type Output = ();
    }

    /// Makes an entity the game's target, as a click on it does.
    pub struct Target;

    impl Method for Target {
        const NAME: &'static str = "player.target";
        type Params = EntityKey;
        type Output = ();
    }

    /// Sits the character down or makes it stand up, as the rest key does; see
    /// `Player::is_resting`.
    pub struct Rest;

    #[derive(Debug, Default, Serialize)]
    pub struct RestParams {
        /// Whether to sit (`true`) or stand (`false`); toggles when absent.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub rest: Option<bool>,
    }

    impl Method for Rest {
        const NAME: &'static str = "player.rest";
        type Params = RestParams;
        type Output = ();
    }
}

/// The pets and the partner that follow the character.
pub mod companions {
    use super::*;

    /// Sends all of them to a cell; answers how many found a way.
    pub struct Walk;

    impl Method for Walk {
        const NAME: &'static str = "companions.walk";
        type Params = Cell;
        type Output = u32;
    }

    /// Orders all of them to attack an entity; answers how many were ordered.
    pub struct Attack;

    impl Method for Attack {
        const NAME: &'static str = "companions.attack";
        type Params = EntityKey;
        type Output = u32;
    }

    /// The pets and the partner, with their skills. Fails with `unavailable` while no
    /// character is in the game.
    pub struct List;

    impl Method for List {
        const NAME: &'static str = "companions.list";
        type Params = ();
        type Output = Vec<nosvibebot_game::Companion>;
    }

    /// Uses a skill of the pet or the partner, as its key does. Fails with `unavailable` if
    /// the key holds no skill, its cooldown runs or the target is gone.
    pub struct UseSkill;

    #[derive(Debug, Serialize)]
    pub struct UseSkillParams {
        pub companion: nosvibebot_game::CompanionKind,
        /// The key, 0..2, as `companions.list` reports it.
        pub slot: u8,
        /// Whom to cast it on; the companion's own target, or the game's, when absent.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub target: Option<EntityKey>,
        /// Whether `target` first becomes the game's target, as a click on it does.
        pub select: bool,
    }

    impl Method for UseSkill {
        const NAME: &'static str = "companions.useSkill";
        type Params = UseSkillParams;
        type Output = ();
    }
}

/// What the character carries.
pub mod inventory {
    use super::*;

    /// Every bag, with the items in it. Fails with `unavailable` while no character is in the game.
    pub struct Get;

    impl Method for Get {
        const NAME: &'static str = "inventory.get";
        type Params = ();
        type Output = Vec<nosvibebot_game::Bag>;
    }

    /// Uses one item from the main or etc bag, as its key does.
    pub struct Use;

    #[derive(Debug, Serialize)]
    pub struct UseParams {
        pub vnum: u32,
    }

    impl Method for Use {
        const NAME: &'static str = "inventory.use";
        type Params = UseParams;
        type Output = ();
    }

    /// `inventory.use` on an entity: it first becomes the game's target, as a click on it
    /// does, and the game uses the item on its target.
    pub struct UseOn;

    #[derive(Debug, Serialize)]
    pub struct UseOnParams {
        pub vnum: u32,
        pub target: EntityKey,
    }

    impl Method for UseOn {
        const NAME: &'static str = "inventory.use";
        type Params = UseOnParams;
        type Output = ();
    }
}

/// What the character can cast.
pub mod skills {
    use super::*;

    /// The skills the character has now, with the cooldowns that are running.
    pub struct List;

    impl Method for List {
        const NAME: &'static str = "skills.list";
        type Params = ();
        type Output = Vec<nosvibebot_game::Skill>;
    }

    /// Casts a skill, as its key does; the game walks the character into range first.
    pub struct Use;

    #[derive(Debug, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct UseParams {
        pub cast_id: u16,
        /// Whom to cast it on; the game's own target, or the character, when absent.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub target: Option<EntityKey>,
        /// Whether `target` first becomes the game's target, as a click on it does.
        pub select: bool,
    }

    impl Method for Use {
        const NAME: &'static str = "skills.use";
        type Params = UseParams;
        type Output = ();
    }
}

/// Everything that stands on the player's map: players, monsters, NPCs and items.
pub mod entities {
    use nosvibebot_game::{Entity, EntityType};

    use super::*;

    /// All entities, or those of some kinds. The client's own character is among the players.
    pub struct List;

    #[derive(Debug, Default, Serialize)]
    pub struct ListParams {
        /// The kinds to list; all of them when absent.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub types: Option<Vec<EntityType>>,
    }

    impl Method for List {
        const NAME: &'static str = "entities.list";
        type Params = ListParams;
        type Output = Vec<Entity>;
    }

    /// One entity; fails with `unavailable` if it is not on the map.
    pub struct Get;

    #[derive(Debug, Serialize)]
    pub struct GetParams {
        #[serde(rename = "type")]
        pub entity_type: EntityType,
        pub id: u32,
    }

    impl Method for Get {
        const NAME: &'static str = "entities.get";
        type Params = GetParams;
        type Output = Entity;
    }
}

/// The game's traffic with its server.
pub mod packets {
    use nosvibebot_game::packets::{PacketDirection, PacketRule};

    use super::*;

    /// Sets what the DLL does with the traffic from now on, replacing earlier settings.
    pub struct Configure;

    #[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
    pub struct ConfigureParams {
        /// Whether packets are reported to this app, as `packets` events.
        pub capture: bool,
        /// The packets the DLL drops.
        pub blocked: Vec<PacketRule>,
    }

    impl Method for Configure {
        const NAME: &'static str = "packets.configure";
        type Params = ConfigureParams;
        type Output = ();
    }

    /// Adds a packet to the traffic: sent as the game would, or handled as if the server sent it.
    pub struct Inject;

    #[derive(Debug, Serialize)]
    pub struct InjectParams {
        pub direction: PacketDirection,
        pub text: String,
    }

    impl Method for Inject {
        const NAME: &'static str = "packets.inject";
        type Params = InjectParams;
        type Output = ();
    }
}

/// Other names for the characters, in place of the real ones (the DLL changes them in the
/// packets of the server, before the game reads them).
pub mod names {
    use std::collections::BTreeMap;

    use super::*;

    /// Sets the names from now on; those of the characters on the map change right away.
    pub struct Configure;

    #[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
    pub struct ConfigureParams {
        pub enabled: bool,
        /// What the names are made up from: the same in every client, so they all show a
        /// character under the same name.
        pub seed: u32,
        /// The names the player chose, by character id.
        pub chosen: BTreeMap<u32, String>,
    }

    impl Method for Configure {
        const NAME: &'static str = "names.configure";
        type Params = ConfigureParams;
        type Output = ();
    }
}

/// The map the player is on.
pub mod map {
    use super::*;

    pub struct Get;

    impl Method for Get {
        const NAME: &'static str = "map.get";
        type Params = ();
        type Output = nosvibebot_game::Map;
    }
}

/// The screens outside the world: the server and character selection, and moving between
/// them. These work without a character in the game.
pub mod login {
    use nosvibebot_game::login::{CharacterSlot, Screen as ScreenKind, Server};

    use super::*;

    /// Which screen the client shows.
    pub struct Screen;

    impl Method for Screen {
        const NAME: &'static str = "login.screen";
        type Params = ();
        type Output = ScreenKind;
    }

    /// The servers and channels of the server selection; empty before the login server
    /// sent them.
    pub struct Servers;

    impl Method for Servers {
        const NAME: &'static str = "login.servers";
        type Params = ();
        type Output = Vec<Server>;
    }

    /// Connects to a channel, as clicks on the server and on the channel do. Fails with
    /// `unavailable` unless the server selection is shown and lists the channel.
    pub struct SelectServer;

    #[derive(Debug, Serialize)]
    pub struct SelectServerParams {
        /// `Server::id`.
        pub server: u16,
        /// `Channel::id`.
        pub channel: u16,
    }

    impl Method for SelectServer {
        const NAME: &'static str = "login.selectServer";
        type Params = SelectServerParams;
        type Output = ();
    }

    /// The characters of the account; fails with `unavailable` unless the character
    /// selection is shown.
    pub struct Characters;

    impl Method for Characters {
        const NAME: &'static str = "login.characters";
        type Params = ();
        type Output = Vec<CharacterSlot>;
    }

    /// Starts the game with a character, as a double click on its slot does.
    pub struct SelectCharacter;

    #[derive(Debug, Serialize)]
    pub struct SelectCharacterParams {
        pub slot: u8,
    }

    impl Method for SelectCharacter {
        const NAME: &'static str = "login.selectCharacter";
        type Params = SelectCharacterParams;
        type Output = ();
    }

    /// Leaves the server for the server selection; does nothing on the server selection.
    pub struct Logout;

    impl Method for Logout {
        const NAME: &'static str = "login.logout";
        type Params = ();
        type Output = ();
    }
}

/// The character's friend list.
pub mod friends {
    use nosvibebot_game::login::Friend;

    use super::*;

    /// The friend list; fails with `unavailable` while no character is in the game.
    pub struct List;

    impl Method for List {
        const NAME: &'static str = "friends.list";
        type Params = ();
        type Output = Vec<Friend>;
    }

    /// Visits a friend's miniland, as the friend list's button does: the character dances
    /// for five seconds, then the game asks the server to join.
    pub struct JoinMiniland;

    #[derive(Debug, Serialize)]
    pub struct JoinMinilandParams {
        /// `Friend::id`.
        pub id: u32,
    }

    impl Method for JoinMiniland {
        const NAME: &'static str = "friends.joinMiniland";
        type Params = JoinMinilandParams;
        type Output = ();
    }
}

/// Miniland minigames state and background input.
pub mod minigame {
    use super::*;

    #[derive(Debug, Default, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct GetStateParams {
        pub human_time: bool,
    }

    #[derive(Debug, Clone, Deserialize, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct FishPondState {
        pub fish_data: [u8; 4],
        pub combo_arrow: u8,
    }

    #[derive(Debug, Clone, Deserialize, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct MinigameState {
        pub visible: bool,
        pub kind: u8,
        pub status: i32,
        pub production_points: i32,
        #[serde(default)]
        pub points: u16,
        #[serde(default)]
        pub hp: u8,
        #[serde(default)]
        pub combo: u8,
        #[serde(default)]
        pub ammo: u8,
        #[serde(default)]
        pub suggested_key: u16,
        #[serde(default)]
        pub fish_pond: Option<FishPondState>,
        #[serde(default)]
        pub arrow_mask: u8,
    }

    pub struct GetState;

    impl Method for GetState {
        const NAME: &'static str = "minigame.state";
        type Params = GetStateParams;
        type Output = MinigameState;
    }

    #[derive(Debug, Serialize)]
    pub struct KeyParams {
        pub vk: u16,
        pub down: bool,
    }

    pub struct SendKey;

    impl Method for SendKey {
        const NAME: &'static str = "minigame.key";
        type Params = KeyParams;
        type Output = ();
    }

    #[derive(Debug, Serialize)]
    pub struct MouseParams {
        pub kind: &'static str,
        pub dx: i32,
        pub dy: i32,
    }

    pub struct SendMouse;

    impl Method for SendMouse {
        const NAME: &'static str = "minigame.mouse";
        type Params = MouseParams;
        type Output = ();
    }
}
