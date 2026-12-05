#pragma once

#include <cstdint>
#include <optional>
#include <string>
#include <vector>

#include "game/layout/resolver.hpp"
#include "game/memory.hpp"

namespace nosvibebot::game {

/// The bags of a character, as the game's inventory window divides them.
enum class BagType : std::uint8_t {
    kEquipment,
    kMain,
    kEtc,
    kSpecialists,
    kCostumes,
};

/// The kinds of item that restore HP or MP when used.
enum class ItemKind : std::uint8_t {
    kPotion,
    kFood,
    kSnack,
};

/// A stack of items in a bag. (An `Item` is one lying on the map; see item.hpp.)
struct InventoryItem {
    std::uint16_t slot = 0;  // position in its bag, from 0
    std::uint32_t vnum = 0;  // which item it is, in the game's item data
    std::string name;        // UTF-8, in the game's language
    std::uint16_t icon = 0;  // id in the game's icon archive
    std::uint16_t quantity = 0;
    std::optional<ItemKind> kind;  // empty for everything that is not listed in ItemKind
};

struct Bag {
    BagType type = BagType::kMain;
    /// How many slots the character may use. Only the first three bags have a limit.
    std::optional<std::uint8_t> slots;
    std::vector<InventoryItem> items;  // by slot
};

/// Reads what the character carries, bag by bag. Empty while the game's inventory does not
/// exist (no character is in the game).
std::optional<std::vector<Bag>> read_inventory(const layout::ResolvedLayout& layout);

/// The content of the first slot of the main and etc bags that holds the item `vnum`, to
/// hand to the game's routine for using an item; 0 if the character has none.
memory::Address find_item_content(const layout::ResolvedLayout& layout, std::uint32_t vnum);

}  // namespace nosvibebot::game
