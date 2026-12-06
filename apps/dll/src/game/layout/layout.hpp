#pragma once

// ============================================================================
//  Everything this DLL knows about the internals of the game client.
//
//  The DLL itself only knows *what* it needs — the names and types listed in layout.def:
//    1. globals   — where the game's root objects are, found by code signatures
//    2. functions — routines of the game we call or hook, found by their first instructions
//    3. classes   — the Delphi classes we rely on, and the size they had
//    4. fields    — offsets inside those classes
//    5. constants — flags, sizes and codes the game uses
//
//  The values (signatures, offsets, sizes, constants) are a layout JSON: a file per version
//  of the game executable in the data folder of the NosVibeBOT app, which passes it to the
//  DLL with `layout.load` (see spec.hpp for the format). Nothing about the client is
//  compiled in.
//
//  After a game update, check the layout against the new executable — in the UI
//  (Game layouts -> Check) or with `pnpm check:client "<exe>" <layout.json>` — fix what
//  it reports, re-verifying each value in Ghidra, and save it under the new version.
//  The injected DLL runs the same checks and refuses to read a client that fails them.
// ============================================================================

#include <array>
#include <atomic>
#include <cstddef>
#include <cstdint>

#include "game/layout/types.hpp"

namespace nosvibebot::game::layout {

// ---------------------------------------------------------------------------
// What is compiled in: facts about the game that are not part of a layout.
// ---------------------------------------------------------------------------

/// Window class of the game's main window; its thread is the one the game runs on.
inline constexpr wchar_t kMainWindowClass[] = L"TNosTaleMainF";

namespace character_select {
inline constexpr std::uint8_t kSlotCount = 4;
}  // namespace character_select

namespace server_entry {
/// The server selection colours a channel by which of these its load reaches.
inline constexpr std::int16_t kLoadLevels[] = {4, 12, 19};
}  // namespace server_entry

// Types of the fields that are arrays (a macro argument cannot hold their commas).
using CharacterSlots = std::uint8_t;  // the first byte of character_select::kSlotCount records
using SlotButtons = std::array<std::uint32_t, character_select::kSlotCount>;
using ServerRows = std::array<std::int16_t, 50>;
using ChannelRows = std::array<std::int16_t, 20>;
using FishSlots = std::array<std::uint8_t, 4>;
using WigglerTracks = std::array<std::uint32_t, 5>;
using ShootingTracks = std::array<std::uint32_t, 3>;

// ---------------------------------------------------------------------------
// The entries of layout.def, numbered.
// ---------------------------------------------------------------------------

enum class Global {
#define NOSVIBEBOT_GLOBAL(name) name,
#include "game/layout/layout.def"
    kCount,
};

enum class Function {
#define NOSVIBEBOT_FUNCTION(name) name,
#include "game/layout/layout.def"
    kCount,
};

enum class Class {
#define NOSVIBEBOT_CLASS(name) name,
#include "game/layout/layout.def"
    kCount,
    /// The owner of a field whose class is not tracked; nothing can be checked about it.
    kUntracked,
};

enum class FieldId {
#define NOSVIBEBOT_FIELD(group, name, type, owner) group##_##name,
#include "game/layout/layout.def"
    kCount,
};

enum class ConstantId {
#define NOSVIBEBOT_CONSTANT(group, name, type) group##_##name,
#include "game/layout/layout.def"
    kCount,
};

template <class Enum>
inline constexpr std::size_t kCountOf = static_cast<std::size_t>(Enum::kCount);

/// Names of the entries, as the layout JSON spells them.
inline constexpr const char* kGlobalNames[] = {
#define NOSVIBEBOT_GLOBAL(name) #name,
#include "game/layout/layout.def"
};
inline constexpr const char* kFunctionNames[] = {
#define NOSVIBEBOT_FUNCTION(name) #name,
#include "game/layout/layout.def"
};
inline constexpr const char* kClassNames[] = {
#define NOSVIBEBOT_CLASS(name) #name,
#include "game/layout/layout.def"
};

/// What can be checked about a field without knowing its offset.
struct FieldInfo {
    const char* key;  // "group.name"
    Class owner;
    std::uint32_t size;
};

inline constexpr FieldInfo kFields[] = {
#define NOSVIBEBOT_FIELD(group, name, type, owner) {#group "." #name, Class::owner, sizeof(type)},
#include "game/layout/layout.def"
};

inline constexpr const char* kConstantNames[] = {
#define NOSVIBEBOT_CONSTANT(group, name, type) #group "." #name,
#include "game/layout/layout.def"
};

static_assert(std::size(kGlobalNames) == kCountOf<Global>);
static_assert(std::size(kFunctionNames) == kCountOf<Function>);
static_assert(std::size(kClassNames) == kCountOf<Class>);
static_assert(std::size(kFields) == kCountOf<FieldId>);
static_assert(std::size(kConstantNames) == kCountOf<ConstantId>);

// ---------------------------------------------------------------------------
// The values of a loaded layout, and where the code finds them.
// ---------------------------------------------------------------------------

/// The field offsets and constants of one layout.
struct Values {
    std::array<std::uint32_t, kCountOf<FieldId>> fields{};
    std::array<std::uint32_t, kCountOf<ConstantId>> constants{};
};

/// The values the fields and constants below read on this thread: those of the innermost
/// ValuesScope, else those install() made global, else all zero (nothing loaded yet — the
/// game layer refuses to read before a layout is loaded, see GameClient::layout()).
const Values& current();

/// Makes `values` what every thread reads from now on. They must live as long as the
/// process; a layout is installed once and never freed.
void install(const Values* values);

/// While one of these lives, the current thread reads `values` instead of the installed
/// ones. For code that reads several clients, each with its own layout (src/peek).
class ValuesScope final {
public:
    explicit ValuesScope(const Values& values);
    ~ValuesScope();
    ValuesScope(const ValuesScope&) = delete;
    ValuesScope& operator=(const ValuesScope&) = delete;

private:
    const Values* previous_;
};

/// A field of type `T` inside an object. Read it with memory::read().
template <class T>
struct Field {
    FieldId id;

    std::uint32_t offset() const { return current().fields[static_cast<std::size_t>(id)]; }
};

/// A number the game uses; converts to its type.
template <class T>
struct Constant {
    ConstantId id;

    T value() const { return static_cast<T>(current().constants[static_cast<std::size_t>(id)]); }
    operator T() const { return value(); }
};

// The entries of layout.def, by name: `layout::player::kName`, `layout::portal::kSize`.
#define NOSVIBEBOT_FIELD(group, name, type, owner) \
    namespace group {                            \
    inline constexpr Field<type> name{FieldId::group##_##name}; \
    }
#define NOSVIBEBOT_CONSTANT(group, name, type) \
    namespace group {                        \
    inline constexpr Constant<type> name{ConstantId::group##_##name}; \
    }
#include "game/layout/layout.def"

}  // namespace nosvibebot::game::layout
