#pragma once

// Wire protocol of the local pipe between the DLL and NosVibeBOT (the app).
//
// Each message is one frame: a little-endian u32 byte length followed by that many bytes
// of UTF-8 JSON. Mirrors crates/link/src/wire.rs — keep both in sync, and bump
// kProtocolVersion on any incompatible change.
//
//   DLL -> app   {"type":"hello","protocol":5,"version":"0.2.0"}          first frame
//   app -> DLL   {"type":"request","id":7,"method":"player.get","params":null}
//   DLL -> app   {"type":"response","id":7,"result":{...}}
//                  {"type":"response","id":7,"error":{"code":"unavailable","message":"..."}}
//   DLL -> app   {"type":"event","event":"packets","data":{"packets":[...],"dropped":0}}
//
// The first call of an app is `layout.load`, with the layout the NosVibeBOT app has for
// this version of the game; until then every method that reads the game fails with
// `layout_missing`.
//
// Events are sent unprompted, but only after the app asked for them with a method
// (`packets` after `packets.configure`), and stop when the connection ends.
//
// The methods live in src/api; the error codes in src/error.hpp.

#include <cstdint>

namespace nosvibebot::ipc {

inline constexpr wchar_t kPipeName[] = LR"(\\.\pipe\NosVibeBOT.Brain)";
inline constexpr std::uint32_t kProtocolVersion = 5;
inline constexpr std::uint32_t kMaxFrameBytes = 1024 * 1024;

}  // namespace nosvibebot::ipc
