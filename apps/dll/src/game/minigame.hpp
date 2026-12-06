#pragma once

#include <array>
#include <cstdint>
#include <optional>
#include <string_view>

#include "game/layout/resolver.hpp"

namespace nosvibebot::game {

struct FishPondState {
    std::array<std::uint8_t, 4> fish_data{};
    std::uint8_t combo_arrow = 0;
};

struct MinigameState {
    bool visible = false;
    std::uint8_t kind = 0xff;  // 0=stone_quarry, 1=saw_mill, 2=shooting_range, 3=fish_pond
    std::int32_t status = 0;
    std::int32_t production_points = 0;
    std::uint16_t points = 0;
    std::uint8_t hp = 0;
    std::uint8_t combo = 0;
    std::uint8_t ammo = 0;
    std::uint16_t suggested_key = 0;
    std::optional<FishPondState> fish_pond;
    std::uint8_t arrow_mask = 0;  // bitmask of visible Miniland building arrows (bits 0..7)
};

std::optional<MinigameState> read_minigame(const layout::ResolvedLayout& layout, bool human_time);
bool send_game_key(std::uint16_t vk, bool down);
bool send_game_mouse(std::string_view kind, std::int32_t dx, std::int32_t dy);

}  // namespace nosvibebot::game