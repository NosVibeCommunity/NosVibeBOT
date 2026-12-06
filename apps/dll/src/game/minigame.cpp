#include "game/minigame.hpp"

#include <windows.h>

#include <algorithm>
#include <cwchar>

#include "game/layout/layout.hpp"
#include "game/memory.hpp"

namespace nosvibebot::game {
namespace {

using layout::Class;
using layout::Global;
using memory::Address;

constexpr std::uint8_t kKindStoneQuarry = 0;
constexpr std::uint8_t kKindSawMill = 1;
constexpr std::uint8_t kKindShootingRange = 2;
constexpr std::uint8_t kKindFishPond = 3;

constexpr std::int32_t kStatusPlaying = 2;

constexpr std::uint16_t kVkLeft = 0x25;
constexpr std::uint16_t kVkUp = 0x26;
constexpr std::uint16_t kVkRight = 0x27;

Address read_ptr32(Address addr) {
    if (addr == 0) return 0;
    std::uint32_t value = 0;
    return memory::copy(addr, &value, sizeof(value)) ? static_cast<Address>(value) : 0;
}

std::optional<std::int32_t> read_i32(Address addr) {
    if (addr == 0) return std::nullopt;
    std::int32_t value = 0;
    if (!memory::copy(addr, &value, sizeof(value))) return std::nullopt;
    return value;
}

std::int32_t read_hitbox_width(Address paddle) {
    const Address hitbox_ptr = memory::pointer(paddle, layout::timing_track::kHitbox);
    return read_i32(hitbox_ptr).value_or(0);
}

template <std::size_t TrackSize>
int highest_hit_index(Address paddle, int start_inclusive, int stop_exclusive, bool match_exact_one) {
    const Address data_ptr = memory::pointer(paddle, layout::timing_track::kData);
    if (data_ptr == 0) return -1;

    std::array<std::uint8_t, TrackSize> buf{};
    if (!memory::copy(data_ptr, buf.data(), buf.size())) return -1;

    const int hi = std::clamp(start_inclusive, 0, static_cast<int>(TrackSize) - 1);
    const int lo = std::clamp(stop_exclusive, -1, hi);
    for (int i = hi; i > lo; --i) {
        const std::uint8_t v = buf[static_cast<std::size_t>(i)];
        if (match_exact_one ? (v == 1) : (v != 0)) return i;
    }
    return -1;
}

std::uint16_t solve_stone_quarry(Address current) {
    const auto right_tracks = memory::read(current, layout::stone_quarry::kRightTracks);
    const auto left_tracks = memory::read(current, layout::stone_quarry::kLeftTracks);
    if (!right_tracks || !left_tracks) return 0;

    const std::int32_t hitbox = read_hitbox_width(static_cast<Address>((*right_tracks)[0]));
    if (hitbox <= 0 || hitbox > 278) return 0;

    const int stop = 278 - hitbox;
    int best_left = -1;
    int best_right = -1;

    for (std::uint32_t ptr : *left_tracks) {
        best_left = std::max(best_left, highest_hit_index<300>(static_cast<Address>(ptr), 278, stop, false));
    }
    for (std::uint32_t ptr : *right_tracks) {
        best_right = std::max(best_right, highest_hit_index<300>(static_cast<Address>(ptr), 278, stop, false));
    }

    if (best_left >= 0 && best_left >= best_right) return kVkLeft;
    if (best_right >= 0) return kVkRight;
    return kVkUp;
}

std::uint16_t solve_saw_mill(Address current, std::uint8_t combo, bool human_time) {
    const Address left = memory::pointer(current, layout::saw_mill::kLeftPaddle);
    const Address right = memory::pointer(current, layout::saw_mill::kRightPaddle);
    if (left == 0 || right == 0) return 0;

    const std::int32_t hitbox = read_hitbox_width(left);
    int stop = 327;
    if (human_time && combo >= 5 && hitbox > 0) {
        stop = std::clamp(397 - hitbox + 38, 0, 398);
    }

    const int best_left = highest_hit_index<400>(left, 399, stop, true);
    const int best_right = highest_hit_index<400>(right, 399, stop, true);

    if (best_left >= 0 && best_left >= best_right) return kVkLeft;
    if (best_right >= 0) return kVkRight;
    return 0;
}

std::uint16_t solve_shooting_range(Address current, std::uint8_t ammo) {
    if (ammo == 0) return kVkUp;

    const auto right_tracks = memory::read(current, layout::shooting_range::kRightTracks);
    const auto left_tracks = memory::read(current, layout::shooting_range::kLeftTracks);
    if (!right_tracks || !left_tracks) return 0;

    const std::int32_t hitbox = read_hitbox_width(static_cast<Address>((*left_tracks)[0]));
    if (hitbox <= 0 || hitbox > 478) return 0;

    const int stop = 478 - hitbox;
    int best_left = -1;
    int best_right = -1;

    for (std::uint32_t ptr : *left_tracks) {
        best_left = std::max(best_left, highest_hit_index<500>(static_cast<Address>(ptr), 478, stop, false));
    }
    for (std::uint32_t ptr : *right_tracks) {
        best_right = std::max(best_right, highest_hit_index<500>(static_cast<Address>(ptr), 478, stop, false));
    }

    if (best_left >= 0 && best_left >= best_right) return kVkLeft;
    if (best_right >= 0) return kVkRight;
    return 0;
}

HWND find_game_window() {
    struct Search {
        DWORD pid;
        HWND result = nullptr;
    } search{GetCurrentProcessId(), nullptr};

    EnumWindows(
        [](HWND hwnd, LPARAM lparam) -> BOOL {
            auto* s = reinterpret_cast<Search*>(lparam);
            DWORD pid = 0;
            GetWindowThreadProcessId(hwnd, &pid);
            if (pid != s->pid) return TRUE;
            wchar_t cls[64]{};
            if (GetClassNameW(hwnd, cls, 64) > 0 && std::wcscmp(cls, layout::kMainWindowClass) == 0) {
                s->result = hwnd;
                return FALSE;
            }
            return TRUE;
        },
        reinterpret_cast<LPARAM>(&search));
    return search.result;
}

}  // namespace

std::optional<MinigameState> read_minigame(const layout::ResolvedLayout& layout, bool human_time) {
    const Address manager_slot = layout.address(Global::kMiniGameManager);
    Address manager = read_ptr32(manager_slot);
    if (!memory::is_instance(manager, layout.vmt(Class::kMiniGameManager))) {
        manager = memory::global(manager_slot);
        if (!memory::is_instance(manager, layout.vmt(Class::kMiniGameManager))) return std::nullopt;
    }

    MinigameState state;

    if (const Address points_obj = read_ptr32(layout.address(Global::kMiniGamePoints)); points_obj != 0) {
        if (const auto prod = memory::read(points_obj, layout::minigame_points::kProductionPoints)) {
            state.production_points = *prod;
        }
    }

    if (const Address arrow_obj = read_ptr32(layout.address(Global::kArrowWidget)); arrow_obj != 0) {
        if (const Address arrows = memory::pointer(arrow_obj, layout::minigame_points::kArrowList); arrows != 0) {
            const std::uint32_t base = layout::minigame_arrow::kVisible.offset();
            const std::uint32_t stride = layout::minigame_arrow::kStride.value();
            for (std::uint8_t i = 0; i < 8; ++i) {
                std::uint8_t vis = 0;
                if (memory::copy(arrows + base + i * stride, &vis, sizeof(vis)) && vis == 1) {
                    state.arrow_mask |= static_cast<std::uint8_t>(1u << i);
                }
            }
        }
    }

    const Address current = memory::pointer(manager, layout::minigame_manager::kCurrent);
    const auto kind = memory::read(manager, layout::minigame_manager::kCurrentType);
    if (current == 0 || !kind) return state;

    state.kind = *kind;
    state.visible = memory::read(current, layout::widget::kVisible).value_or(0) != 0;
    if (!state.visible) return state;

    state.status = memory::read(current, layout::minigame_common::kStatus).value_or(0);

    switch (state.kind) {
        case kKindStoneQuarry:
            state.hp = memory::read(current, layout::stone_quarry::kHp).value_or(0);
            state.points = memory::read(current, layout::stone_quarry::kPoints).value_or(0);
            if (state.status == kStatusPlaying) {
                state.suggested_key = solve_stone_quarry(current);
            }
            break;

        case kKindSawMill:
            state.hp = memory::read(current, layout::saw_mill::kHp).value_or(0);
            state.points = memory::read(current, layout::saw_mill::kPoints).value_or(0);
            state.combo = memory::read(current, layout::saw_mill::kCombo).value_or(0);
            if (state.status == kStatusPlaying) {
                state.suggested_key = solve_saw_mill(current, state.combo, human_time);
            }
            break;

        case kKindShootingRange:
            state.hp = memory::read(current, layout::shooting_range::kHp).value_or(0);
            state.points = memory::read(current, layout::shooting_range::kPoints).value_or(0);
            state.ammo = memory::read(current, layout::shooting_range::kAmmo).value_or(0);
            if (state.status == kStatusPlaying) {
                state.suggested_key = solve_shooting_range(current, state.ammo);
            }
            break;

        case kKindFishPond: {
            state.hp = memory::read(current, layout::fish_pond::kHp).value_or(0);
            state.points = memory::read(current, layout::fish_pond::kPoints).value_or(0);
            FishPondState fp;
            fp.fish_data = memory::read(current, layout::fish_pond::kFishData).value_or(std::array<std::uint8_t, 4>{});
            fp.combo_arrow = memory::read(current, layout::fish_pond::kComboArrow).value_or(0);
            state.fish_pond = fp;
            break;
        }

        default:
            break;
    }

    return state;
}

bool send_game_key(std::uint16_t vk, bool down) {
    const HWND hwnd = find_game_window();
    if (hwnd == nullptr) return false;
    const UINT msg = down ? WM_KEYDOWN : WM_KEYUP;
    const LPARAM lparam = down ? 1 : 0;
    return PostMessageW(hwnd, msg, static_cast<WPARAM>(vk), lparam) != FALSE;
}

bool send_game_mouse(std::string_view kind, std::int32_t dx, std::int32_t dy) {
    const HWND hwnd = find_game_window();
    if (hwnd == nullptr) return false;

    RECT rc{};
    if (!GetClientRect(hwnd, &rc)) return false;

    const std::int32_t x = (kind == "reset") ? 0 : (rc.right / 2) + dx;
    const std::int32_t y = (kind == "reset") ? 0 : (rc.bottom / 2) + dy;
    const LPARAM lparam = static_cast<LPARAM>(
        ((static_cast<std::uint32_t>(y) & 0xffffu) << 16) | (static_cast<std::uint32_t>(x) & 0xffffu));

    UINT msg = WM_MOUSEMOVE;
    WPARAM wparam = 0;
    if (kind == "down") {
        msg = WM_LBUTTONDOWN;
        wparam = MK_LBUTTON;
    } else if (kind == "up") {
        msg = WM_LBUTTONUP;
        wparam = 0;
    }

    return PostMessageW(hwnd, msg, wparam, lparam) != FALSE;
}

}  // namespace nosvibebot::game