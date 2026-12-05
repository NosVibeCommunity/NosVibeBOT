#include <nlohmann/json.hpp>

#include "api/api.hpp"
#include "error.hpp"

namespace nosvibebot::api {

void register_layout_api(Router& router, game::GameClient& game) {
    // { "layout": <layout JSON> } -> { "unchanged": bool, "note"?: string }
    router.add("layout.load", [&game](const nlohmann::json& params) -> nlohmann::json {
        if (!params.is_object() || !params.contains("layout")) {
            throw Error(ErrorCode::kInvalidParams, "expected { \"layout\": { ... } }");
        }
        const auto outcome = game.load(params.at("layout"));
        nlohmann::json result = {{"unchanged", outcome.unchanged}};
        if (!outcome.note.empty()) result["note"] = outcome.note;
        return result;
    }, Lane::kLong);
}

}  // namespace nosvibebot::api
