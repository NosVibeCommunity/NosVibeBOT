#include "api/api.hpp"
#include "error.hpp"
#include "game/minigame.hpp"

namespace nosvibebot::api {

void register_minigame_api(Router& router, game::GameClient& game) {
    router.add("minigame.state", [&game](const nlohmann::json&) {
        const auto state = game::read_minigame(game.layout());
        if (!state) throw Error(ErrorCode::kUnavailable, "minigame manager not ready");

        nlohmann::json out = {
            {"visible", state->visible},
            {"kind", state->kind},
            {"status", state->status},
            {"productionPoints", state->production_points},
        };
        if (state->fish_pond) {
            out["fishPond"] = {
                {"fishData", state->fish_pond->fish_data},
                {"hp", state->fish_pond->hp},
                {"points", state->fish_pond->points},
                {"comboArrow", state->fish_pond->combo_arrow},
            };
        }
        return out;
    });

    router.add("minigame.key", [](const nlohmann::json& params) {
        const auto vk = params.value("vk", static_cast<std::uint16_t>(0));
        const auto down = params.value("down", true);
        if (vk == 0) throw Error(ErrorCode::kUnavailable, "missing vk");
        if (!game::send_game_key(vk, down)) {
            throw Error(ErrorCode::kUnavailable, "game window not found");
        }
        return nlohmann::json(nullptr);
    });

    router.add("minigame.mouse", [](const nlohmann::json& params) {
        const auto kind = params.value("kind", std::string{"move"});
        const auto dx = params.value("dx", 0);
        const auto dy = params.value("dy", 0);
        if (!game::send_game_mouse(kind, dx, dy)) {
            throw Error(ErrorCode::kUnavailable, "game window not found");
        }
        return nlohmann::json(nullptr);
    });
}

}  // namespace nosvibebot::api