#pragma once

// What the client does outside the world: the server selection, the character selection,
// and going from one to the other.
//
// The screens are widgets of the game that it shows and hides as it goes; which one is
// shown says where the client is. Moving between them runs the routines behind the
// screens' own buttons and the game's own way of leaving a server, on the game's thread.
// None of this needs a character in the game.

#include <cstdint>
#include <string>
#include <vector>

#include "game/client.hpp"
#include "game/player.hpp"

namespace nosvibebot::game {

enum class Screen {
    kLoading,             // none of the others: the intro, a connection being made, a fade
    kServerSelection,
    kCharacterSelection,
    kInGame,
};

/// One channel of a server, as the server selection lists it.
struct Channel {
    std::uint16_t id = 0;
    /// How full it is, as the login server reports it (0 empty; the game shows 19 and up
    /// as full).
    std::int16_t load = 0;
    /// The game's grouping of `load` for its colours: 0..3, 3 being full.
    std::uint8_t load_level = 0;
};

struct Server {
    std::uint16_t id = 0;
    std::string name;  // UTF-8
    std::vector<Channel> channels;
};

/// A created character on the character selection.
struct CharacterSlot {
    std::uint8_t slot = 0;  // 0..3
    std::string name;       // UTF-8
    PlayerClass player_class = PlayerClass::kAdventurer;
    std::uint8_t level = 0;
    std::uint8_t hero_level = 0;
    /// The server asks for a new name before the character can play.
    bool must_rename = false;
};

/// Which screen the client shows.
Screen read_screen(const layout::ResolvedLayout& layout);

/// The servers and channels of the last server list the login server sent, in its order.
/// Empty before the client received one.
std::vector<Server> read_servers(const layout::ResolvedLayout& layout);

/// The characters of the account on this server. Throws Error(kUnavailable) unless the
/// character selection is shown.
std::vector<CharacterSlot> read_characters(const layout::ResolvedLayout& layout);

/// Leaves the server for the server selection, as the game does when its connection to
/// the server ends. Does nothing on the server selection.
void logout(GameClient& game);

/// Connects to a channel, as a click on the server and then on the channel does.
/// Throws Error(kUnavailable) if the server selection is not shown or no such channel is
/// listed.
void select_server(GameClient& game, std::uint16_t server, std::uint16_t channel);

/// Starts the game with a character, as a double click on its slot does. Throws
/// Error(kUnavailable) if the character selection is not shown, the slot is empty or the
/// character must be renamed first.
void select_character(GameClient& game, std::uint8_t slot);

}  // namespace nosvibebot::game
