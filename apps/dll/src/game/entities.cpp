#include "game/entities.hpp"

#include "game/layout/layout.hpp"

namespace nosvibebot::game {
namespace {

using layout::Class;
using layout::Global;
using memory::Address;

// More than any map holds; a larger count means the list is being torn down.
constexpr std::int32_t kMaxListLength = 4096;

/// Where the game keeps the entities of one kind, and how one of them is read.
struct Kind {
    layout::Field<layout::Pointer> list;
    Class object_class;
    std::optional<Entity> (*read)(Address object);
};

template <auto Read>
std::optional<Entity> as_entity(Address object) {
    if (auto entity = Read(object)) return Entity{std::move(*entity)};
    return std::nullopt;
}

Kind kind_of(EntityType type) {
    switch (type) {
        case EntityType::kPlayer: return {layout::scene::kPlayers, Class::kPlayer, as_entity<read_player_at>};
        case EntityType::kMonster: return {layout::scene::kMonsters, Class::kMonster, as_entity<read_monster_at>};
        case EntityType::kNpc: return {layout::scene::kNpcs, Class::kNpc, as_entity<read_npc_at>};
        case EntityType::kItem: return {layout::scene::kItems, Class::kItem, as_entity<read_item_at>};
    }
    return {};
}

/// The objects of one kind currently in the scene, each checked to be of that kind's class.
std::vector<Address> objects_of(const layout::ResolvedLayout& layout, const Kind& kind) {
    const Address scene = memory::global(layout.address(Global::kScene));
    if (!memory::is_instance(scene, layout.vmt(Class::kScene))) return {};
    const Address list = memory::pointer(scene, kind.list);
    if (!memory::is_instance(list, layout.vmt(Class::kObjectList))) return {};

    const auto count = memory::read(list, layout::object_list::kCount);
    const Address items = memory::pointer(list, layout::object_list::kItems);
    if (!count || *count <= 0 || *count > kMaxListLength || items == 0) return {};

    std::vector<std::uint32_t> pointers(static_cast<std::size_t>(*count));
    if (!memory::copy(items, pointers.data(), pointers.size() * sizeof(std::uint32_t))) return {};

    std::vector<Address> objects;
    objects.reserve(pointers.size());
    for (const Address object : pointers) {
        if (memory::is_instance(object, layout.vmt(kind.object_class))) objects.push_back(object);
    }
    return objects;
}

/// Ids of the monsters the game shows in its boss bars (a raid's or a time-space's boss, as
/// the server names it in `rboss`). A bar's id counts only while the bar is shown.
std::vector<std::int32_t> boss_bar_ids(const layout::ResolvedLayout& layout) {
    std::vector<std::int32_t> ids;
    for (const Global global : {Global::kBossGauge, Global::kSecondBossGauge}) {
        const Address gauge = memory::global(layout.address(global));
        if (!memory::is_instance(gauge, layout.vmt(Class::kBossGauge))) continue;
        if (memory::read(gauge, layout::boss_gauge::kVisible).value_or(0) == 0) continue;
        if (const auto id = memory::read(gauge, layout::boss_gauge::kMonsterId); id && *id > 0) ids.push_back(*id);
    }
    return ids;
}

/// Marks a monster the game shows in a boss bar as a boss.
void mark_boss(Entity& entity, std::span<const std::int32_t> boss_ids) {
    auto* monster = std::get_if<Monster>(&entity);
    if (monster == nullptr || monster->is_boss) return;
    for (const std::int32_t id : boss_ids) {
        if (static_cast<std::uint32_t>(id) == monster->id) monster->is_boss = true;
    }
}

}  // namespace

std::vector<Entity> read_entities(const layout::ResolvedLayout& layout, std::span<const EntityType> types) {
    const auto boss_ids = boss_bar_ids(layout);
    std::vector<Entity> entities;
    for (const EntityType type : types) {
        const Kind kind = kind_of(type);
        for (const Address object : objects_of(layout, kind)) {
            if (auto entity = kind.read(object)) {
                mark_boss(*entity, boss_ids);
                entities.push_back(std::move(*entity));
            }
        }
    }
    return entities;
}

std::optional<Entity> find_entity(const layout::ResolvedLayout& layout, EntityType type, std::uint32_t id) {
    const Address object = find_object(layout, type, id);
    auto entity = object != 0 ? kind_of(type).read(object) : std::nullopt;
    if (entity) mark_boss(*entity, boss_bar_ids(layout));
    return entity;
}

std::vector<Address> objects_of(const layout::ResolvedLayout& layout, EntityType type) {
    return objects_of(layout, kind_of(type));
}

Address find_object(const layout::ResolvedLayout& layout, EntityType type, std::uint32_t id) {
    for (const Address object : objects_of(layout, kind_of(type))) {
        if (read_id(object) == id) return object;
    }
    return 0;
}

}  // namespace nosvibebot::game
