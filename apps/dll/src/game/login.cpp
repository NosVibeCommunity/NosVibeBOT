#include "game/login.hpp"

#include <algorithm>
#include <array>
#include <cstring>
#include <string>

#include "error.hpp"
#include "game/call.hpp"
#include "game/layout/layout.hpp"
#include "game/memory.hpp"
#include "game/on_game_thread.hpp"

namespace nosvibebot::game {
namespace {

using layout::Class;
using layout::Function;
using layout::Global;
using layout::ResolvedLayout;
using memory::Address;

// More entries than any server list has; a larger count means the list is being rebuilt.
constexpr std::int32_t kMaxServerEntries = 256;

[[noreturn]] void unavailable(const std::string& why) {
    throw Error(ErrorCode::kUnavailable, why);
}

/// The object a global holds, if it is an instance of `type`; 0 otherwise.
Address instance(const ResolvedLayout& layout, Global global, Class type) {
    const Address object = memory::global(layout.address(global));
    return memory::is_instance(object, layout.vmt(type)) ? object : 0;
}

bool is_shown(Address widget) {
    return widget != 0 && memory::read(widget, layout::widget::kVisible).value_or(0) != 0;
}

bool takes_clicks(Address widget) {
    return widget != 0 && memory::read(widget, layout::widget::kEnabled).value_or(0) != 0;
}

Address character_select(const ResolvedLayout& layout) {
    return instance(layout, Global::kCharacterSelect, Class::kCharacterSelect);
}

/// The server selection: a part of the login screen.
Address server_select(const ResolvedLayout& layout) {
    const Address login = instance(layout, Global::kLoginScreen, Class::kLoginScreen);
    const Address widget = memory::pointer(login, layout::login_screen::kServerSelect);
    return memory::is_instance(widget, layout.vmt(Class::kServerSelect)) ? widget : 0;
}

/// The entries of the server list, one per channel, in the order the login server sent them.
std::vector<Address> server_entries(const ResolvedLayout& layout) {
    const Address client = instance(layout, Global::kNetwork, Class::kNetworkClient);
    const Address list = memory::pointer(client, layout::network_client::kServers);
    if (!memory::is_instance(list, layout.vmt(Class::kServerList))) return {};

    const auto count = memory::read(list, layout::server_list::kCount);
    const Address items = memory::pointer(list, layout::server_list::kItems);
    if (!count || *count <= 0 || *count > kMaxServerEntries || items == 0) return {};

    std::vector<std::uint32_t> pointers(static_cast<std::size_t>(*count));
    if (!memory::copy(items, pointers.data(), pointers.size() * sizeof(std::uint32_t))) return {};

    std::vector<Address> entries;
    for (const Address entry : pointers) {
        if (entry != 0) entries.push_back(entry);
    }
    return entries;
}

std::uint8_t load_level(std::int16_t load) {
    std::uint8_t level = 0;
    for (const auto threshold : layout::server_entry::kLoadLevels) {
        if (load >= threshold) ++level;
    }
    return level;
}

/// The record of a slot of the character selection.
Address slot_record(Address widget, std::uint8_t slot) {
    return widget + layout::character_select::kSlots.offset() + slot * layout::character_select::kSlotSize.value();
}

/// What the click handlers of the server selection take as the button that was clicked:
/// the highlight the game moves over the row under the mouse, whose tag is that row. The
/// handlers read only the tag and the position, so a copy of the highlight with the row
/// put in does; nothing of the game's is changed.
struct Sender {
    /// Room for the part of a button the handlers read (layout::button::kSize bytes).
    static constexpr std::size_t kCapacity = 0x400;
    alignas(4) std::array<std::uint8_t, kCapacity> bytes{};

