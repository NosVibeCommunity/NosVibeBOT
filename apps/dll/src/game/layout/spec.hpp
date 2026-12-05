#pragma once

// A layout as the NosVibeBOT app hands it out: the values of every entry of layout.def for
// one version of the game executable.
//
//   {
//     "globals":   { "kPlayerManager": { "pattern": "8B 15 ?? ?? ?? ?? 8B 12", "operand": 2 }, ... },
//     "functions": { "kSendPacket":    { "pattern": "53 56 8B F2 8B D8" }, ... },
//     "classes":   { "kPlayerManager": { "name": "TPlayerObjManager", "size": "0xb8" }, ... },
//     "fields":    { "player.kName":   { "offset": "0x1f8" }, ... },
//     "constants": { "player.kClassMask": { "value": "0x7f" }, ... }
//   }
//
// A pattern is hex bytes separated by spaces, `??` for a byte that varies between builds;
// it must occur exactly once in the executable. A global's `operand` is where in its
// pattern the 32-bit address of the global is. Numbers may be JSON numbers or strings,
// decimal or "0x" hex. Every entry may carry a "note"; it is ignored here.

#include <array>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include <nlohmann/json_fwd.hpp>

#include "game/layout/layout.hpp"

namespace nosvibebot::game::layout {

/// A global of the game, located by the code that uses it: `pattern` occurs exactly once
/// in the executable, and the global's address is the 32-bit operand `operand` bytes into it.
struct GlobalSignature {
    std::string pattern;
    std::uint32_t operand = 0;
};

/// A routine of the game, located by its first instructions.
struct FunctionSignature {
    std::string pattern;
};

/// A Delphi class of the game, located by its name. `instance_size` is the size the field
/// offsets were verified against.
struct ClassInfo {
    std::string name;
    std::uint32_t instance_size = 0;
};

/// A parsed layout. An entry the layout does not have is empty; resolve() reports it.
struct Spec {
    std::array<std::optional<GlobalSignature>, kCountOf<Global>> globals;
    std::array<std::optional<FunctionSignature>, kCountOf<Function>> functions;
    std::array<std::optional<ClassInfo>, kCountOf<Class>> classes;
    std::array<std::optional<std::uint32_t>, kCountOf<FieldId>> fields;
    std::array<std::optional<std::uint32_t>, kCountOf<ConstantId>> constants;

    /// Entries the layout has that this DLL does not know (a newer layout): "fields.x.kY".
    std::vector<std::string> unknown;
};

/// Reads a layout. Throws std::runtime_error, naming the entry, if it is not shaped as above.
Spec parse_spec(const nlohmann::json& layout);

/// The same from JSON text.
Spec parse_spec(std::string_view text);

/// A layout with every entry of layout.def and no values, to start a new one from.
nlohmann::json spec_template();

}  // namespace nosvibebot::game::layout
