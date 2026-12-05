#include "game/item.hpp"

#include "game/layout/layout.hpp"

namespace nosvibebot::game {

std::optional<Item> read_item_at(memory::Address object) {
    namespace fields = layout::item;
    const auto id = read_id(object);
    // A picked up item stays on the map for a moment, flying to the character, with -1 for
    // its id: it is no longer there to pick up.
    if (!id || *id == kNoServerId) return std::nullopt;

    Item item;
    item.id = *id;
    item.vnum = memory::read(object, fields::kVnum).value_or(0);
    const memory::Address data = memory::pointer(object, fields::kData);
    item.name = memory::c_string(memory::pointer(data, layout::item_data::kName));
    if (data != 0) item.icon = memory::read(data, layout::item_data::kIcon).value_or(0);
    item.quantity = clamp_to<std::uint32_t>(memory::read(object, fields::kQuantity));
    if (const auto owner = memory::read(object, fields::kOwnerId); owner && *owner > 0) {
        item.owner_id = static_cast<std::uint32_t>(*owner);
    }
    item.is_quest_item = (memory::read(object, fields::kFlags).value_or(0) & fields::kQuestItemBit) != 0;
    item.position = read_position(object);
    return item;
}

}  // namespace nosvibebot::game
