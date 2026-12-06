#include "game/minigame.hpp"

#include <windows.h>

#include <cwchar>

#include "game/layout/layout.hpp"
#include "game/memory.hpp"

namespace nosvibebot::game {
namespace {

using layout::Class;
using layout::Global;
using memory::Address;

constexpr std::uint8_t kFishPondKind = 3;

Address read_ptr32(Address addr) {
    if (addr == 0) return 0;
    std::uint32_t value = 0;
    return memory::copy(addr, &value, sizeof(value)) ? static_cast<Address>(value) : 0;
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

std::optional<MinigameState> read_minigame(const layout::ResolvedLayout& layout) {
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

    const Address current = memory::pointer(manager, layout::minigame_manager::kCurrent);
    const auto kind = memory::read(manager, layout::minigame_manager::kCurrentType);
    if (current == 0 || !kind) return state;

    state.kind = *kind;
    state.visible = memory::read(current, layout::widget::kVisible).value_or(0) != 0;
    if (!state.visible) return state;

    state.status = memory::read(current, layout::minigame_common::kStatus).value_or(0);

    if (state.kind == kFishPondKind) {
        FishPondState fp;
        fp.fish_data = memory::read(current, layout::fish_pond::kFishData).value_or(std::array<std::uint8_t, 4>{});
        fp.hp = memory::read(current, layout::fish_pond::kHp).value_or(0);
        fp.points = memory::read(current, layout::fish_pond::kPoints).value_or(0);
        fp.combo_arrow = memory::read(current, layout::fish_pond::kComboArrow).value_or(0);
        state.fish_pond = fp;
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