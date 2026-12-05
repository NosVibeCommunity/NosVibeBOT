#pragma once

// What the entities on a map have in common, and how it is read from a map object.
// The entities themselves are in player.hpp, monster.hpp (monsters and NPCs) and item.hpp.

#include <cstdint>
#include <limits>
#include <optional>

#include "game/memory.hpp"

namespace nosvibebot::game {

/// A cell on the current map.
struct Position {
    std::uint16_t x = 0;
    std::uint16_t y = 0;
};

/// A depletable resource such as HP or MP.
struct Gauge {
    std::uint8_t percent = 0;
    /// Absolute amounts. The game only has them for the client's own character.
    std::optional<std::uint32_t> current;
    std::optional<std::uint32_t> max;
};

/// What players, monsters and NPCs share: they move, and they can be hurt.
struct Body {
    Position position;
    std::uint8_t direction = 0;  // 0..7, as the game sends it
    std::uint8_t speed = 0;
    Gauge hp;
    Gauge mp;
    std::uint8_t level = 0;
    std::uint8_t hero_level = 0;
};

/// Id of a map object; empty if the object cannot be read.
std::optional<std::uint32_t> read_id(memory::Address object);

/// The id (-1) of map objects the server does not know as such: an item already picked up,
/// on its way to the character, or a monster an equipment option summons for show. Nobody
/// can pick up or attack them.
constexpr std::uint32_t kNoServerId = 0xFFFFFFFF;

Position read_position(memory::Address object);

/// `object` must be a player, a monster or an NPC.
Body read_body(memory::Address object);

/// Narrows a number the game keeps in a wider type, clamping instead of wrapping.
template <class T, class Source>
T clamp_to(std::optional<Source> value) {
    if (!value || *value < 0) return 0;
    const auto max = std::numeric_limits<T>::max();
    return static_cast<std::uint64_t>(*value) > max ? max : static_cast<T>(*value);
}

}  // namespace nosvibebot::game
