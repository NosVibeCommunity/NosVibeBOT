#pragma once

#include <cstdint>
#include <optional>
#include <string>

#include "game/object.hpp"

namespace nosvibebot::game {

/// A monster on the map.
struct Monster {
    std::uint32_t id = 0;    // unique among the monsters of the map
    std::uint16_t vnum = 0;  // which monster this is, in the game's monster data
    std::string name;        // UTF-8, in the game's language
    std::uint8_t race = 0;   // the race number from the game's monster data
    std::uint16_t icon = 0;  // its face in the game's icon archive, as the game picks it; 0 if unknown
    /// A boss: its kind is marked as one in the monster data, or the game shows it in a boss bar
    /// (the latter is added by the entity readers, which know the game's globals).
    bool is_boss = false;
    Body body;
};

/// A non-player character: a shopkeeper or quest giver, or somebody's pet or partner.
/// The game builds it on top of a monster, and so do we.
struct Npc {
    Monster monster;
    std::optional<std::uint32_t> owner_id;  // character id of the owning player
    bool is_partner = false;
    bool is_pet = false;
};

/// Reads the monster object at `object`, which must be an instance of the monster class
/// (or of the NPC class, which extends it). Empty if it cannot be read.
std::optional<Monster> read_monster_at(memory::Address object);

/// Reads the NPC object at `object`, which must be an instance of the NPC class.
std::optional<Npc> read_npc_at(memory::Address object);

}  // namespace nosvibebot::game
