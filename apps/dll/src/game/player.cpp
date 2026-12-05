#include "game/player.hpp"

#include "game/layout/layout.hpp"

namespace nosvibebot::game {
namespace {

using layout::Class;
using layout::Global;
using memory::Address;

/// Adds the absolute amounts shown by a status bar's gauge widget to a gauge.
void add_amounts(Gauge& gauge, Address gauge_widget) {
    const auto max = memory::read(gauge_widget, layout::gauge::kMax);
    const auto current = memory::read(gauge_widget, layout::gauge::kCurrent);
    if (gauge_widget != 0 && max && current && *max > 0 && *current >= 0 && *current <= *max) {
        gauge.max = static_cast<std::uint32_t>(*max);
        gauge.current = static_cast<std::uint32_t>(*current);
    }
}

/// Where the walk of the own character ends, while it walks. The game walks in legs: the
/// character still has steps to take, or the routine that runs at the end of a leg is about
/// to start the next one.
std::optional<Position> read_destination(Address manager, Address object) {
    const auto destination = memory::read(manager, layout::player_manager::kDestination);
    const auto leg_end = memory::read(manager, layout::player_manager::kLegEnd);
    const auto steps = memory::read(memory::pointer(object, layout::moving_object::kPath), layout::path::kCount);
    if (!destination || !leg_end) return std::nullopt;
    if (steps.value_or(0) <= 0 && *destination == *leg_end) return std::nullopt;
    return Position{static_cast<std::uint16_t>(*destination & 0xffff), static_cast<std::uint16_t>(*destination >> 16)};
}

/// The icon of the portrait the game shows for a character, as the routine that fills the
/// target frame works it out (client 0.9.3.3263, 0x742748, called by kSelectTarget with these
/// three fields): from its class and gender as itself, from its specialist while it wears
/// one, and the face of the monster it looks like while it is one.
std::uint16_t portrait_of(std::uint8_t class_and_gender, std::uint16_t morph, bool morph_is_monster) {
    namespace fields = layout::player;
    const unsigned male = (class_and_gender & ~fields::kClassMask) == 0 ? 1 : 0;
    const unsigned player_class = class_and_gender & fields::kClassMask;
    // No specialist (its high byte counts from 1) and no monster: as itself.
    if (morph == 0xffff || (!morph_is_monster && (morph >> 8) == 0)) {
        return static_cast<std::uint16_t>(fields::kPortraitBase + male * 20 + player_class * 40);
    }
    if (!morph_is_monster) {
        return static_cast<std::uint16_t>(fields::kSpecialistPortraitBase + male + ((morph >> 8) - 1) * 2);
    }
    return static_cast<std::uint16_t>(layout::monster::kFaceIconBase + morph);
}

}  // namespace

std::optional<Player> read_player_at(Address object) {
    namespace fields = layout::player;
    const auto id = read_id(object);
    if (!id) return std::nullopt;

    Player player;
    player.id = *id;
    player.name = memory::ansi_string(memory::pointer(object, fields::kName));
    const auto class_and_gender = memory::read(object, fields::kClass);
    player.player_class = static_cast<PlayerClass>(class_and_gender.value_or(0) & fields::kClassMask);
    const auto morph = memory::read(object, fields::kMorph);
    const auto morph_is_monster = memory::read(object, fields::kMorphIsMonster);
    if (class_and_gender && morph && morph_is_monster) {
        player.portrait_icon = portrait_of(*class_and_gender, *morph, *morph_is_monster != 0);
    }
    player.body = read_body(object);
    player.is_gm = (memory::read(object, fields::kAuthority).value_or(0) & fields::kGameMasterBit) != 0;
    player.is_resting =
        memory::read(object, layout::moving_object::kActionState) == layout::moving_object::kRestingState;

    if (const auto vnum = memory::read(object, fields::kTitleVnum); vnum && *vnum > 0) {
        player.title = Title{static_cast<std::uint32_t>(*vnum),
                             memory::ansi_string(memory::pointer(object, fields::kTitleName))};
    }
    if (const auto family_id = memory::read(object, fields::kFamilyId); family_id && *family_id >= 0) {
        player.family = Family{static_cast<std::uint32_t>(*family_id),
                               memory::ansi_string(memory::pointer(object, fields::kFamilyName))};
    }
    return player;
}

std::optional<Player> read_player(const layout::ResolvedLayout& layout) {
    const Address manager = memory::global(layout.address(Global::kPlayerManager));
    if (!memory::is_instance(manager, layout.vmt(Class::kPlayerManager))) return std::nullopt;
    if (memory::read(manager, layout::player_manager::kInGame).value_or(0) == 0) return std::nullopt;

    const Address object = memory::pointer(manager, layout::player_manager::kPlayer);
    if (!memory::is_instance(object, layout.vmt(Class::kPlayer))) return std::nullopt;

    auto player = read_player_at(object);
    if (!player) return std::nullopt;
    player->destination = read_destination(manager, object);

    const Address inventory = memory::global(layout.address(Global::kInventory));
    if (memory::is_instance(inventory, layout.vmt(Class::kInventory))) {
        if (const auto gold = memory::read(inventory, layout::inventory::kGold); gold && *gold >= 0) {
            player->gold = static_cast<std::uint32_t>(*gold);
        }
    }

    // The status bars exist only once the game UI is up; without them only percentages are known.
    const Address bars = memory::global(layout.address(Global::kStatusBars));
    if (!memory::is_instance(bars, layout.vmt(Class::kStatusBars))) return player;

    add_amounts(player->body.hp, memory::pointer(bars, layout::status_bars::kHpGauge));
    add_amounts(player->body.mp, memory::pointer(bars, layout::status_bars::kMpGauge));
    const Address portrait = memory::pointer(bars, layout::status_bars::kPortrait);
    if (const Address image = memory::pointer(portrait, layout::portrait::kImage)) {
        // What the game shows for its own character: the same as `portrait_of`, read as it is.
        const auto icon = memory::read(image, layout::image::kIconId);
        if (icon && *icon != 0) player->portrait_icon = icon;
    }
    return player;
}

}  // namespace nosvibebot::game
