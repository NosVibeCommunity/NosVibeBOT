#pragma once

// The character's friend list, and what its buttons do.

#include <cstdint>
#include <string>
#include <vector>

#include "game/client.hpp"

namespace nosvibebot::game {

/// A character on the friend list, as the server's `finit` and `finfo` describe it.
struct Friend {
    std::uint32_t id = 0;  // character id
    std::string name;      // UTF-8
    bool online = false;
    /// The kind of relation, as the server numbers it.
    std::int32_t relation = 0;
};

/// The friend list, in the order the game shows it. Throws Error(kUnavailable) while no
/// character is in the game.
std::vector<Friend> read_friends(const layout::ResolvedLayout& layout);

/// Visits the miniland of a friend, as the friend list's button does: the character
/// dances for five seconds, and the game then asks the server to join. Throws
/// Error(kUnavailable) while no character is in the game or if the character is not on
/// the friend list.
void join_miniland(GameClient& game, std::uint32_t friend_id);

}  // namespace nosvibebot::game
