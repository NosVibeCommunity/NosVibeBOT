#pragma once

// Runs code on the game's own thread.
//
// Reading the game's memory is safe from any thread; calling its routines is not: they
// touch state the game only ever uses from the thread that runs its window. This hooks
// into that window's message handling so that work can be handed over to that thread.

#include <chrono>
#include <functional>

namespace nosvibebot::game::game_thread {

/// Runs `task` on the game's thread and waits until it has finished. Returns false,
/// without ever running it, if the game does not get to it within `timeout` (it is busy
/// loading, or showing a system dialog). `task` must not throw.
///
/// Throws Error(kUnavailable) if the game has no main window to hand the work to.
bool run(const std::function<void()>& task, std::chrono::milliseconds timeout);

/// Id of the game's thread (the one that runs its main window); 0 while there is no window.
/// Safe to call from any thread; changes nothing.
unsigned long thread_id();

}  // namespace nosvibebot::game::game_thread
