#pragma once

// The game's traffic with its server, as plain text packets: watching it, dropping parts
// of it, and adding to it.
//
// Both directions pass through one routine of the game each (see layout.hpp), after
// decryption and before encryption. Those two routines are hooked. While nobody asks for
// anything the hooks only test a flag, so an idle PacketHub costs the game nothing.

#include <array>
#include <atomic>
#include <condition_variable>
#include <cstdint>
#include <deque>
#include <mutex>
#include <optional>
#include <stop_token>
#include <string>
#include <string_view>
#include <vector>

#include "game/client.hpp"
#include "game/names.hpp"

namespace nosvibebot::game {

enum class PacketDirection : std::uint32_t {
    kSent = 0,      // from the game to the server
    kReceived = 1,  // from the server to the game
};

/// One packet that passed through the game.
struct Packet {
    std::uint64_t sequence;  // counts up from 1 for the lifetime of the DLL
    std::int64_t time_ms;    // Unix time
    PacketDirection direction;
    std::string text;        // in the game's encoding; see memory::utf8_from_ansi
    bool blocked;            // dropped by a rule: it never reached its destination
    bool injected;           // put there by PacketHub::inject, not by the game or the server
};

/// Drops every packet of one direction whose first word is `header`.
struct PacketRule {
    PacketDirection direction;
    std::string header;
};

/// Captured packets, in the order they passed.
struct PacketBatch {
    std::vector<Packet> packets;
    /// Packets that were captured before these but thrown away because nobody collected
    /// them in time.
    std::uint32_t dropped;
};

class PacketHub final {
public:
    explicit PacketHub(GameClient& game);
    PacketHub(const PacketHub&) = delete;
    PacketHub& operator=(const PacketHub&) = delete;

    /// Sets what happens to the traffic from now on: whether packets are captured for
    /// next_batch(), and which ones are dropped. Replaces the previous settings.
    void configure(bool capture, std::vector<PacketRule> blocked);

    /// Back to the initial state: nothing is captured, nothing is dropped. The names stay
    /// as they were set: they are the player's, not those of the app that went away.
    void reset();

    /// Changes the names of the characters from now on (see names.hpp), and those of the
    /// characters on the map right away. Throws Error if this client is not supported.
    void configure_names(NameSettings settings);

    /// Adds a packet to the traffic: kSent sends `text` to the server as if the game had
    /// built it, kReceived makes the game handle `text` as if the server had sent it.
    /// Rules do not apply to it. `text` is UTF-8. Throws Error if it cannot be done.
    void inject(PacketDirection direction, std::string_view text);

    /// Waits for captured packets and takes them. Empty once `stop` is requested.
    std::optional<PacketBatch> next_batch(std::stop_token stop);

    /// Called by the hooks, on the game's thread, with the game's own string. Returns the
    /// string to go on to its destination: `text` itself, another with the names changed,
    /// or kDropped for a packet that is dropped.
    const char* filter(PacketDirection direction, const char* text) noexcept;

    /// What filter() answers for a packet that does not go on.
    static inline const char* const kDropped = reinterpret_cast<const char*>(1);

private:
    /// Installs the hooks on first use. Throws Error if this client is not supported.
    void install();
    void record(PacketDirection direction, std::string_view text, bool blocked, bool injected);
    bool is_blocked(PacketDirection direction, std::string_view text) const;
    /// A string of the game's kind with `text`, that the game reads but never frees.
    const char* replacement(const char* original, std::string_view text);
    /// Gives the characters on the map the names they are to have now; on the game's thread.
    void rename_on_map();
    void update_active();

    GameClient& game_;
    /// False while there is nothing to capture or drop; lets the hooks return at once.
    std::atomic<bool> active_ = false;

    std::mutex mutex_;  // guards everything below
    bool installed_ = false;
    bool capture_ = false;
    std::vector<PacketRule> blocked_;
    std::deque<Packet> captured_;
    std::uint32_t dropped_ = 0;
    std::uint64_t last_sequence_ = 0;
    std::condition_variable_any captured_changed_;
    Names names_;
    /// The strings handed to the game in place of packets: each one lives until a few more
    /// were handed over, by which time the game is long done with it.
    std::array<std::string, 8> replacements_;
    std::size_t next_replacement_ = 0;
};

}  // namespace nosvibebot::game
