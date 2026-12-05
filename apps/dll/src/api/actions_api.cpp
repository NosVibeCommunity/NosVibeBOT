#include <cstdint>
#include <optional>

#include "api/api.hpp"
#include "api/json.hpp"
#include "error.hpp"

namespace nosvibebot::api {
namespace {

using nlohmann::json;

/// A whole number param in the range of `T`.
template <class T>
T number(const json& params, const char* name) {
    const json value = params.is_object() ? params.value(name, json()) : json();
    if (!value.is_number_unsigned() || value.get<std::uint64_t>() > std::numeric_limits<T>::max()) {
        throw Error(ErrorCode::kInvalidParams, std::string("`") + name + "` is required and must be a whole number");
    }
    return value.get<T>();
}

game::Position cell_of(const json& params) {
    return {number<std::uint16_t>(params, "x"), number<std::uint16_t>(params, "y")};
}

/// An entity named by `{type, id}`.
game::EntityRef entity_of(const json& params) {
    if (!params.is_object() || !params.contains("type")) {
        throw Error(ErrorCode::kInvalidParams, "an entity is named by its `type` and `id`");
    }
    return {entity_type_from(params["type"]), number<std::uint32_t>(params, "id")};
}

}  // namespace

void register_actions_api(Router& router, game::Actions& actions) {
    router.add("player.walk", [&actions](const json& params) { return json(actions.walk(cell_of(params))); }, Lane::kGameThread);

    router.add("player.stop", [&actions](const json&) {
        actions.stop();
        return json();
    }, Lane::kGameThread);

    router.add("skills.use", [&actions](const json& params) {
        const auto cast_id = number<std::uint16_t>(params, "castId");
        std::optional<game::EntityRef> target;
        if (const json named = params.value("target", json()); !named.is_null()) target = entity_of(named);
        const json select = params.value("select", json(false));
        if (!select.is_boolean()) throw Error(ErrorCode::kInvalidParams, "`select` must be true or false");

        actions.use_skill(cast_id, target, select.get<bool>());
        return json();
    }, Lane::kGameThread);

    router.add("inventory.use", [&actions](const json& params) {
        std::optional<game::EntityRef> target;
        const json named = params.is_object() ? params.value("target", json()) : json();
        if (!named.is_null()) target = entity_of(named);
        actions.use_item(number<std::uint32_t>(params, "vnum"), target);
        return json();
    }, Lane::kGameThread);

    router.add("player.pickUp", [&actions](const json& params) {
        actions.pick_up(number<std::uint32_t>(params, "id"));
        return json();
    }, Lane::kGameThread);

    router.add("player.collect", [&actions](const json& params) {
        actions.collect(number<std::uint32_t>(params, "id"));
        return json();
    }, Lane::kGameThread);

    router.add("player.target", [&actions](const json& params) {
        actions.target(entity_of(params));
        return json();
    }, Lane::kGameThread);

    router.add("player.rest", [&actions](const json& params) {
        const json rest = params.is_object() ? params.value("rest", json()) : json();
        if (!rest.is_null() && !rest.is_boolean()) throw Error(ErrorCode::kInvalidParams, "`rest` must be true or false");
        actions.rest(rest.is_null() ? std::nullopt : std::optional<bool>(rest.get<bool>()));
        return json();
    }, Lane::kGameThread);

    router.add("companions.walk", [&actions](const json& params) { return json(actions.walk_companions(cell_of(params))); }, Lane::kGameThread);

    router.add("companions.attack", [&actions](const json& params) {
        return json(actions.attack_with_companions(entity_of(params)));
    }, Lane::kGameThread);
}

}  // namespace nosvibebot::api
