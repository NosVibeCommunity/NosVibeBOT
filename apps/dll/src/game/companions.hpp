#pragma once

// The pets and the partner that follow the character, and their skills.
//
// The game keeps every companion that follows the character in its companion manager
// (TCtrlObjManagerList); the skills sit in two widgets of their own, one for the pet and one
// for the partner, three keys each. Using a skill runs the routine the skill's key runs, on
// the game's thread (see actions.hpp).

#include <cstdint>
#include <optional>
#include <vector>

#include "game/actions.hpp"
#include "game/client.hpp"
#include "game/skills.hpp"

namespace nosvibebot::game {

enum class CompanionKind : std::uint8_t { kPet, kPartner };

/// A skill of a companion, on the key the game puts it on.
struct CompanionSkill {
    std::uint8_t slot = 0;  // the key, 0..2
    Skill skill;            // `castable` is false for what the companion's keys do not cast
};

/// A pet or partner that follows the character.
struct Companion {
    std::uint32_t id = 0;  // its id among the NPCs of the map
    CompanionKind kind = CompanionKind::kPet;
    /// The skills the game shows for its kind. The game has one set for the pet and one for
    /// the partner, so two companions of a kind would list the same skills.
    std::vector<CompanionSkill> skills;
};

/// The companions that follow the character; empty while no character is in the game.
std::optional<std::vector<Companion>> read_companions(const layout::ResolvedLayout& layout);

/// Uses the skill on key `slot` of the pet's or the partner's skills, as the key does. With
/// a `target`, the companions first get it as their own target (or, with `select`, it first
/// becomes the game's target, as a click on it does); without one, the game uses the
/// companion's target, or its own.
///
/// Throws Error(kUnavailable) when no character is in the game, the game is busy, the key
/// holds no skill, its cooldown runs or the target is gone, and Error(kInvalidParams) when
/// the key holds something the companions cannot cast.
void use_companion_skill(GameClient& game, CompanionKind kind, std::uint8_t slot, std::optional<EntityRef> target,
                         bool select);

}  // namespace nosvibebot::game
