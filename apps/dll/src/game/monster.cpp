#include "game/monster.hpp"

#include "game/layout/layout.hpp"

namespace nosvibebot::game {

using memory::Address;

std::optional<Monster> read_monster_at(Address object) {
    const auto id = read_id(object);
    // A monster summoned by an equipment option (the Dragon Demon Beast of some gear) has no
    // id of its own and cannot be attacked.
    if (!id || *id == kNoServerId) return std::nullopt;
    // What is the same for every monster of a kind lives in a shared record of the monster data.
    const Address data = memory::pointer(object, layout::monster::kData);

    Monster monster;
    monster.id = *id;
    monster.vnum = memory::read(object, layout::monster::kVnum).value_or(0);
    monster.race = clamp_to<std::uint8_t>(memory::read(data, layout::monster_data::kRace));
    monster.is_boss = (memory::read(data, layout::monster_data::kFlags).value_or(0) & layout::monster_data::kBossBit) != 0;
    // The game computes the face only when the monster is targeted, from the look it is drawn
    // with, which variants of a monster share (Wooly and Happy Wooly have the same face).
    if (const auto look = memory::read(object, layout::monster::kLook)) {
        monster.icon = static_cast<std::uint16_t>(layout::monster::kFaceIconBase + *look);
    }
    monster.body = read_body(object);
    // The object's own level is set only once the monster has been targeted.
    if (monster.body.level == 0) {
        monster.body.level = clamp_to<std::uint8_t>(memory::read(data, layout::monster_data::kLevel));
    }
    // A monster can be given a name of its own; otherwise it shows the name of its kind.
    monster.name = memory::ansi_string(memory::pointer(object, layout::monster::kCustomName));
    if (monster.name.empty()) monster.name = memory::c_string(memory::pointer(data, layout::monster_data::kName));
    return monster;
}

std::optional<Npc> read_npc_at(Address object) {
    auto monster = read_monster_at(object);
    if (!monster) return std::nullopt;

    Npc npc;
    npc.monster = std::move(*monster);
    if (auto name = memory::ansi_string(memory::pointer(object, layout::npc::kName)); !name.empty()) {
        npc.monster.name = std::move(name);
    }
    npc.is_partner = memory::read(object, layout::npc::kIsPartner).value_or(0) != 0;
    npc.is_pet = memory::read(object, layout::npc::kIsPet).value_or(0) != 0;
    if (memory::read(object, layout::moving_object::kHasOwner).value_or(0) != 0) {
        const auto owner = memory::read(object, layout::moving_object::kOwnerId);
        if (owner && *owner >= 0) npc.owner_id = static_cast<std::uint32_t>(*owner);
    }
    return npc;
}

}  // namespace nosvibebot::game
