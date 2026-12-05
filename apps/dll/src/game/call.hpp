#pragma once

// Calls a routine of the game the way the game calls it.
//
// The routines behind the player's clicks and keys check where they were called from: some
// compare their return address with the bounds of the game's own code, others walk the
// chain of stack frames and expect every return address on it to lie in the game or in a
// system library. A call that fails the check does nothing, and the game counts it.
//
// call_game() therefore never lets an address of this DLL appear in either place: the
// routine returns to a `ret` instruction of the game, which in turn returns here, and the
// frame chain ends before the routine's own frame.
//
// A few routines build no frame of their own and read their caller's instead: the return
// address in it (`[EBP+4]`) must lie in the game's code too. For them the call is given a
// caller frame of the game's (`caller_frame`), whose return address is that same `ret`.

#include <cstdint>
#include <initializer_list>
#include <optional>

#include "game/layout/resolver.hpp"

namespace nosvibebot::game {

/// A call in Delphi's `register` convention.
struct GameCall {
    layout::Function routine;
    std::uintptr_t eax = 0;
    std::uintptr_t edx = 0;
    std::uintptr_t ecx = 0;
    /// Further arguments, in the order the game pushes them. At most kMaxStackArguments.
    std::initializer_list<std::uintptr_t> stack;
    /// Whether EBP points at a caller frame that seems to be the game's, for routines that
    /// check their caller's return address through it; otherwise EBP is 0, which ends the
    /// chain of frames.
    bool caller_frame = false;
};

inline constexpr std::size_t kMaxStackArguments = 4;

/// Makes the call on the current thread, which must be the game's (see game_thread.hpp).
/// Returns what the routine left in EAX; empty if the game raised an exception on the way.
/// Throws Error(kInternal) if the game's code has no instruction to return through.
std::optional<std::uintptr_t> call_game(const layout::ResolvedLayout& layout, const GameCall& call);

/// The low byte of a result, which is where Delphi returns a Boolean.
inline bool as_bool(std::optional<std::uintptr_t> result) {
    return result && (*result & 0xff) != 0;
}

}  // namespace nosvibebot::game
