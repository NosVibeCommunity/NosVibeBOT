// Validates a layout JSON against a game executable on disk, without starting the game.
// Run it after every game update:
//
//     pnpm check:client "C:\path\to\NostaleClientX.exe" layout.json
//     pnpm check:client --template > layout.json      a layout with every entry and no values
//
// Layouts are files in the data folder of NosVibeBOT (the app: Game layouts), which can
// check one against a running client too. Exit code: 0 if the layout matches,
// 1 if something needs updating, 2 on bad usage.

#include <windows.h>

#include <cstdio>
#include <exception>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <string>
#include <string_view>

#include <nlohmann/json.hpp>

#include "game/layout/resolver.hpp"

namespace {

/// The version in the executable's version resource, e.g. "0.9.3.3261"; empty if it has none.
std::string file_version(const std::filesystem::path& path) {
    DWORD ignored = 0;
    const DWORD size = GetFileVersionInfoSizeW(path.c_str(), &ignored);
    if (size == 0) return {};
    std::string data(size, '\0');
    if (!GetFileVersionInfoW(path.c_str(), 0, size, data.data())) return {};
    VS_FIXEDFILEINFO* info = nullptr;
    UINT length = 0;
    if (!VerQueryValueW(data.data(), L"\\", reinterpret_cast<void**>(&info), &length) || info == nullptr) return {};
    return std::to_string(HIWORD(info->dwFileVersionMS)) + "." + std::to_string(LOWORD(info->dwFileVersionMS)) + "." +
           std::to_string(HIWORD(info->dwFileVersionLS)) + "." + std::to_string(LOWORD(info->dwFileVersionLS));
}

int usage() {
    std::fprintf(stderr,
                 "usage: nosvibebot_layout_check <path to the game executable> <layout.json> [--all]\n"
                 "       nosvibebot_layout_check --template\n");
    return 2;
}

}  // namespace

int wmain(int argc, wchar_t** argv) {
    using namespace nosvibebot::game::layout;

    if (argc == 2 && std::wstring_view(argv[1]) == L"--template") {
        std::printf("%s\n", spec_template().dump(2).c_str());
        return 0;
    }
    if (argc != 3 && argc != 4) return usage();
    const bool all = argc == 4 && std::wstring_view(argv[3]) == L"--all";
    if (argc == 4 && !all) return usage();

    const std::filesystem::path executable = argv[1];
    const std::filesystem::path layout_path = argv[2];
    Resolution resolution;
    try {
        std::ifstream stream(layout_path, std::ios::binary);
        if (!stream) throw std::runtime_error("cannot read the layout file");
        const std::string text{std::istreambuf_iterator<char>(stream), std::istreambuf_iterator<char>()};
        const auto spec = parse_spec(std::string_view(text));
        resolution = resolve(Image::from_file(executable), spec);
    } catch (const std::exception& error) {
        std::fprintf(stderr, "%s\n", error.what());
        return 2;
    }

    const auto version = file_version(executable);
    std::printf("Checking %ls against %ls (version %s)\n\n", layout_path.c_str(), executable.c_str(),
                version.empty() ? "unknown" : version.c_str());
    int problems = 0;
    int quiet = 0;
    for (const auto& check : resolution.checks) {
        if (!check.ok) ++problems;
        // Fields and constants are many and rarely interesting while they pass.
        const bool detail = std::string_view(check.kind) != "field" && std::string_view(check.kind) != "constant";
        if (check.ok && !detail && !all) {
            ++quiet;
            continue;
        }
        std::printf("  %-4s  %-8s  %-36s  %s\n", check.ok ? "ok" : "FAIL", check.kind, check.name.c_str(),
                    check.detail.c_str());
    }
    if (quiet > 0) std::printf("  ok    %d fields and constants (--all lists them)\n", quiet);

    if (problems == 0) {
        std::printf("\nThe layout matches this client.\n");
        return 0;
    }
    std::printf("\n%d problem%s. Fix the layout, verifying each value in Ghidra, and save it as\n"
                "version %s (Game layouts in NosVibeBOT, or layouts/<version>.json in its data folder).\n",
                problems, problems == 1 ? "" : "s", version.empty() ? "<the game's version>" : version.c_str());
    return 1;
}
