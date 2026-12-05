#pragma once

// Reading a game client from the outside, without injecting anything into it, and checking
// layouts against game executables.
//
// This is the DLL's own reading code (src/game, driven by a layout) pointed at another
// process. It is built as a static library and linked into the NosVibeBOT app, which uses it
// to tell the user which character a client is logged in with before they inject it, and
// to check layouts for their editor. Mirrored by crates/clients/src/peek.rs.
//
// `layout` is always a layout JSON (game/layout/spec.hpp) of `layout_size` bytes, as the
// NosVibeBOT app keeps it. Every function returns the number of bytes it wrote to
// `buffer` (UTF-8, no terminator), or 0 when there is nothing to report or it does not fit
// in `capacity` bytes. None of them throws; all are safe to call from several threads.

#include <cstddef>

extern "C" {

/// Reads the character and map of the game client behind `process` (a handle that allows
/// reading its memory) and writes them as the JSON of a `GameState`
/// (crates/game/src/world.rs). `executable` is the path of the file the process runs;
/// the layout is validated against it, once per file and layout. 0 if no character is in
/// the game or the layout does not match this build.
std::size_t nosvibebot_peek(void* process, const wchar_t* executable, const char* layout, std::size_t layout_size,
                          char* buffer, std::size_t capacity) noexcept;

/// Writes the code of the language the client runs in ("UK", "DE", ...), which names its
/// language files (NSlangData_<code>.NOS). Arguments as for nosvibebot_peek().
std::size_t nosvibebot_peek_language(void* process, const wchar_t* executable, const char* layout,
                                   std::size_t layout_size, char* buffer, std::size_t capacity) noexcept;

/// Checks a layout against the executable at `executable` and writes the outcome as JSON:
///   { "ok": bool, "checks": [{ "kind", "name", "ok", "detail" }, ...] }
/// or { "error": "..." } if the layout or the file cannot be read.
std::size_t nosvibebot_check_layout(const wchar_t* executable, const char* layout, std::size_t layout_size,
                                  char* buffer, std::size_t capacity) noexcept;

/// Looks something up in the executable at `executable`, to help write a layout. `request`
/// is JSON, one of:
///   { "pattern": "A1 ?? ?? ?? ?? 8B 00", "operand": 1 }  where the pattern occurs (and the
///                                                        32-bit value at `operand`, if given)
///   { "class": "TPlayerObjManager" }                     the VMT and instance size of a class
/// and the answer is { "matches": [{ "address", "operand"? }], "count" }, or
/// { "classes": [{ "vmt", "size" }] }, or { "error": "..." }. Addresses are "0x" hex strings.
std::size_t nosvibebot_probe(const wchar_t* executable, const char* request, std::size_t request_size, char* buffer,
                           std::size_t capacity) noexcept;

/// Writes a layout with every entry this version of NosVibeBOT needs and no values.
std::size_t nosvibebot_layout_template(char* buffer, std::size_t capacity) noexcept;

}  // extern "C"
