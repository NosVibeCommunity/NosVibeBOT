#include "game/call.hpp"

#include <windows.h>

#include <algorithm>
#include <array>

#include "error.hpp"
#include "game/memory.hpp"

#ifndef _M_IX86
#error "Calls into the game are written for the 32-bit game client."
#endif

namespace nosvibebot::game {
namespace {

using layout::Address;

/// What invoke() needs, laid out for its assembly.
struct Frame {
    std::uintptr_t routine;
    std::uintptr_t return_through;  // a `ret` instruction of the game
    std::uintptr_t eax;
    std::uintptr_t edx;
    std::uintptr_t ecx;
    std::uintptr_t stack_count;
    const std::uintptr_t* stack;
    std::uintptr_t ebp;
};

/// Jumps into `frame->routine` with the registers and stack of the frame. The routine
/// finds `return_through` as its return address and `frame->ebp` as its caller's frame
/// (0: none); once it returns
/// there, that `ret` brings the game back to the instruction after `call into_game`.
__declspec(naked) std::uintptr_t __cdecl invoke(const Frame* /*frame*/) {
    __asm {
        push ebp
        push ebx
        push esi
        push edi
        mov esi, [esp + 20]
        call into_game
        pop edi
        pop esi
        pop ebx
        pop ebp
        ret
    into_game:
        mov ecx, [esi]Frame.stack_count
        mov edi, [esi]Frame.stack
        test ecx, ecx
        jz pushed
    push_next:
        push dword ptr [edi]
        add edi, 4
        dec ecx
        jnz push_next
    pushed:
        push dword ptr [esi]Frame.return_through
        push dword ptr [esi]Frame.routine
        mov eax, [esi]Frame.eax
        mov edx, [esi]Frame.edx
        mov ecx, [esi]Frame.ecx
        mov ebp, [esi]Frame.ebp
        ret
    }
}

std::optional<std::uintptr_t> invoke_guarded(const Frame& frame) noexcept {
    __try {
        return invoke(&frame);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return std::nullopt;
    }
}

/// A `ret` instruction of the game: the one that ends its routine for releasing a string.
Address find_return(const layout::ResolvedLayout& layout) {
    constexpr std::size_t kSearchBytes = 64;
    constexpr std::uint8_t kRet = 0xc3;

    const Address start = layout.address(layout::Function::kFreeString);
    std::array<std::uint8_t, kSearchBytes> code{};
    if (memory::copy(start, code.data(), code.size())) {
        if (const auto found = std::ranges::find(code, kRet); found != code.end()) {
            return start + static_cast<Address>(found - code.begin());
        }
    }
    throw Error(ErrorCode::kInternal, "the game's code has no instruction to return through");
}

}  // namespace

std::optional<std::uintptr_t> call_game(const layout::ResolvedLayout& layout, const GameCall& call) {
    static const Address return_through = find_return(layout);

    std::array<std::uintptr_t, kMaxStackArguments> stack{};
    if (call.stack.size() > stack.size()) throw Error(ErrorCode::kInternal, "too many stack arguments for a game call");
    std::ranges::copy(call.stack, stack.begin());

    // A frame as `push ebp; mov ebp, esp` leaves it: the caller's EBP (none), then the
    // return address, which is the game's.
    const std::array<std::uintptr_t, 2> caller{0, return_through};
    const std::uintptr_t ebp = call.caller_frame ? reinterpret_cast<std::uintptr_t>(caller.data()) : 0;

    const Frame frame{layout.address(call.routine), return_through, call.eax, call.edx, call.ecx, call.stack.size(),
                      stack.data(), ebp};
    return invoke_guarded(frame);
}

}  // namespace nosvibebot::game
