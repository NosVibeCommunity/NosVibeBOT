#pragma once

#include <cstdint>
#include <optional>
#include <string>
#include <vector>

#include "game/layout/resolver.hpp"
#include "game/object.hpp"

namespace nosvibebot::game {

/// A way from the map to another one. The game goes through it by itself when the
/// character ends a walk on one of its cells.
struct Portal {
    Position position;
    Position area_from;  // the cells that lead through it, both corners included
    Position area_to;
    std::optional<std::uint32_t> target_map;  // empty if the server named no map
    std::int16_t type = 0;  // as the server sent it
    std::int16_t id = 0;
};

/// The map the player is on.
struct Map {
    std::uint32_t id = 0;
    std::string name;  // UTF-8, as shown in the game; empty if it could not be read
    std::uint16_t width = 0;  // in cells
    std::uint16_t height = 0;
    std::vector<Portal> portals;  // those the server did not report as disabled
};

/// Reads the current map. Empty while no map is loaded.
std::optional<Map> read_map(const layout::ResolvedLayout& layout);

}  // namespace nosvibebot::game
