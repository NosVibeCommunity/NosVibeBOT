#include "api/api.hpp"
#include "api/json.hpp"
#include "error.hpp"
#include "game/map.hpp"

namespace nosvibebot::api {

void register_map_api(Router& router, game::GameClient& game) {
    router.add("map.get", [&game](const nlohmann::json&) {
        const auto map = game::read_map(game.layout());
        if (!map) throw Error(ErrorCode::kUnavailable, "no map is loaded");
        return to_json(*map);
    });
}

}  // namespace nosvibebot::api
