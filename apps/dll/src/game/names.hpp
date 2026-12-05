#pragma once

// Other names for the characters of the game: what the game and everything that reads it
// show instead of the real ones, while the player wants them hidden.
//
// The names are changed in the packets of the server that carry them, before the game reads
// them (PacketHub does that), so the game itself never knows the real ones. A name is made
// up from the real one and a seed, the same way in every game client: with the same seed,
// all clients show a character under the same other name. The player may choose the name of
// a character (one of their own, as a rule) by its id.

#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <unordered_map>

namespace nosvibebot::game {

struct NameSettings {
    bool enabled = false;
    std::uint32_t seed = 0;
    /// Names chosen for characters, by their id, in the game's encoding.
    std::unordered_map<std::uint32_t, std::string> chosen;
};

class Names final {
public:
    void configure(NameSettings settings);
    bool enabled() const { return settings_.enabled; }

    /// A packet of the server with the names in it changed; empty if it is to stay as it is.
    std::optional<std::string> received(std::string_view packet);

    /// A packet of the game for the server with the names the player typed changed back to
    /// the real ones (a whisper to a character under its other name); empty if it stays.
    std::optional<std::string> sent(std::string_view packet) const;

    /// The name a character is shown under now: `real` while names are not changed.
    std::string shown(std::optional<std::uint32_t> id, std::string_view real);

    /// The real name of a character shown under `name`; `name` itself if it is not another
    /// name this client gave.
    std::string real(std::string_view name) const;

    /// The real name of the character `id`, shown under `name` now: by its id if that was
    /// learned (names given to two characters in turn do not mix them up), else by `name`.
    std::string real(std::uint32_t id, std::string_view name) const;

    /// A made-up name for a real one, from the seed. Public for the tests.
    static std::string made_up(std::uint32_t seed, std::string_view real);

private:
    /// Remembers which name a real one was given, so that it can be told back.
    void remember(std::string_view real, const std::string& shown);

    NameSettings settings_;
    /// The name each real one is shown under, learned while names were changed.
    std::unordered_map<std::string, std::string> shown_;
    /// The real name behind each name given: kept also after the names change again.
    std::unordered_map<std::string, std::string> real_;
    /// The real name of each character whose id came with it.
    std::unordered_map<std::uint32_t, std::string> real_by_id_;
};

}  // namespace nosvibebot::game
