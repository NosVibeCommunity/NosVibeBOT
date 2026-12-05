#include "game/friends.hpp"

#include <string>

#include "error.hpp"
#include "game/call.hpp"
#include "game/layout/layout.hpp"
#include "game/login.hpp"
#include "game/memory.hpp"
#include "game/on_game_thread.hpp"

namespace nosvibebot::game {
namespace {

using layout::Class;
using layout::Function;
using layout::Global;
using layout::ResolvedLayout;
using memory::Address;

// More than the friend list holds; a larger count means the list is being rebuilt.
constexpr std::int32_t kMaxFriends = 1000;

[[noreturn]] void unavailable(const std::string& why) {
    throw Error(ErrorCode::kUnavailable, why);
}

/// The records of the friend list. Throws while no character is in the game.
std::vector<Address> friend_records(const ResolvedLayout& layout) {
    if (read_screen(layout) != Screen::kInGame) unavailable("no character is in the game");
    const Address widget = memory::global(layout.address(Global::kFriendList));
    if (!memory::is_instance(widget, layout.vmt(Class::kFriendList))) unavailable("the friend list is not ready");

    const Address list = memory::pointer(widget, layout::friend_list::kFriends);
    const auto count = memory::read(list, layout::friend_list::kCount);
    const Address items = memory::pointer(list, layout::friend_list::kItems);
    if (!count || *count <= 0 || *count > kMaxFriends || items == 0) return {};

    std::vector<std::uint32_t> pointers(static_cast<std::size_t>(*count));
    if (!memory::copy(items, pointers.data(), pointers.size() * sizeof(std::uint32_t))) return {};

    std::vector<Address> records;
    for (const Address record : pointers) {
        if (record != 0) records.push_back(record);
    }
    return records;
}

}  // namespace

std::vector<Friend> read_friends(const ResolvedLayout& layout) {
    namespace fields = layout::friend_entry;
    std::vector<Friend> friends;
    for (const Address record : friend_records(layout)) {
        const auto id = memory::read(record, fields::kId);
        if (!id || *id <= 0) continue;
        friends.push_back({static_cast<std::uint32_t>(*id),
                           memory::c_string(memory::pointer(record, fields::kName)),
                           memory::read(record, fields::kOnline).value_or(0) != 0,
                           memory::read(record, fields::kRelation).value_or(0)});
    }
    return friends;
}

void join_miniland(GameClient& game, std::uint32_t friend_id) {
    const auto& layout = game.layout();
    on_game_thread([&] {
        bool listed = false;
        for (const Address record : friend_records(layout)) {
            if (memory::read(record, layout::friend_entry::kId) == static_cast<std::int32_t>(friend_id)) listed = true;
        }
        if (!listed) unavailable("the character is not on the friend list");

        const Address game_object = memory::global(layout.address(Global::kGame));
        if (game_object == 0) unavailable("the game is not ready");
        call_game(layout, {.routine = Function::kJoinMiniland, .eax = game_object, .edx = friend_id});
        return true;
    });
}

}  // namespace nosvibebot::game
