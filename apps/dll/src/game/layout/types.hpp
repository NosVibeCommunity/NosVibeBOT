#pragma once

// Building blocks for describing where the game keeps its data. The description itself
// is layout.def (what) and a layout JSON (where, see spec.hpp); this file only defines the
// shapes they are written in.

#include <cstdint>

namespace nosvibebot::game::layout {

/// Type of a field holding a 32-bit pointer.
struct Pointer {
    std::uint32_t address;
};

}  // namespace nosvibebot::game::layout
