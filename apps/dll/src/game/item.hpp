#pragma once

#include <cstdint>
#include <optional>
#include <string>

#include "game/object.hpp"

namespace nosvibebot::game {

/// An item lying on the map.
struct Item {
    std::uint32_t id = 0;    // unique among the items lying on the map
    std::uint16_t vnum = 0;  // which item this is, in the game's item data
    std::string name;        // UTF-8, in the game's language
    std::uint16_t icon = 0;  // id in the game's icon archive, from the item data
    std::uint32_t quantity = 0;
    std::optional<std::uint32_t> owner_id;  // character id of the player it was dropped for
    bool is_quest_item = false;
    Position position;
};

/// Reads the item object at `object`, which must be an instance of the item class.
/// Empty if it cannot be read.
std::optional<Item> read_item_at(memory::Address object);

}  // namespace nosvibebot::game
