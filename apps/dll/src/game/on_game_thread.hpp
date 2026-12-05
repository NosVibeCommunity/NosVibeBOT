#pragma once

// Runs a piece of work on the game's thread and hands back its result, or what it threw.

#include <chrono>
#include <exception>
#include <optional>

#include "error.hpp"
#include "game/game_thread.hpp"

namespace nosvibebot::game {

/// How long the game gets to start on a piece of work.
inline constexpr auto kGameThreadTimeout = std::chrono::seconds(2);

/// Runs `work` on the game's thread and returns its result. What it throws is thrown here,
/// on the calling thread. Throws Error(kUnavailable) if the game is too busy to take it.
template <class Work>
auto on_game_thread(Work&& work) {
    std::optional<decltype(work())> result;
    std::optional<Error> error;
    const bool started = game_thread::run(
        [&] {
            try {
                result = work();
            } catch (const Error& e) {
                error = e;
            } catch (const std::exception& e) {
                error = Error(ErrorCode::kInternal, e.what());
            }
        },
        kGameThreadTimeout);
    if (!started) throw Error(ErrorCode::kUnavailable, "the game is busy and did not take the action");
    if (error) throw *error;
    return *result;
}

}  // namespace nosvibebot::game
