#include "game/actions.hpp"

#include <chrono>
#include <string>
#include <vector>

#include "error.hpp"
#include "game/call.hpp"
#include "game/game_thread.hpp"
#include "game/inventory.hpp"
#include "game/layout/layout.hpp"
#include "game/memory.hpp"
#include "game/skills.hpp"

namespace nosvibebot::game {
namespace {

using layout::Class;
using layout::Function;
using layout::Global;
using layout::ResolvedLayout;
using memory::Address;

/// How long the game gets to start on an action.
constexpr auto kActionTimeout = std::chrono::seconds(2);
// More than a character can have with it; a larger count means the list is being torn down.
constexpr std::int32_t kMaxCompanions = 16;

[[noreturn]] void unavailable(const std::string& why) {
    throw Error(ErrorCode::kUnavailable, why);
}

/// Runs `action` on the game's thread and returns its result. What it throws is thrown
/// here, on the calling thread.
template <class Action>
auto on_game_thread(Action&& action) {
    std::optional<decltype(action())> result;
    std::optional<Error> error;
    const bool started = game_thread::run(
        [&] {
            try {
                result = action();
            } catch (const Error& e) {
                error = e;
            } catch (const std::exception& e) {
                error = Error(ErrorCode::kInternal, e.what());
            }
        },
        kActionTimeout);
    if (!started) unavailable("the game is busy and did not take the action");
    if (error) throw *error;
    return *result;
}

/// The game's manager of the character. Throws while no character is in the game.
Address player_manager(const ResolvedLayout& layout) {
    const Address manager = memory::global(layout.address(Global::kPlayerManager));
    if (!memory::is_instance(manager, layout.vmt(Class::kPlayerManager)) ||
        memory::read(manager, layout::player_manager::kInGame).value_or(0) == 0) {
        unavailable("no character is in the game");
    }
    return manager;
}

/// The object most of the game's input handlers are methods of.
Address game_object(const ResolvedLayout& layout) {
    const Address game = memory::global(layout.address(Global::kGame));
    if (game == 0) unavailable("the game is not ready");
    return game;
}

Address object_of(const ResolvedLayout& layout, EntityRef entity) {
    const Address object = find_object(layout, entity.type, entity.id);
    if (object == 0) unavailable("the target is no longer on the map");
    return object;
}

/// The managers of the pets and the partner that follow the character.
std::vector<Address> companions(const ResolvedLayout& layout) {
    const Address list = memory::global(layout.address(Global::kCompanions));
    if (!memory::is_instance(list, layout.vmt(Class::kCompanionList))) return {};

    const auto count = memory::read(list, layout::companion_list::kCount);
    const Address items = memory::pointer(list, layout::companion_list::kItems);
    if (!count || *count <= 0 || *count > kMaxCompanions || items == 0) return {};

    std::vector<std::uint32_t> pointers(static_cast<std::size_t>(*count));
    if (!memory::copy(items, pointers.data(), pointers.size() * sizeof(std::uint32_t))) return {};

    std::vector<Address> managers;
    for (const Address manager : pointers) {
        if (memory::is_instance(manager, layout.vmt(Class::kCompanion)) &&
            memory::is_instance(memory::pointer(manager, layout::companion::kObject), layout.vmt(Class::kNpc))) {
            managers.push_back(manager);
        }
    }
    return managers;
}

/// A cell the way the game's walking routines take it.
std::uintptr_t packed(Position cell) {
    return (std::uintptr_t{cell.y} << 16) | cell.x;
}

/// For actions that have nothing to report.
struct Done {};

}  // namespace

bool Actions::walk(Position cell) {
    const auto& layout = game_.layout();
    return on_game_thread([&] {
        const Address manager = player_manager(layout);
        // A click on the ground first drops the attack the character was about to make.
        call_game(layout, {.routine = Function::kCancelAction, .eax = manager});
        return as_bool(call_game(layout, {.routine = Function::kWalk, .eax = manager, .edx = packed(cell), .stack = {1}}));
    });
}

void Actions::stop() {
    const auto& layout = game_.layout();
    on_game_thread([&] {
        const Address manager = player_manager(layout);
        call_game(layout, {.routine = Function::kCancelAction, .eax = manager});
        call_game(layout, {.routine = Function::kStopWalking, .eax = manager});
        return Done{};
    });
}

void Actions::use_skill(std::uint16_t cast_id, std::optional<EntityRef> target, bool select) {
    const auto& layout = game_.layout();
    on_game_thread([&] {
        const Address manager = player_manager(layout);
        const Address game = game_object(layout);
        const Address skill = find_skill_data(layout, cast_id);
        if (skill == 0) unavailable("the character has no such skill");
        const Address object = target ? object_of(layout, *target) : 0;

        if (object != 0 && select) call_game(layout, {.routine = Function::kSelectTarget, .eax = game, .edx = object});
        // Chooses the skill and, like its key, casts it on whatever the game has targeted.
        call_game(layout, {.routine = Function::kUseSkill, .eax = game, .edx = skill, .ecx = 1});
        // Without a selection the game has no target of its own, or another one: point
        // the attack it just prepared at ours.
        const bool on_self = memory::read(skill, layout::skill_data::kTarget) == static_cast<std::int32_t>(SkillTarget::kSelf);
        if (object != 0 && !select && !on_self) {
            call_game(layout, {.routine = Function::kAttack, .eax = manager, .edx = object});
        }
        return Done{};
    });
}

void Actions::use_item(std::uint32_t vnum, std::optional<EntityRef> target) {
    const auto& layout = game_.layout();
    on_game_thread([&] {
        player_manager(layout);
        const Address game = game_object(layout);
        const Address content = find_item_content(layout, vnum);
        if (content == 0) unavailable("the character has no such item");
        // The routine takes no target of its own: it uses the item on the game's target.
        if (target) call_game(layout, {.routine = Function::kSelectTarget, .eax = game, .edx = object_of(layout, *target)});
        call_game(layout, {.routine = Function::kUseItem, .eax = game, .edx = content});
        return Done{};
    });
}

void Actions::pick_up(std::uint32_t item_id) {
    const auto& layout = game_.layout();
    on_game_thread([&] {
        const Address manager = player_manager(layout);
        const Address item = object_of(layout, {EntityType::kItem, item_id});
        // The routine reads its caller's return address through EBP and goes on only if it
        // lies in the game's code; with no frame there it would fault instead.
        const GameCall call{.routine = Function::kPickUp, .eax = manager, .edx = item, .caller_frame = true};
        if (!as_bool(call_game(layout, call))) unavailable("the game did not go for the item");
        return Done{};
    });
}

void Actions::collect(std::uint32_t npc_id) {
    const auto& layout = game_.layout();
    on_game_thread([&] {
        const Address manager = player_manager(layout);
        const Address npc = object_of(layout, {EntityType::kNpc, npc_id});
        call_game(layout, {.routine = Function::kTalkToNpc, .eax = manager, .edx = npc});
        return Done{};
    });
}

void Actions::target(EntityRef entity) {
    const auto& layout = game_.layout();
    on_game_thread([&] {
        player_manager(layout);
        const Address object = object_of(layout, entity);
        call_game(layout, {.routine = Function::kSelectTarget, .eax = game_object(layout), .edx = object});
        return Done{};
    });
}

void Actions::rest(std::optional<bool> rest) {
    const auto& layout = game_.layout();
    on_game_thread([&] {
        const Address manager = player_manager(layout);
        const Address game = game_object(layout);
        if (rest) {
            const Address character = memory::pointer(manager, layout::player_manager::kPlayer);
            const auto state = memory::read(character, layout::moving_object::kActionState);
            if (!state) unavailable("the character cannot be read");
            if ((*state == layout::moving_object::kRestingState) == *rest) return Done{};
        }
        // The key toggles: the game asks the server, which sits the character down or up.
        const auto action = static_cast<std::uintptr_t>(layout::game_action::kRest.value());
        call_game(layout, {.routine = Function::kGameAction, .eax = game, .edx = action});
        return Done{};
    });
}

std::uint32_t Actions::walk_companions(Position cell) {
    const auto& layout = game_.layout();
    return on_game_thread([&] {
        player_manager(layout);
        std::uint32_t walking = 0;
        for (const Address manager : companions(layout)) {
            const GameCall call{.routine = Function::kCompanionWalk, .eax = manager, .edx = packed(cell), .stack = {1, 0}};
            if (as_bool(call_game(layout, call))) ++walking;
        }
        return walking;
    });
}

std::uint32_t Actions::attack_with_companions(EntityRef target) {
    const auto& layout = game_.layout();
    return on_game_thread([&] {
        player_manager(layout);
        const Address object = object_of(layout, target);
        std::uint32_t ordered = 0;
        for (const Address manager : companions(layout)) {
            const GameCall call{.routine = Function::kCompanionAttack, .eax = manager, .edx = object, .ecx = object, .stack = {0}};
            if (call_game(layout, call)) ++ordered;
        }
        return ordered;
    });
}

}  // namespace nosvibebot::game
