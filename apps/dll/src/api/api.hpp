#pragma once

// The methods this DLL offers to the app, one group per file. They mirror
// crates/link/src/api.rs — add a method on both sides, under the same name.
// Results use the JSON shapes of crates/game/src/world.rs.

#include "api/router.hpp"
#include "game/actions.hpp"
#include "game/client.hpp"
#include "game/packets.hpp"

namespace nosvibebot::api {

/// `client.*` — the DLL itself, independent of what the game is doing.
void register_client_api(Router& router);

/// `layout.load` — the layout (signatures, offsets) of this game client, from the NosVibeBOT
/// server. Every other group needs it; see game/layout/layout.hpp.
void register_layout_api(Router& router, game::GameClient& game);

/// `player.*` — the character this client is logged in with.
void register_player_api(Router& router, game::GameClient& game);

/// `map.*` — the map the player is on.
void register_map_api(Router& router, game::GameClient& game);

/// `entities.*` — everything that stands on that map: players, monsters, NPCs and items.
void register_entities_api(Router& router, game::GameClient& game);

/// `inventory.*` — what the character carries.
void register_inventory_api(Router& router, game::GameClient& game);

/// `skills.*` — what the character can cast, and when again.
void register_skills_api(Router& router, game::GameClient& game);

/// The methods that make the character do something: `player.walk`, `player.stop`,
/// `skills.use`, `inventory.use` and `companions.*` (the pets and the partner).
void register_actions_api(Router& router, game::Actions& actions);

/// `companions.list` and `companions.useSkill`: the pets and the partner, and their skills.
void register_companions_api(Router& router, game::GameClient& game);

/// `login.*` — the screens outside the world: which one is shown, the server and character
/// selection, and logging out. They work without a character in the game.
void register_login_api(Router& router, game::GameClient& game);

/// `friends.*` — the character's friend list.
void register_friends_api(Router& router, game::GameClient& game);

/// `packets.*` — the game's traffic with its server: capturing, dropping and adding packets.
/// What is captured reaches the app as `packets` events (see ipc/protocol.hpp).
void register_packets_api(Router& router, game::PacketHub& packets);

void register_minigame_api(Router& router, game::GameClient& game);

}  // namespace nosvibebot::api
