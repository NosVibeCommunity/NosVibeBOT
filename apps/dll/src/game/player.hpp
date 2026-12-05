#pragma once

#include <cstdint>
#include <optional>
#include <string>

#include "game/layout/resolver.hpp"
#include "game/object.hpp"

namespace nosvibebot::game {

enum class PlayerClass : std::uint8_t {
    kAdventurer = 0,
    kSwordsman = 1,
    kArcher = 2,
    kMagician = 3,
    kMartialArtist = 4,
};

/// The title shown above a character.
struct Title {
    std::uint32_t vnum = 0;  // the item the title comes from
    std::string name;        // UTF-8
};

struct Family {
    std::uint32_t id = 0;
    std::string name;  // UTF-8, as shown above the character (includes the rank of officers)
};

/// A character: the one this client is logged in with, or another one on the same map.
struct Player {
    std::uint32_t id = 0;
    std::string name;  // UTF-8
    PlayerClass player_class = PlayerClass::kAdventurer;
    Body body;
    std::optional<Title> title;
    std::optional<Family> family;
    bool is_gm = false;
    /// Sitting down, as the game shows it after the server's `rest`.
    bool is_resting = false;
    /// Id of the portrait the game shows for this character (in its target frame, and in the
    /// status bar for the own one), in the game's icon archive.
    /// Only for the own character, and only while the game's status bars are available.
    std::optional<std::uint16_t> portrait_icon;
    /// Own character only: the gold it carries, once the inventory window exists.
    std::optional<std::uint32_t> gold;
    /// Own character only: the cell its walk ends on, while it walks.
    std::optional<Position> destination;
};

/// Reads the client's own character, including what only the game's UI knows about it
/// (absolute HP/MP, portrait). Empty while no character is in the game.
std::optional<Player> read_player(const layout::ResolvedLayout& layout);

/// Reads the player object at `object`, which must be an instance of the player class.
/// Empty if it cannot be read.
std::optional<Player> read_player_at(memory::Address object);

}  // namespace nosvibebot::game
