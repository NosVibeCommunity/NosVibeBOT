#include <cstdint>
#include <optional>
#include <string>

#include "api/api.hpp"
#include "api/json.hpp"
#include "error.hpp"
#include "game/companions.hpp"

namespace nosvibebot::api {
namespace {

using nlohmann::json;

const char* to_string(game::CompanionKind kind) {
    return kind == game::CompanionKind::kPet ? "pet" : "partner";
}

game::CompanionKind companion_kind_from(const json& name) {
    for (const game::CompanionKind kind : {game::CompanionKind::kPet, game::CompanionKind::kPartner}) {
        if (name.is_string() && name.get_ref<const std::string&>() == to_string(kind)) return kind;
    }
    throw Error(ErrorCode::kInvalidParams, "`companion` must be \"pet\" or \"partner\"");
}

json to_json(const game::Companion& companion) {
    json skills = json::array();
    for (const auto& [slot, skill] : companion.skills) {
        json entry = api::to_json(skill);
        entry["slot"] = slot;
        skills.push_back(std::move(entry));
    }
    return {{"id", companion.id}, {"kind", to_string(companion.kind)}, {"skills", std::move(skills)}};
}

}  // namespace

void register_companions_api(Router& router, game::GameClient& game) {
    router.add("companions.list", [&game](const json&) {
        const auto companions = game::read_companions(game.layout());
        if (!companions) throw Error(ErrorCode::kUnavailable, "no character is in the game");

        auto result = json::array();
        for (const auto& companion : *companions) result.push_back(to_json(companion));
        return result;
    });

    router.add("companions.useSkill", [&game](const json& params) {
        if (!params.is_object()) throw Error(ErrorCode::kInvalidParams, "`companion` and `slot` are required");
        const auto kind = companion_kind_from(params.value("companion", json()));
        const json slot = params.value("slot", json());
        if (!slot.is_number_unsigned() || slot.get<std::uint64_t>() > 2) {
            throw Error(ErrorCode::kInvalidParams, "`slot` is required and must be 0, 1 or 2");
        }
        std::optional<game::EntityRef> target;
        if (const json named = params.value("target", json()); !named.is_null()) {
            const json id = named.is_object() ? named.value("id", json()) : json();
            if (!named.is_object() || !named.contains("type") || !id.is_number_unsigned() ||
                id.get<std::uint64_t>() > UINT32_MAX) {
                throw Error(ErrorCode::kInvalidParams, "a target is named by its `type` and `id`");
            }
            target = game::EntityRef{entity_type_from(named["type"]), id.get<std::uint32_t>()};
        }
        const json select = params.value("select", json(false));
        if (!select.is_boolean()) throw Error(ErrorCode::kInvalidParams, "`select` must be true or false");

        game::use_companion_skill(game, kind, slot.get<std::uint8_t>(), target, select.get<bool>());
        return json();
    }, Lane::kGameThread);
}

}  // namespace nosvibebot::api
