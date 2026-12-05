#pragma once

// The game keeps what a character carries and what it can cast in the same structure: a
// list of slots, each either empty or holding something. Inventory bags and the skill bar
// are both read through this.

#include <cstdint>
#include <vector>

#include "game/layout/resolver.hpp"
#include "game/memory.hpp"

namespace nosvibebot::game {

/// A slot that holds something.
struct FilledSlot {
    std::uint16_t index = 0;      // position in the bag; for skills, the cast id
    memory::Address content = 0;  // see layout::slot_content
    memory::Address data = 0;     // the game's data record of the item or skill; never 0
    std::uint16_t icon = 0;       // id in the game's icon archive
};

/// The filled slots of the slot list at `list`, in the list's order. Empty if `list` is
/// not a slot list or cannot be read.
std::vector<FilledSlot> read_slots(const layout::ResolvedLayout& layout, memory::Address list);

}  // namespace nosvibebot::game
