#include "game/skills.hpp"

#include "game/layout/layout.hpp"
#include "game/memory.hpp"
#include "game/object.hpp"
#include "game/slots.hpp"

namespace nosvibebot::game {
namespace {

using memory::Address;

/// The cooldown the skill in `content` is in, if any. `clock` is the game's clock now.
std::optional<Cooldown> read_cooldown(Address content, std::optional<std::uint32_t> clock) {
    namespace fields = layout::slot_content;
    const auto length = memory::read(content, fields::kCooldown);
    const auto used_at = memory::read(content, fields::kUsedAt);
    if (!clock || !length || !used_at || *length == 0 || *used_at == 0) return std::nullopt;

    // The clock wraps around; unsigned subtraction keeps the difference right when it does.
    const std::uint64_t total = std::uint64_t{*length} * fields::kCooldownUnitMs;
    const std::uint32_t elapsed = *clock - *used_at;
    if (total > UINT32_MAX || elapsed >= total) return std::nullopt;
    return Cooldown{static_cast<std::uint32_t>(total), static_cast<std::uint32_t>(total - elapsed)};
}

std::optional<SkillTarget> read_target(Address data) {
    const auto target = memory::read(data, layout::skill_data::kTarget);
    if (!target || *target < 0 || *target > static_cast<std::int32_t>(SkillTarget::kCell)) return std::nullopt;
    return static_cast<SkillTarget>(*target);
}

/// The slots of the skill bar; empty while it does not exist.
std::optional<std::vector<FilledSlot>> read_bar(const layout::ResolvedLayout& layout) {
    const Address bar = memory::global(layout.address(layout::Global::kSkillBar));
    if (!memory::is_instance(bar, layout.vmt(layout::Class::kSkillBar))) return std::nullopt;
    return read_slots(layout, memory::pointer(bar, layout::skill_bar::kSkills));
}

}  // namespace

std::optional<Skill> read_skill(const FilledSlot& slot, std::optional<std::uint32_t> clock, std::int16_t cast_category) {
    const auto vnum = memory::read(slot.data, layout::skill_data::kVnum);
    if (!vnum || *vnum <= 0) return std::nullopt;

    Skill skill;
    skill.vnum = static_cast<std::uint32_t>(*vnum);
    skill.cast_id = clamp_to<std::uint16_t>(memory::read(slot.data, layout::skill_data::kCastId));
    skill.name = memory::c_string(memory::pointer(slot.data, layout::skill_data::kName));
    skill.icon = slot.icon;
    skill.range = clamp_to<std::uint16_t>(memory::read(slot.data, layout::skill_data::kRange));
    skill.target = read_target(slot.data);
    skill.castable = memory::read(slot.data, layout::skill_data::kCategory) == cast_category;
    skill.cooldown = read_cooldown(slot.content, clock);
    return skill;
}

std::optional<std::vector<Skill>> read_skills(const layout::ResolvedLayout& layout) {
    const auto bar = read_bar(layout);
    if (!bar) return std::nullopt;

    const auto clock = memory::read<std::uint32_t>(layout.address(layout::Global::kClock));
    std::vector<Skill> skills;
    for (const FilledSlot& slot : *bar) {
        auto skill = read_skill(slot, clock, layout::skill_data::kCastCategory);
        if (!skill) continue;
        skill->cast_id = slot.index;  // the `sr` handler finds the skills of the bar by it
        skills.push_back(std::move(*skill));
    }
    return skills;
}

Address find_skill_data(const layout::ResolvedLayout& layout, std::uint16_t cast_id) {
    for (const FilledSlot& slot : read_bar(layout).value_or(std::vector<FilledSlot>{})) {
        if (slot.index == cast_id) return slot.data;
    }
    return 0;
}

}  // namespace nosvibebot::game
