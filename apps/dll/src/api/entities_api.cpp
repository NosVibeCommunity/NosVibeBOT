#include <vector>

#include "api/api.hpp"
#include "api/json.hpp"
#include "error.hpp"
#include "game/entities.hpp"

namespace nosvibebot::api {
namespace {

using nlohmann::json;

/// The optional `types` param: which kinds to list. All of them when it is absent.
std::vector<game::EntityType> requested_types(const json& params) {
    const auto types = params.is_object() ? params.find("types") : params.end();
    if (!params.is_object() || types == params.end() || types->is_null()) {
        return {std::begin(game::kAllEntityTypes), std::end(game::kAllEntityTypes)};
    }
    if (!types->is_array()) throw Error(ErrorCode::kInvalidParams, "`types` must be a list of entity types");

    std::vector<game::EntityType> result;
    for (const json& name : *types) result.push_back(entity_type_from(name));
    return result;
}

}  // namespace

void register_entities_api(Router& router, game::GameClient& game) {
    router.add("entities.list", [&game](const json& params) {
        json result = json::array();
        for (const auto& entity : game::read_entities(game.layout(), requested_types(params))) {
            result.push_back(to_json(entity));
        }
        return result;
    });

    router.add("entities.get", [&game](const json& params) {
        if (!params.is_object() || !params.contains("type") || !params.value("id", json()).is_number_unsigned()) {
            throw Error(ErrorCode::kInvalidParams, "`type` and `id` are required");
        }
        const auto entity = game::find_entity(game.layout(), entity_type_from(params["type"]),
                                              params["id"].get<std::uint32_t>());
        if (!entity) throw Error(ErrorCode::kUnavailable, "there is no such entity on the map");
        return to_json(*entity);
    });
}

}  // namespace nosvibebot::api
