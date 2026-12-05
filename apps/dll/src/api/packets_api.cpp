#include <algorithm>
#include <string>
#include <vector>

#include "api/api.hpp"
#include "api/json.hpp"
#include "error.hpp"
#include "game/memory.hpp"

namespace nosvibebot::api {
namespace {

using nlohmann::json;

game::PacketDirection direction_of(const json& params) {
    if (!params.is_object() || !params.contains("direction")) {
        throw Error(ErrorCode::kInvalidParams, "`direction` is required");
    }
    return packet_direction_from(params["direction"]);
}

/// The `blocked` param: a list of `{direction, header}`.
std::vector<game::PacketRule> rules_of(const json& params) {
    const json rules = params.value("blocked", json::array());
    if (!rules.is_array()) throw Error(ErrorCode::kInvalidParams, "`blocked` must be a list of rules");

    std::vector<game::PacketRule> result;
    for (const json& rule : rules) {
        if (!rule.is_object() || !rule.value("header", json()).is_string() || rule["header"].get<std::string>().empty()) {
            throw Error(ErrorCode::kInvalidParams, "a rule needs a `direction` and a `header`");
        }
        result.push_back({direction_of(rule), rule["header"].get<std::string>()});
    }
    return result;
}

/// The params of `names.configure`: `{enabled, seed, chosen: {"<id>": "<name>"}}`.
game::NameSettings name_settings_of(const json& params) {
    if (!params.is_object() || !params.value("enabled", json()).is_boolean()) {
        throw Error(ErrorCode::kInvalidParams, "`enabled` is required");
    }
    game::NameSettings settings;
    settings.enabled = params["enabled"].get<bool>();
    settings.seed = params.value("seed", 0u);
    const json chosen = params.value("chosen", json::object());
    if (!chosen.is_object()) throw Error(ErrorCode::kInvalidParams, "`chosen` must map ids to names");
    for (const auto& [id, name] : chosen.items()) {
        std::uint32_t character = 0;
        try {
            character = static_cast<std::uint32_t>(std::stoul(id));
        } catch (...) {
            throw Error(ErrorCode::kInvalidParams, "`chosen` must map ids to names");
        }
        const std::string utf8 = name.is_string() ? name.get<std::string>() : std::string();
        const std::string text = game::memory::ansi_from_utf8(utf8);
        // A name is one word of a packet: no spaces, and none of what separates its parts; and
        // one the game's code page can write, not with what Windows puts for what it cannot.
        // One that cannot be is left out, so that the others (and turning them off) still work.
        const bool usable = !text.empty() && text.size() <= 96 && game::memory::utf8_from_ansi(text) == utf8 &&
                            std::none_of(text.begin(), text.end(), [](unsigned char c) { return c <= ' ' || c == '|' || c == '^'; });
        if (usable) settings.chosen.emplace(character, text);
    }
    return settings;
}

}  // namespace

void register_packets_api(Router& router, game::PacketHub& packets) {
    router.add("packets.configure", [&packets](const json& params) {
        if (!params.is_object() || !params.value("capture", json()).is_boolean()) {
            throw Error(ErrorCode::kInvalidParams, "`capture` is required");
        }
        packets.configure(params["capture"].get<bool>(), rules_of(params));
        return json();
    });

    router.add("packets.inject", [&packets](const json& params) {
        const auto direction = direction_of(params);
        if (!params.value("text", json()).is_string()) throw Error(ErrorCode::kInvalidParams, "`text` is required");
        packets.inject(direction, params["text"].get<std::string>());
        return json();
    }, Lane::kGameThread);

    router.add("names.configure", [&packets](const json& params) {
        packets.configure_names(name_settings_of(params));
        return json();
    }, Lane::kGameThread);
}

}  // namespace nosvibebot::api
