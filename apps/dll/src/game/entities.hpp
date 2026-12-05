#pragma once

// Everything that stands on the current map, read from the lists the game keeps per kind.

#include <cstdint>
#include <optional>
#include <span>
#include <variant>
#include <vector>

#include "game/item.hpp"
#include "game/layout/resolver.hpp"
#include "game/monster.hpp"
#include "game/player.hpp"

namespace nosvibebot::game {

enum class EntityType { kPlayer, kMonster, kNpc, kItem };

inline constexpr EntityType kAllEntityTypes[] = {EntityType::kPlayer, EntityType::kMonster, EntityType::kNpc,
                                                 EntityType::kItem};

using Entity = std::variant<Player, Monster, Npc, Item>;

/// Reads the entities of the given kinds, kind by kind in the order given. The client's own
/// character is among the players. Empty while no map is loaded.
///
/// The game keeps changing these lists while they are read, so an entity that is appearing
/// or disappearing right now may be missing; one that is returned was readable.
std::vector<Entity> read_entities(const layout::ResolvedLayout& layout, std::span<const EntityType> types);

/// Reads one entity by kind and id. Empty if there is no such entity on the map.
std::optional<Entity> find_entity(const layout::ResolvedLayout& layout, EntityType type, std::uint32_t id);

/// The game's own object for an entity, to hand to one of its routines; 0 if there is no
/// such entity on the map. Only good for as long as the game cannot remove it: use it on
/// the game's thread, right away.
memory::Address find_object(const layout::ResolvedLayout& layout, EntityType type, std::uint32_t id);

/// The game's own objects of every entity of a kind on the map; only good on the game's
/// thread, right away (see find_object).
std::vector<memory::Address> objects_of(const layout::ResolvedLayout& layout, EntityType type);

}  // namespace nosvibebot::game
