cmake_minimum_required(VERSION 3.24)
project(nosvibebot_dll VERSION 0.1.0 LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
# Static CRT: the DLL must not depend on a redistributable inside the target process.
# A library linked into a Rust program must use the C runtime Rust uses: the NosVibeBOT app
# links the static one too (.cargo/config.toml), and builds nosvibebot_reader with
# NOSVIBEBOT_APP_CRT only when it links the DLL one instead (crates/clients/build.rs).
option(NOSVIBEBOT_APP_CRT "Use the DLL C runtime, as a Rust program without crt-static does (for nosvibebot_reader)" OFF)
if(NOSVIBEBOT_APP_CRT)
    set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreadedDLL")
else()
    set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")
endif()

# Header-only JSON library, pinned by hash. Downloaded on the first configure.
include(FetchContent)
FetchContent_Declare(json
    URL https://github.com/nlohmann/json/releases/download/v3.11.3/json.tar.xz
    URL_HASH SHA256=d6c65aca6b1ed68e7a182f4757257b107ae403032760ed6ef121c9d55e81757d
    DOWNLOAD_EXTRACT_TIMESTAMP TRUE)
FetchContent_MakeAvailable(json)

# MinHook: installs the hooks on the game's packet routines. Pinned by hash like the JSON
# library; only its sources are used (SOURCE_SUBDIR keeps its own build files out), so that
# it is compiled with this project's settings.
FetchContent_Declare(minhook
    URL https://github.com/TsudaKageyu/minhook/archive/refs/tags/v1.3.4.tar.gz
    URL_HASH SHA256=1aebeae4ca898330c507860acc2fca2eb335fe446a3a2b8444c3bf8b2660a14e
    DOWNLOAD_EXTRACT_TIMESTAMP TRUE
    SOURCE_SUBDIR not-built-with-its-own-cmake)
FetchContent_MakeAvailable(minhook)
add_library(minhook STATIC
    ${minhook_SOURCE_DIR}/src/buffer.c
    ${minhook_SOURCE_DIR}/src/hook.c
    ${minhook_SOURCE_DIR}/src/trampoline.c
    ${minhook_SOURCE_DIR}/src/hde/hde32.c
    ${minhook_SOURCE_DIR}/src/hde/hde64.c
)
target_include_directories(minhook PUBLIC ${minhook_SOURCE_DIR}/include)

# What the DLL needs to know about the client (layout.def), the code that reads a layout JSON
# and validates it against an executable. Shared by the DLL, the app's reader and the
# offline checker so all three run the same checks. No values are compiled in: they come
# from a layout file NosVibeBOT hands over.
add_library(nosvibebot_layout STATIC
    src/game/layout/image.cpp
    src/game/layout/resolver.cpp
    src/game/layout/scanner.cpp
    src/game/layout/spec.cpp
    src/game/layout/values.cpp
)
target_include_directories(nosvibebot_layout PUBLIC src)
target_link_libraries(nosvibebot_layout PUBLIC nlohmann_json::nlohmann_json)

add_library(nosvibebot_dll SHARED
    src/dllmain.cpp
    src/runtime.cpp
    src/api/router.cpp
    src/diag/log.cpp
    src/diag/watchdog.cpp
    src/api/actions_api.cpp
    src/api/companions_api.cpp
    src/api/client_api.cpp
    src/api/entities_api.cpp
    src/api/inventory_api.cpp
    src/api/json.cpp
    src/api/layout_api.cpp
    src/api/login_api.cpp
    src/api/player_api.cpp
    src/api/map_api.cpp
    src/api/packets_api.cpp
    src/game/actions.cpp
    src/game/call.cpp
    src/game/client.cpp
    src/game/companions.cpp
    src/game/entities.cpp
    src/game/friends.cpp
    src/game/game_thread.cpp
    src/game/inventory.cpp
    src/game/item.cpp
    src/game/login.cpp
    src/game/map.cpp
    src/game/memory.cpp
    src/game/monster.cpp
    src/game/object.cpp
    src/game/names.cpp
    src/game/packets.cpp
    src/game/player.cpp
    src/game/skills.cpp
    src/game/slots.cpp
    src/ipc/pipe_client.cpp
    src/api/minigame_api.cpp
    src/game/minigame.cpp
)
set_target_properties(nosvibebot_dll PROPERTIES OUTPUT_NAME "nosvibebot" PREFIX "")
target_link_libraries(nosvibebot_dll PRIVATE nosvibebot_layout minhook nlohmann_json::nlohmann_json dbghelp)
target_compile_definitions(nosvibebot_dll PRIVATE NOSVIBEBOT_DLL_VERSION="${PROJECT_VERSION}")

# The DLL's reading code pointed at another process: linked into the NosVibeBOT app, which
# shows the character of a client before it is injected. See src/peek/peek.hpp.
add_library(nosvibebot_reader STATIC
    src/peek/peek.cpp
    src/api/json.cpp
    src/game/map.cpp
    src/game/memory.cpp
    src/game/object.cpp
    src/game/player.cpp
)
target_link_libraries(nosvibebot_reader PUBLIC nosvibebot_layout PRIVATE nlohmann_json::nlohmann_json)

# `pnpm check:client <exe> <layout.json>`: validates a layout against a game executable on disk.
add_executable(nosvibebot_layout_check tools/layout_check.cpp)
target_link_libraries(nosvibebot_layout_check PRIVATE nosvibebot_layout version)

foreach(target nosvibebot_layout nosvibebot_dll nosvibebot_reader nosvibebot_layout_check)
    target_compile_definitions(${target} PRIVATE WIN32_LEAN_AND_MEAN NOMINMAX UNICODE _UNICODE)
    if(MSVC)
        target_compile_options(${target} PRIVATE /W4 /permissive- /utf-8)
    endif()
endforeach()
