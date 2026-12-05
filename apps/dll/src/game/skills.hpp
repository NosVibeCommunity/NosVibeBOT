#pragma once

#include <cstdint>
#include <optional>
#include <string>
#include <vector>

#include "game/layout/resolver.hpp"
#include "game/memory.hpp"

namespace nosvibebot::game {

/// A cooldown that is running.
struct Cooldown {
    std::uint32_t total_ms = 0;
    std::uint32_t remaining_ms = 0;  // at the moment it was read
};

/// What a skill is cast on.
enum class SkillTarget : std::uint8_t {
    kEntity,        // somebody else, who must be targeted first
    kSelf,
    kSelfOrEntity,  // the target if there is one, the caster otherwise
    kCell,          // a place on the map
};

/// A skill the character has.
struct Skill {
    std::uint32_t vnum = 0;     // which skill it is, in the game's skill data
    std::uint16_t cast_id = 0;  // what the packets that use the skill call it
    std::string name;           // UTF-8, in the game's language
    std::uint16_t icon = 0;     // id in the game's icon archive
    std::uint16_t range = 0;    // how far it reaches, in cells
    std::optional<SkillTarget> target;  // empty if the game says something this DLL does not know
    /// False for what the skill bar lists but the character cannot cast, such as a passive skill.
    bool castable = false;
    /// Present while the skill cannot be used again yet.
    std::optional<Cooldown> cooldown;
};

struct FilledSlot;

/// The skill a slot holds; empty if it holds none. `clock` is the game's clock now, and
/// `cast_category` the category of the skills the slot's keys can cast.
std::optional<Skill> read_skill(const FilledSlot& slot, std::optional<std::uint32_t> clock, std::int16_t cast_category);

/// Reads the skills the character has now. Empty while the game's skill bar does not
/// exist (no character is in the game).
std::optional<std::vector<Skill>> read_skills(const layout::ResolvedLayout& layout);

/// The game's record of the skill with this cast id, to hand to its routine for using a
/// skill; 0 if the character has no such skill.
memory::Address find_skill_data(const layout::ResolvedLayout& layout, std::uint16_t cast_id);

}  // namespace nosvibebot::game
