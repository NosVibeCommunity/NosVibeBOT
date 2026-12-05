#include "game/map.hpp"

#include <algorithm>
#include <cstring>

#include "game/memory.hpp"

namespace nosvibebot::game {
namespace {

using layout::Class;
using layout::Global;
using memory::Address;

// Bounds for telling a real map from memory that is being torn down.
constexpr std::int32_t kMaxMapId = 1'000'000;
constexpr std::uint16_t kMaxMapSize = 4096;
// A map has a handful of portals; a larger count means the array is being replaced.
constexpr std::int32_t kMaxPortals = 64;

/// Reads a field of a portal record out of a copy of the game's array.
template <class T>
T read_field(const std::vector<std::uint8_t>& records, std::size_t index, layout::Field<T> field) {
    T value{};
    std::memcpy(&value, records.data() + index * layout::portal::kSize.value() + field.offset(), sizeof(value));
    return value;
}

/// A cell of the map from two numbers the game keeps signed; the area of a portal next to
/// the edge of the map reaches one cell beyond it.
Position cell(std::int16_t x, std::int16_t y) {
    return {static_cast<std::uint16_t>(std::max<int>(x, 0)), static_cast<std::uint16_t>(std::max<int>(y, 0))};
}

std::vector<Portal> read_portals(const layout::ResolvedLayout& layout) {
    namespace portal = layout::portal;

    // The array is one block of memory: copy it whole, so that a portal is never read half-written.
    const Address first = memory::global(layout.address(Global::kPortals));
    if (first == 0) return {};
    const auto count = memory::read<std::int32_t>(first - sizeof(std::int32_t));
    if (!count || *count <= 0 || *count > kMaxPortals) return {};
    std::vector<std::uint8_t> records(static_cast<std::size_t>(*count) * portal::kSize.value());
    if (!memory::copy(first, records.data(), records.size())) return {};

    std::vector<Portal> portals;
    for (std::size_t i = 0; i < static_cast<std::size_t>(*count); ++i) {
        const auto x = read_field(records, i, portal::kX);
        const auto y = read_field(records, i, portal::kY);
        if (x < 0 || y < 0) continue;

        Portal entry;
        entry.position = cell(x, y);
        entry.area_from = cell(read_field(records, i, portal::kLeft), read_field(records, i, portal::kTop));
        entry.area_to = cell(read_field(records, i, portal::kRight), read_field(records, i, portal::kBottom));
        const auto target_map = read_field(records, i, portal::kTargetMap);
        if (target_map >= 0 && target_map <= kMaxMapId) entry.target_map = static_cast<std::uint32_t>(target_map);
        entry.type = read_field(records, i, portal::kType);
        entry.id = read_field(records, i, portal::kId);
        portals.push_back(entry);
    }
    return portals;
}

}  // namespace

std::optional<Map> read_map(const layout::ResolvedLayout& layout) {
    const Address scene = memory::global(layout.address(Global::kScene));
    if (!memory::is_instance(scene, layout.vmt(Class::kScene))) return std::nullopt;

    const Address grid = memory::pointer(scene, layout::scene::kGrid);
    const auto id = memory::read<std::int32_t>(layout.address(Global::kMapId));
    const auto width = memory::read(grid, layout::grid::kWidth);
    const auto height = memory::read(grid, layout::grid::kHeight);
    if (grid == 0 || !id || !width || !height) return std::nullopt;
    if (*id < 0 || *id > kMaxMapId || *width == 0 || *height == 0 || *width > kMaxMapSize || *height > kMaxMapSize) {
        return std::nullopt;
    }

    Map map;
    map.id = static_cast<std::uint32_t>(*id);
    map.width = *width;
    map.height = *height;
    map.portals = read_portals(layout);

    // The name is only shown by the minimap; the map is still valid without it.
    const Address minimap = memory::global(layout.address(Global::kMinimap));
    if (memory::is_instance(minimap, layout.vmt(Class::kMinimap))) {
        const Address name_label = memory::pointer(minimap, layout::minimap::kNameLabel);
        if (name_label != 0) map.name = memory::wide_string(memory::pointer(name_label, layout::label::kText));
    }
    return map;
}

}  // namespace nosvibebot::game
