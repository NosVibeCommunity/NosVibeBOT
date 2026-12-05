#pragma once

// The JSON shapes of the game data, as defined by crates/game/src/world.rs.

#include <nlohmann/json.hpp>

#include "game/entities.hpp"
#include "game/inventory.hpp"
#include "game/map.hpp"
#include "game/packets.hpp"
#include "game/skills.hpp"

namespace nosvibebot::api {

nlohmann::json to_json(const game::Player& player);
nlohmann::json to_json(const game::Monster& monster);
nlohmann::json to_json(const game::Npc& npc);
nlohmann::json to_json(const game::Item& item);
nlohmann::json to_json(const game::Map& map);
nlohmann::json to_json(const game::Bag& bag);
nlohmann::json to_json(const game::Skill& skill);

/// Any entity, with a `type` field naming its kind.
nlohmann::json to_json(const game::Entity& entity);

/// A packet as crates/game/src/packets.rs defines it, its text converted to UTF-8.
nlohmann::json to_json(const game::Packet& packet);

/// `"sent"` or `"received"`.
const char* to_string(game::PacketDirection direction);

/// The reverse of to_string. Throws Error(kInvalidParams) for anything else.
game::PacketDirection packet_direction_from(const nlohmann::json& name);

/// The name of a kind of entity as it appears in JSON, e.g. `"monster"`.
const char* to_string(game::EntityType type);

/// The reverse of to_string. Throws Error(kInvalidParams) for anything else.
game::EntityType entity_type_from(const nlohmann::json& name);

}  // namespace nosvibebot::api
