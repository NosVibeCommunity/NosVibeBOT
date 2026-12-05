#include <cstdint>
#include <limits>
#include <string>

#include "api/api.hpp"
#include "error.hpp"
#include "game/friends.hpp"
#include "game/login.hpp"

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

const char* screen_name(game::Screen screen) {
    switch (screen) {
        case game::Screen::kLoading: return "loading";
        case game::Screen::kServerSelection: return "server_selection";
        case game::Screen::kCharacterSelection: return "character_selection";
        case game::Screen::kInGame: return "in_game";
    }
    return "loading";
}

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

json to_json(const game::Server& server) {
    json channels = json::array();
    for (const auto& channel : server.channels) {
        channels.push_back({{"id", channel.id}, {"load", channel.load}, {"loadLevel", channel.load_level}});
    }
    return {{"id", server.id}, {"name", server.name}, {"channels", std::move(channels)}};
}

json to_json(const game::CharacterSlot& character) {
    return {
        {"slot", character.slot},
        {"name", character.name},
        {"class", class_name(character.player_class)},
        {"level", character.level},
        {"heroLevel", character.hero_level},
        {"mustRename", character.must_rename},
    };
}

json to_json(const game::Friend& person) {
    return {{"id", person.id}, {"name", person.name}, {"online", person.online}, {"relation", person.relation}};
}

}  // namespace

void register_login_api(Router& router, game::GameClient& game) {
    router.add("login.screen", [&game](const json&) { return json(screen_name(game::read_screen(game.layout()))); });

    router.add("login.servers", [&game](const json&) {
        auto result = json::array();
        for (const auto& server : game::read_servers(game.layout())) result.push_back(to_json(server));
        return result;
    });

    router.add("login.selectServer", [&game](const json& params) {
        game::select_server(game, number<std::uint16_t>(params, "server"), number<std::uint16_t>(params, "channel"));
        return json();
    }, Lane::kGameThread);

    router.add("login.characters", [&game](const json&) {
        auto result = json::array();
        for (const auto& character : game::read_characters(game.layout())) result.push_back(to_json(character));
        return result;
    });

    router.add("login.selectCharacter", [&game](const json& params) {
        game::select_character(game, number<std::uint8_t>(params, "slot"));
        return json();
    }, Lane::kGameThread);

    router.add("login.logout", [&game](const json&) {
        game::logout(game);
        return json();
    }, Lane::kGameThread);
}

void register_friends_api(Router& router, game::GameClient& game) {
    router.add("friends.list", [&game](const json&) {
        auto result = json::array();
        for (const auto& person : game::read_friends(game.layout())) result.push_back(to_json(person));
        return result;
    });

    router.add("friends.joinMiniland", [&game](const json& params) {
        game::join_miniland(game, number<std::uint32_t>(params, "id"));
        return json();
    }, Lane::kGameThread);
}

}  // namespace nosvibebot::api
