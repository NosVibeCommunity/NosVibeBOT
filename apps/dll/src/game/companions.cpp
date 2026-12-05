#include "game/companions.hpp"

#include <string>

#include "error.hpp"
#include "game/call.hpp"
#include "game/entities.hpp"
#include "game/layout/layout.hpp"
#include "game/memory.hpp"
#include "game/on_game_thread.hpp"
#include "game/slots.hpp"

namespace nosvibebot::game {
namespace {

using layout::Class;
using layout::Function;
using layout::Global;
using layout::ResolvedLayout;
using memory::Address;

// More than a character can have with it; a larger count means the list is being torn down.
constexpr std::int32_t kMaxCompanions = 16;

[[noreturn]] void unavailable(const std::string& why) {
    throw Error(ErrorCode::kUnavailable, why);
}

bool in_game(const ResolvedLayout& layout) {
    const Address manager = memory::global(layout.address(Global::kPlayerManager));
    return memory::is_instance(manager, layout.vmt(Class::kPlayerManager)) &&
           memory::read(manager, layout::player_manager::kInGame).value_or(0) != 0;
}

/// A companion's map object and its kind; empty if it is neither a pet nor a partner.
std::optional<CompanionKind> kind_of(Address object) {
    if (memory::read(object, layout::npc::kIsPet).value_or(0) != 0) return CompanionKind::kPet;
    if (memory::read(object, layout::npc::kIsPartner).value_or(0) != 0) return CompanionKind::kPartner;
    return std::nullopt;
}

/// The managers of the pets and the partner that follow the character, with their map
/// objects (TMapNpcObj).
std::vector<std::pair<Address, Address>> managers(const ResolvedLayout& layout) {
    const Address list = memory::global(layout.address(Global::kCompanions));
    if (!memory::is_instance(list, layout.vmt(Class::kCompanionList))) return {};

    const auto count = memory::read(list, layout::companion_list::kCount);
    const Address items = memory::pointer(list, layout::companion_list::kItems);
    if (!count || *count <= 0 || *count > kMaxCompanions || items == 0) return {};

    std::vector<std::uint32_t> pointers(static_cast<std::size_t>(*count));
    if (!memory::copy(items, pointers.data(), pointers.size() * sizeof(std::uint32_t))) return {};

    std::vector<std::pair<Address, Address>> result;
    for (const Address manager : pointers) {
        if (!memory::is_instance(manager, layout.vmt(Class::kCompanion))) continue;
        const Address object = memory::pointer(manager, layout::companion::kObject);
        if (memory::is_instance(object, layout.vmt(Class::kNpc))) result.emplace_back(manager, object);
    }
    return result;
}

/// The filled slots of the pet's or the partner's skill keys; empty while the game shows none.
std::vector<FilledSlot> skill_slots(const ResolvedLayout& layout, CompanionKind kind) {
    const bool pet = kind == CompanionKind::kPet;
    const Address bar = memory::global(layout.address(pet ? Global::kPetSkillBar : Global::kPartnerSkillBar));
    if (!memory::is_instance(bar, layout.vmt(pet ? Class::kPetSkillBar : Class::kPartnerSkillBar))) return {};
    const Address list =
        memory::pointer(bar, pet ? layout::pet_skill_bar::kSkills : layout::partner_skill_bar::kSkills);
    return read_slots(layout, list);
}

std::vector<CompanionSkill> read_companion_skills(const ResolvedLayout& layout, CompanionKind kind,
                                                  std::optional<std::uint32_t> clock) {
    std::vector<CompanionSkill> skills;
    for (const FilledSlot& slot : skill_slots(layout, kind)) {
        auto skill = read_skill(slot, clock, layout::skill_data::kCompanionCastCategory);
        if (skill) skills.push_back({static_cast<std::uint8_t>(slot.index), std::move(*skill)});
    }
    return skills;
}

}  // namespace

std::optional<std::vector<Companion>> read_companions(const ResolvedLayout& layout) {
    if (!in_game(layout)) return std::nullopt;

    const auto clock = memory::read<std::uint32_t>(layout.address(Global::kClock));
    std::optional<std::vector<CompanionSkill>> skills[2];
    std::vector<Companion> companions;
    for (const auto& [manager, object] : managers(layout)) {
        const auto kind = kind_of(object);
        const auto id = memory::read(object, layout::map_object::kId);
        if (!kind || !id) continue;

        auto& known = skills[static_cast<std::size_t>(*kind)];
        if (!known) known = read_companion_skills(layout, *kind, clock);
        companions.push_back({*id, *kind, *known});
    }
    return companions;
}

void use_companion_skill(GameClient& game, CompanionKind kind, std::uint8_t slot, std::optional<EntityRef> target,
                         bool select) {
    const auto& layout = game.layout();
    on_game_thread([&] {
        if (!in_game(layout)) unavailable("no character is in the game");
        const Address game_object = memory::global(layout.address(Global::kGame));
        if (game_object == 0) unavailable("the game is not ready");

        std::optional<FilledSlot> key;
        for (const FilledSlot& filled : skill_slots(layout, kind)) {
            if (filled.index == slot) key = filled;
        }
        if (!key) unavailable("the companion has no skill on that key");
        if (memory::read(key->data, layout::skill_data::kCategory) != layout::skill_data::kCompanionCastCategory) {
            throw Error(ErrorCode::kInvalidParams, "the companions do not cast what is on that key");
        }
        // The buttons and keys hand the routine this flag; it does nothing without it.
        if (memory::read(key->content, layout::slot_content::kUsedAt).value_or(1) != 0) {
            unavailable("the skill is cooling down");
        }

        if (target) {
            const Address object = find_object(layout, target->type, target->id);
            if (object == 0) unavailable("the target is no longer on the map");
            const bool at_entity = memory::read(key->data, layout::skill_data::kTarget) ==
                                   static_cast<std::int32_t>(SkillTarget::kEntity);
            if (select) {
                call_game(layout, {.routine = Function::kSelectTarget, .eax = game_object, .edx = object});
            } else if (at_entity) {
                // The routine prefers a companion's own target to the game's: give it ours.
                for (const auto& [manager, companion] : managers(layout)) {
                    if (kind_of(companion) != kind) continue;
                    const GameCall call{
                        .routine = Function::kCompanionAttack, .eax = manager, .edx = object, .ecx = object, .stack = {0}};
                    call_game(layout, call);
                }
            }
        }

        const Function routine = kind == CompanionKind::kPet ? Function::kPetSkill : Function::kPartnerSkill;
        call_game(layout, {.routine = routine, .eax = game_object, .edx = key->data, .ecx = 1});
        return true;
    });
}

}  // namespace nosvibebot::game
