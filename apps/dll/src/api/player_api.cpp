#include "api/api.hpp"
#include "api/json.hpp"
#include "error.hpp"
#include "game/player.hpp"

namespace nosvibebot::api {

void register_player_api(Router& router, game::GameClient& game) {
    router.add("player.get", [&game](const nlohmann::json&) {
        const auto player = game::read_player(game.layout());
        if (!player) throw Error(ErrorCode::kUnavailable, "no character is in the game");
        return to_json(*player);
    });
}

}  // namespace nosvibebot::api
