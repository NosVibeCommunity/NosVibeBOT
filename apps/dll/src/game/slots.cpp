#include "game/slots.hpp"

#include "game/layout/layout.hpp"

namespace nosvibebot::game {
namespace {

using memory::Address;

// The largest bag has 156 slots; a larger count means the list is being torn down.
constexpr std::int32_t kMaxListLength = 1024;

}  // namespace

std::vector<FilledSlot> read_slots(const layout::ResolvedLayout& layout, Address list) {
    if (!memory::is_instance(list, layout.vmt(layout::Class::kSlotList))) return {};

    const auto count = memory::read(list, layout::slot_list::kCount);
    const Address items = memory::pointer(list, layout::slot_list::kItems);
    if (!count || *count <= 0 || *count > kMaxListLength || items == 0) return {};

    std::vector<std::uint32_t> pointers(static_cast<std::size_t>(*count));
    if (!memory::copy(items, pointers.data(), pointers.size() * sizeof(std::uint32_t))) return {};

    std::vector<FilledSlot> slots;
    for (const Address record : pointers) {
        FilledSlot slot;
        slot.content = memory::pointer(record, layout::slot::kContent);
        slot.data = memory::pointer(slot.content, layout::slot_content::kData);
        const auto index = memory::read(record, layout::slot::kIndex);
        if (slot.data == 0 || !index) continue;

        slot.index = *index;
        slot.icon = memory::read(slot.content, layout::slot_content::kIcon).value_or(0);
        slots.push_back(slot);
    }
    return slots;
}

}  // namespace nosvibebot::game
