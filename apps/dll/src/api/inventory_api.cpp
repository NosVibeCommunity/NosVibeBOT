#include "api/api.hpp"
#include "api/json.hpp"
#include "error.hpp"
#include "game/inventory.hpp"
#include "game/skills.hpp"

namespace nosvibebot::api {

void register_inventory_api(Router& router, game::GameClient& game) {
    router.add("inventory.get", [&game](const nlohmann::json&) {
        const auto bags = game::read_inventory(game.layout());
        if (!bags) throw Error(ErrorCode::kUnavailable, "no character is in the game");

        auto result = nlohmann::json::array();
        for (const auto& bag : *bags) result.push_back(to_json(bag));
        return result;
    });
}

void register_skills_api(Router& router, game::GameClient& game) {
    router.add("skills.list", [&game](const nlohmann::json&) {
        const auto skills = game::read_skills(game.layout());
        if (!skills) throw Error(ErrorCode::kUnavailable, "no character is in the game");

        auto result = nlohmann::json::array();
        for (const auto& skill : *skills) result.push_back(to_json(skill));
        return result;
    });
}

}  // namespace nosvibebot::api
