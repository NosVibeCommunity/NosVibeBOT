#pragma once

// Fault-safe reads of the game's memory.
//
// The DLL reads game objects from its own thread while the game keeps running, so any
// pointer may be stale by the time it is followed. Every read therefore goes through the
// kernel and simply fails on a bad address instead of crashing the game.
//
// Going through the kernel also means the game does not have to be this process: see
// ProcessScope, which the NosVibeBOT app uses to read clients it has not injected.

#include <cstddef>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>

#include "game/layout/image.hpp"
#include "game/layout/layout.hpp"

namespace nosvibebot::game::memory {

using layout::Address;

/// While one of these lives, every read on its thread goes to the memory of `process` (a
/// handle that allows reading it) instead of the current process. Scopes do not nest.
class ProcessScope final {
public:
    explicit ProcessScope(void* process);
    ~ProcessScope();
    ProcessScope(const ProcessScope&) = delete;
    ProcessScope& operator=(const ProcessScope&) = delete;
};

/// Copies `size` bytes from `address`. False if any of them is not readable.
bool copy(Address address, void* target, std::size_t size);

/// Reads a trivially copyable value.
template <class T>
std::optional<T> read(Address address) {
    T value{};
    if (!copy(address, &value, sizeof(value))) return std::nullopt;
    return value;
}

/// Reads a 32-bit pointer; 0 if it cannot be read or does not look like an address.
Address pointer(Address address);

/// Reads a field of the object at `object`.
template <class T>
std::optional<T> read(Address object, layout::Field<T> field) {
    return read<T>(object + field.offset());
}

/// Reads a pointer field of the object at `object`; 0 as for pointer(Address).
inline Address pointer(Address object, layout::Field<layout::Pointer> field) {
    return pointer(object + field.offset());
}

/// Follows a global the way the game's code does: `slot` holds the address of a variable,
/// which holds the object.
Address global(Address slot);

/// True if the object at `object` is an instance of exactly the class with this VMT.
bool is_instance(Address object, Address vmt);

/// Decodes a Delphi AnsiString (pointer to the characters, length just before them) to
/// UTF-8. Empty if it is null, implausible or contains control characters.
std::string ansi_string(Address characters);

/// Same for a null-terminated string in the system's ANSI code page.
std::string c_string(Address characters);

/// Same for a Delphi WideString (UTF-16, byte length just before the characters).
std::string wide_string(Address characters);

/// Converts text from the game's encoding (the system's ANSI code page) to UTF-8, and
/// back. Characters the target cannot express are replaced; nothing is rejected.
std::string utf8_from_ansi(std::string_view ansi);
std::string ansi_from_utf8(std::string_view utf8);

}  // namespace nosvibebot::game::memory