    std::uintptr_t address() const { return reinterpret_cast<std::uintptr_t>(bytes.data()); }
};

Sender sender(Address highlight, std::int32_t row) {
    const std::size_t size = layout::button::kSize;
    const std::size_t tag = layout::button::kTag.offset();
    if (size > Sender::kCapacity || tag + sizeof(row) > Sender::kCapacity) unavailable("the layout's button is too large");
    Sender sender;
    if (highlight != 0) memory::copy(highlight, sender.bytes.data(), size);
    std::memcpy(sender.bytes.data() + tag, &row, sizeof(row));
    return sender;
}

/// For actions that have nothing to report.
struct Done {};

}  // namespace

Screen read_screen(const ResolvedLayout& layout) {
    if (is_shown(instance(layout, Global::kWorldScreen, Class::kWorldScreen))) return Screen::kInGame;
    if (is_shown(character_select(layout))) return Screen::kCharacterSelection;
    if (is_shown(instance(layout, Global::kLoginScreen, Class::kLoginScreen))) return Screen::kServerSelection;
    return Screen::kLoading;
}

std::vector<Server> read_servers(const ResolvedLayout& layout) {
    namespace fields = layout::server_entry;
    std::vector<Server> servers;
    for (const Address entry : server_entries(layout)) {
        const auto server_id = memory::read(entry, fields::kServer);
        const auto channel_id = memory::read(entry, fields::kChannel);
        if (!server_id || !channel_id || *server_id < 0 || *channel_id < 0) continue;

        auto server = std::find_if(servers.begin(), servers.end(), [&](const Server& known) {
            return known.id == static_cast<std::uint16_t>(*server_id);
        });
        if (server == servers.end()) {
            servers.push_back({static_cast<std::uint16_t>(*server_id),
                               memory::c_string(memory::pointer(entry, fields::kName)),
                               {}});
            server = servers.end() - 1;
        }
        const std::int16_t load = memory::read(entry, fields::kLoad).value_or(0);
        server->channels.push_back({static_cast<std::uint16_t>(*channel_id), load, load_level(load)});
    }
    return servers;
}

std::vector<CharacterSlot> read_characters(const ResolvedLayout& layout) {
    namespace fields = layout::character_slot;
    const Address widget = character_select(layout);
    if (!is_shown(widget)) unavailable("the character selection is not shown");

    std::vector<CharacterSlot> characters;
    for (std::uint8_t slot = 0; slot < layout::character_select::kSlotCount; ++slot) {
        const Address record = slot_record(widget, slot);
        if (memory::read(record, fields::kExists).value_or(0) == 0) continue;

        CharacterSlot character;
        character.slot = slot;
        character.name = memory::ansi_string(memory::pointer(record, fields::kName));
        character.player_class =
            static_cast<PlayerClass>(memory::read(record, fields::kClass).value_or(0) & layout::player::kClassMask);
        character.level = memory::read(record, fields::kLevel).value_or(0);
        character.hero_level = memory::read(record, fields::kHeroLevel).value_or(0);
        character.must_rename = memory::read(record, fields::kMustRename).value_or(0) != 0;
        characters.push_back(std::move(character));
    }
    return characters;
}

void logout(GameClient& game) {
    const auto& layout = game.layout();
    on_game_thread([&] {
        const Screen screen = read_screen(layout);
        if (screen == Screen::kServerSelection) return Done{};
        if (screen == Screen::kLoading) unavailable("the client is between two screens");

        const Address client = instance(layout, Global::kNetwork, Class::kNetworkClient);
        if (client == 0) unavailable("the game has no connection");
        // Ends the connection; the game's handler of its end takes the client back to the
        // server selection.
        call_game(layout, {.routine = Function::kDisconnect, .eax = client});
        return Done{};
    });
}

void select_server(GameClient& game, std::uint16_t server, std::uint16_t channel) {
    namespace fields = layout::server_select;
    const auto& layout = game.layout();
    on_game_thread([&] {
        if (read_screen(layout) != Screen::kServerSelection) unavailable("the server selection is not shown");
        const Address widget = server_select(layout);
        if (!is_shown(widget) || !takes_clicks(widget)) unavailable("the server selection does not take clicks now");
        if (memory::read(widget, fields::kListed).value_or(0) == 0) unavailable("no server list has arrived yet");
        if (memory::read(widget, fields::kConnecting).value_or(0) != 0 ||
            memory::read(widget, fields::kConnectCountdown).value_or(0) > 0) {
            unavailable("the client is already connecting to a channel");
        }

        // Which entry of the server list the channel is: what the channel's row stands for.
        const auto entries = server_entries(layout);
        std::int32_t entry_index = -1;
        for (std::size_t i = 0; i < entries.size() && entry_index < 0; ++i) {
            if (memory::read(entries[i], layout::server_entry::kServer) == static_cast<std::int16_t>(server) &&
                memory::read(entries[i], layout::server_entry::kChannel) == static_cast<std::int16_t>(channel)) {
                entry_index = static_cast<std::int32_t>(i);
            }
        }
        if (entry_index < 0) unavailable("no such channel is listed");

        // A click on the server's row lists its channels.
        const auto server_rows = memory::read(widget, fields::kServerRows);
        const auto server_ids = memory::read(widget, fields::kServerIds);
        if (!server_rows || !server_ids) unavailable("the server selection cannot be read");
        std::int32_t server_row = -1;
        for (std::size_t row = 0; row < server_rows->size() && server_row < 0; ++row) {
            const std::int16_t index = (*server_rows)[row];
            if (index >= 0 && static_cast<std::size_t>(index) < server_ids->size() &&
                (*server_ids)[index] == static_cast<std::int16_t>(server)) {
                server_row = static_cast<std::int32_t>(row);
            }
        }
        if (server_row < 0) unavailable("the server is not listed");
        const Sender server_click = sender(memory::pointer(widget, fields::kServerHighlight), server_row);
        call_game(layout, {.routine = Function::kClickServer, .eax = widget, .edx = server_click.address()});

        // A click on the channel's row connects to it.
        const auto channel_rows = memory::read(widget, fields::kChannelRows);
        if (!channel_rows) unavailable("the server selection cannot be read");
        std::int32_t channel_row = -1;
        for (std::size_t row = 0; row < channel_rows->size() && channel_row < 0; ++row) {
            if ((*channel_rows)[row] == entry_index) channel_row = static_cast<std::int32_t>(row);
        }
        if (channel_row < 0) unavailable("the game did not list the channel");
        const Sender channel_click = sender(memory::pointer(widget, fields::kChannelHighlight), channel_row);
        call_game(layout, {.routine = Function::kClickChannel, .eax = widget, .edx = channel_click.address()});

        if (memory::read(widget, fields::kConnectCountdown).value_or(0) <= 0) {
            unavailable("the game did not take the channel");
        }
        return Done{};
    });
}

void select_character(GameClient& game, std::uint8_t slot) {
    namespace fields = layout::character_select;
    const auto& layout = game.layout();
    on_game_thread([&] {
        const Address widget = character_select(layout);
        if (!is_shown(widget)) unavailable("the character selection is not shown");
        if (!takes_clicks(widget)) unavailable("the character selection does not take clicks now");
        if (slot >= fields::kSlotCount) unavailable("there is no such slot");

        const Address record = slot_record(widget, slot);
        if (memory::read(record, layout::character_slot::kExists).value_or(0) == 0) unavailable("the slot is empty");
        if (memory::read(record, layout::character_slot::kMustRename).value_or(0) != 0) {
            unavailable("the character must be renamed first");
        }
        const auto buttons = memory::read(widget, fields::kSlotButtons);
        const Address button = buttons ? (*buttons)[slot] : 0;
        if (button == 0) unavailable("the character selection cannot be read");

        // A click on the slot selects the character; a second one on the selected slot
        // starts the game with it.
        call_game(layout, {.routine = Function::kClickCharacter, .eax = widget, .edx = button});
        if (memory::read(widget, fields::kSelectedSlot) != static_cast<std::int32_t>(slot)) {
            unavailable("the game did not select the slot");
        }
        call_game(layout, {.routine = Function::kStartCharacter, .eax = widget, .edx = button});
        if (takes_clicks(widget)) unavailable("the game did not start the character");
        return Done{};
    });
}

}  // namespace nosvibebot::game
