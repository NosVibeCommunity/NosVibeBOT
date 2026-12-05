#include "game/inventory.hpp"

#include <algorithm>

#include "game/layout/layout.hpp"
#include "game/memory.hpp"
#include "game/slots.hpp"

namespace nosvibebot::game {
namespace {

using layout::Class;
using memory::Address;

/// What kind of item a record of the item data describes. The game numbers an item's type
/// within the bag it is kept in, as its data file does.
std::optional<ItemKind> read_kind(Address data) {
    constexpr std::int16_t kMainBag = 1;
    constexpr std::int16_t kEtcBag = 2;

    const auto bag = memory::read(data, layout::item_data::kBag);
    const auto type = memory::read(data, layout::item_data::kType);
    if (!bag || !type) return std::nullopt;
    if (*bag == kMainBag && *type == 5) return ItemKind::kPotion;
    if (*bag == kEtcBag && *type == 1) return ItemKind::kFood;
    if (*bag == kEtcBag && *type == 2) return ItemKind::kSnack;
    return std::nullopt;
}

/// True if `slot` holds at least one item; the game keeps the content of a slot it
/// emptied, with no quantity.
bool is_filled(const FilledSlot& slot) {
    const auto vnum = memory::read(slot.data, layout::item_data::kVnum);
    const auto quantity = memory::read(slot.content, layout::slot_content::kQuantity);
    return vnum && *vnum > 0 && quantity && *quantity > 0;
}

std::vector<InventoryItem> read_items(const layout::ResolvedLayout& layout, Address list) {
    std::vector<InventoryItem> items;
    for (const FilledSlot& slot : read_slots(layout, list)) {
        if (!is_filled(slot)) continue;

        InventoryItem item;
        item.slot = slot.index;
        item.vnum = static_cast<std::uint32_t>(memory::read(slot.data, layout::item_data::kVnum).value_or(0));
        item.name = memory::c_string(memory::pointer(slot.data, layout::item_data::kName));
        item.icon = slot.icon;
        item.quantity = memory::read(slot.content, layout::slot_content::kQuantity).value_or(0);
        item.kind = read_kind(slot.data);
        items.push_back(std::move(item));
    }
    std::ranges::sort(items, {}, &InventoryItem::slot);
    return items;
}

}  // namespace

std::optional<std::vector<Bag>> read_inventory(const layout::ResolvedLayout& layout) {
    namespace fields = layout::inventory;
    const Address inventory = memory::global(layout.address(layout::Global::kInventory));
    if (!memory::is_instance(inventory, layout.vmt(Class::kInventory))) return std::nullopt;

    std::vector<Bag> bags;
    const auto add = [&](BagType type, Address list, std::optional<std::uint8_t> slots = std::nullopt) {
        bags.push_back({type, slots, read_items(layout, list)});
    };

    add(BagType::kEquipment, memory::pointer(inventory, fields::kEquipment), memory::read(inventory, fields::kEquipmentSlots));
    add(BagType::kMain, memory::pointer(inventory, fields::kMain), memory::read(inventory, fields::kMainSlots));
    add(BagType::kEtc, memory::pointer(inventory, fields::kEtc), memory::read(inventory, fields::kEtcSlots));

    // The other two bags are windows of their own, owned by the inventory.
    const Address specialists = memory::pointer(inventory, fields::kSpecialists);
    if (memory::is_instance(specialists, layout.vmt(Class::kSpecialistBag))) {
        add(BagType::kSpecialists, memory::pointer(specialists, layout::specialist_bag::kSlots));
    }
    const Address costumes = memory::pointer(inventory, fields::kCostumes);
    if (memory::is_instance(costumes, layout.vmt(Class::kCostumeBag))) {
        add(BagType::kCostumes, memory::pointer(costumes, layout::costume_bag::kSlots));
    }
    return bags;
}

Address find_item_content(const layout::ResolvedLayout& layout, std::uint32_t vnum) {
    const Address inventory = memory::global(layout.address(layout::Global::kInventory));
    if (!memory::is_instance(inventory, layout.vmt(Class::kInventory))) return 0;

    for (const auto bag : {layout::inventory::kMain, layout::inventory::kEtc}) {
        auto slots = read_slots(layout, memory::pointer(inventory, bag));
        std::ranges::sort(slots, {}, &FilledSlot::index);
        for (const FilledSlot& slot : slots) {
            if (is_filled(slot) && memory::read(slot.data, layout::item_data::kVnum) == static_cast<std::int32_t>(vnum)) {
                return slot.content;
            }
        }
    }
    return 0;
}

}  // namespace nosvibebot::game
