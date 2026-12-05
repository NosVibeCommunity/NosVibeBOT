#include "api/json.hpp"

#include "error.hpp"
#include "game/memory.hpp"

namespace nosvibebot::api {
namespace {

using nlohmann::json;

const char* class_name(game::PlayerClass player_class) {
    switch (player_class) {
        case game::PlayerClass::kAdventurer: return "adventurer";
        case game::PlayerClass::kSwordsman: return "swordsman";
        case game::PlayerClass::kArcher: return "archer";
        case game::PlayerClass::kMagician: return "magician";
        case game::PlayerClass::kMartialArtist: return "martial_artist";
    }
    return "unknown";
}

json to_json(const game::Position& position) {
    return {{"x", position.x}, {"y", position.y}};
}

json to_json(const game::Gauge& gauge) {
    json result = {{"percent", gauge.percent}};
    if (gauge.current && gauge.max) {
        result["current"] = *gauge.current;
        result["max"] = *gauge.max;
    }
    return result;
}

const char* bag_name(game::BagType type) {
    switch (type) {
        case game::BagType::kEquipment: return "equipment";
        case game::BagType::kMain: return "main";
        case game::BagType::kEtc: return "etc";
        case game::BagType::kSpecialists: return "specialists";
        case game::BagType::kCostumes: return "costumes";
    }
    return "";
}

const char* kind_name(game::ItemKind kind) {
    switch (kind) {
        case game::ItemKind::kPotion: return "potion";
        case game::ItemKind::kFood: return "food";
        case game::ItemKind::kSnack: return "snack";
    }
    return "";
}

const char* target_name(game::SkillTarget target) {
    switch (target) {
        case game::SkillTarget::kEntity: return "entity";
        case game::SkillTarget::kSelf: return "self";
        case game::SkillTarget::kSelfOrEntity: return "self_or_entity";
        case game::SkillTarget::kCell: return "cell";
    }
    return "";
}

/// Adds what every moving entity has to its JSON object.
void add_body(json& result, const game::Body& body) {
    result["level"] = body.level;
    result["heroLevel"] = body.hero_level;
    result["hp"] = to_json(body.hp);
    result["mp"] = to_json(body.mp);
    result["position"] = to_json(body.position);
    result["direction"] = body.direction;
    result["speed"] = body.speed;
}

}  // namespace

json to_json(const game::Player& player) {
    json result = {
        {"id", player.id},
        {"name", player.name},
        {"class", class_name(player.player_class)},
        {"isGm", player.is_gm},
        {"isResting", player.is_resting},
    };
    add_body(result, player.body);
    if (player.title) result["title"] = {{"vnum", player.title->vnum}, {"name", player.title->name}};
    if (player.family) result["family"] = {{"id", player.family->id}, {"name", player.family->name}};
    if (player.portrait_icon) result["portraitIcon"] = *player.portrait_icon;
    if (player.gold) result["gold"] = *player.gold;
    if (player.destination) result["destination"] = to_json(*player.destination);
    return result;
}

json to_json(const game::Monster& monster) {
    json result = {
        {"id", monster.id},
        {"vnum", monster.vnum},
        {"name", monster.name},
        {"race", monster.race},
        {"icon", monster.icon},
        {"isBoss", monster.is_boss},
    };
    add_body(result, monster.body);
    return result;
}

json to_json(const game::Npc& npc) {
    json result = to_json(npc.monster);
    result.erase("isBoss");  // only monsters carry it
    result["isPartner"] = npc.is_partner;
    result["isPet"] = npc.is_pet;
    if (npc.owner_id) result["ownerId"] = *npc.owner_id;
    return result;
}

json to_json(const game::Item& item) {
    json result = {
        {"id", item.id},
        {"vnum", item.vnum},
        {"name", item.name},
        {"icon", item.icon},
        {"quantity", item.quantity},
        {"isQuestItem", item.is_quest_item},
        {"position", to_json(item.position)},
    };
    if (item.owner_id) result["ownerId"] = *item.owner_id;
    return result;
}

json to_json(const game::Map& map) {
    json portals = json::array();
    for (const auto& portal : map.portals) {
        json entry = {
            {"position", to_json(portal.position)},
            {"area", {{"from", to_json(portal.area_from)}, {"to", to_json(portal.area_to)}}},
            {"type", portal.type},
            {"id", portal.id},
        };
        if (portal.target_map) entry["targetMap"] = *portal.target_map;
        portals.push_back(std::move(entry));
    }
    return {
        {"id", map.id},
        {"name", map.name},
        {"width", map.width},
        {"height", map.height},
        {"portals", std::move(portals)},
    };
}

json to_json(const game::Bag& bag) {
    json items = json::array();
    for (const auto& item : bag.items) {
        json entry = {
            {"slot", item.slot},
            {"vnum", item.vnum},
            {"name", item.name},
            {"icon", item.icon},
            {"quantity", item.quantity},
        };
        if (item.kind) entry["kind"] = kind_name(*item.kind);
        items.push_back(std::move(entry));
    }
    json result = {{"type", bag_name(bag.type)}, {"items", std::move(items)}};
    if (bag.slots) result["slots"] = *bag.slots;
    return result;
}

json to_json(const game::Skill& skill) {
    json result = {
        {"vnum", skill.vnum},
        {"castId", skill.cast_id},
        {"name", skill.name},
        {"icon", skill.icon},
        {"range", skill.range},
        {"castable", skill.castable},
    };
    if (skill.target) result["target"] = target_name(*skill.target);
    if (skill.cooldown) {
        result["cooldown"] = {{"totalMs", skill.cooldown->total_ms}, {"remainingMs", skill.cooldown->remaining_ms}};
    }
    return result;
}

json to_json(const game::Entity& entity) {
    // The variant's alternatives are declared in the order of EntityType.
    json result = std::visit([](const auto& value) { return to_json(value); }, entity);
    result["type"] = to_string(static_cast<game::EntityType>(entity.index()));
    return result;
}

json to_json(const game::Packet& packet) {
    json result = {
        {"seq", packet.sequence},
        {"time", packet.time_ms},
        {"direction", to_string(packet.direction)},
        {"text", game::memory::utf8_from_ansi(packet.text)},
    };
    if (packet.blocked) result["blocked"] = true;
    if (packet.injected) result["injected"] = true;
    return result;
}

const char* to_string(game::PacketDirection direction) {
    return direction == game::PacketDirection::kSent ? "sent" : "received";
}

game::PacketDirection packet_direction_from(const json& name) {
    for (const auto direction : {game::PacketDirection::kSent, game::PacketDirection::kReceived}) {
        if (name.is_string() && name.get_ref<const std::string&>() == to_string(direction)) return direction;
    }
    throw Error(ErrorCode::kInvalidParams, "unknown packet direction: " + name.dump());
}

const char* to_string(game::EntityType type) {
    switch (type) {
        case game::EntityType::kPlayer: return "player";
        case game::EntityType::kMonster: return "monster";
        case game::EntityType::kNpc: return "npc";
        case game::EntityType::kItem: return "item";
    }
    return "";
}

game::EntityType entity_type_from(const json& name) {
    if (name.is_string()) {
        for (const game::EntityType type : game::kAllEntityTypes) {
            if (name.get_ref<const std::string&>() == to_string(type)) return type;
        }
    }
    throw Error(ErrorCode::kInvalidParams, "unknown entity type: " + name.dump());
}

}  // namespace nosvibebot::api
