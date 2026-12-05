#include "peek/peek.hpp"

#include <algorithm>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <string_view>
#include <tuple>

#include <nlohmann/json.hpp>

#include "api/json.hpp"
#include "game/layout/resolver.hpp"
#include "game/layout/scanner.hpp"
#include "game/map.hpp"
#include "game/memory.hpp"
#include "game/player.hpp"

namespace {

using namespace nosvibebot;
using game::layout::ResolvedLayout;
using nlohmann::json;

/// More matches than are worth listing for a probe.
constexpr std::size_t kMaxProbeMatches = 50;

/// Images are large; keep the last few files scanned (in practice there is one game installed).
constexpr std::size_t kMaxCachedImages = 2;

std::string hex(std::uint64_t value) {
    char text[24];
    std::snprintf(text, sizeof(text), "0x%llx", static_cast<unsigned long long>(value));
    return text;
}

/// The executable at `path`, read from disk; remembered until the file changes.
std::shared_ptr<const game::layout::Image> image_of(const std::filesystem::path& path) {
    using Key = std::pair<std::wstring, std::filesystem::file_time_type>;
    static std::mutex mutex;
    static std::map<Key, std::shared_ptr<const game::layout::Image>> known;

    const Key key{path.native(), std::filesystem::last_write_time(path)};
    {
        const std::lock_guard lock(mutex);
        if (const auto found = known.find(key); found != known.end()) return found->second;
    }
    auto image = std::make_shared<const game::layout::Image>(game::layout::Image::from_file(path));
    const std::lock_guard lock(mutex);
    if (known.size() >= kMaxCachedImages) known.clear();
    return known.emplace(key, std::move(image)).first->second;
}

/// The layout resolved for the executable at `path`; null if it does not match that build.
/// Remembered per file and layout, because resolving means scanning the whole executable.
std::shared_ptr<const ResolvedLayout> layout_for(const std::filesystem::path& path, std::string_view layout) {
    using Key = std::tuple<std::wstring, std::filesystem::file_time_type, std::size_t>;
    static std::mutex mutex;
    static std::map<Key, std::shared_ptr<const ResolvedLayout>> known;

    const Key key{path.native(), std::filesystem::last_write_time(path), std::hash<std::string_view>{}(layout)};
    {
        const std::lock_guard lock(mutex);
        if (const auto found = known.find(key); found != known.end()) return found->second;
    }
    const auto resolution = game::layout::resolve(*image_of(path), game::layout::parse_spec(layout));
    auto resolved = resolution.layout ? std::make_shared<const ResolvedLayout>(*resolution.layout) : nullptr;
    const std::lock_guard lock(mutex);
    // Forget other files and layouts once they pile up; there are a handful at most.
    if (known.size() > 16) known.clear();
    return known.emplace(key, std::move(resolved)).first->second;
}

/// The client's language code, as the routine that opens the language file builds it; empty
/// if it cannot be read. The number is set once at startup, from the command line.
std::string read_language(const ResolvedLayout& layout) {
    using game::layout::Global;
    using game::memory::Address;
    namespace memory = game::memory;
    constexpr std::size_t kMaxCodeBytes = 4;
    const Address number = memory::pointer(layout.address(Global::kLanguage));
    const Address codes = memory::pointer(layout.address(Global::kLanguageCodes));
    const auto index = memory::read<std::uint8_t>(number);
    if (number == 0 || codes == 0 || !index) return {};
    std::string code = memory::ansi_string(memory::pointer(codes + Address{*index} * sizeof(std::uint32_t)));
    const bool plausible = !code.empty() && code.size() <= kMaxCodeBytes &&
                           std::all_of(code.begin(), code.end(), [](char c) { return c >= 'A' && c <= 'Z'; });
    return plausible ? code : std::string{};
}

std::size_t write(const std::string& text, char* buffer, std::size_t capacity) {
    if (text.empty() || text.size() > capacity) return 0;
    std::memcpy(buffer, text.data(), text.size());
    return text.size();
}

std::string error_json(const char* message) {
    return json{{"error", message}}.dump();
}

json probe(const game::layout::Image& image, const json& request) {
    if (request.contains("class")) {
        const auto name = request.at("class").get<std::string>();
        json classes = json::array();
        for (const auto vmt : game::layout::find_classes(image, name)) {
            classes.push_back({{"vmt", hex(vmt)}, {"size", hex(game::layout::instance_size(image, vmt))}});
        }
        return {{"classes", std::move(classes)}};
    }
    const auto pattern = request.at("pattern").get<std::string>();
    if (!game::layout::is_valid_pattern(pattern)) {
        return {{"error", "the pattern is malformed: hex bytes and ?? separated by spaces, at least one fixed byte"}};
    }
    const auto found = game::layout::find_code(image, pattern);
    const bool with_operand = request.contains("operand") && !request.at("operand").is_null();
    const auto operand = with_operand ? request.at("operand").get<std::uint32_t>() : 0;
    json matches = json::array();
    for (std::size_t i = 0; i < found.size() && i < kMaxProbeMatches; ++i) {
        json match = {{"address", hex(found[i])}};
        if (with_operand) {
            if (const auto value = image.read_u32(found[i] + operand)) {
                match["operand"] = hex(*value);
                match["operandInImage"] = image.contains(*value);
            }
        }
        matches.push_back(std::move(match));
    }
    return {{"count", found.size()}, {"matches", std::move(matches)}};
}

}  // namespace

std::size_t nosvibebot_peek_language(void* process, const wchar_t* executable, const char* layout,
                                   std::size_t layout_size, char* buffer, std::size_t capacity) noexcept {
    try {
        const auto resolved = layout_for(executable, {layout, layout_size});
        if (!resolved) return 0;
        const game::layout::ValuesScope values(resolved->values());
        const game::memory::ProcessScope reading(process);
        return write(read_language(*resolved), buffer, capacity);
    } catch (...) {
        return 0;
    }
}

std::size_t nosvibebot_peek(void* process, const wchar_t* executable, const char* layout, std::size_t layout_size,
                          char* buffer, std::size_t capacity) noexcept {
    try {
        const auto resolved = layout_for(executable, {layout, layout_size});
        if (!resolved) return 0;

        const game::layout::ValuesScope values(resolved->values());
        const game::memory::ProcessScope reading(process);
        const auto player = game::read_player(*resolved);
        const auto map = game::read_map(*resolved);
        if (!player || !map) return 0;

        return write(json{{"player", api::to_json(*player)}, {"map", api::to_json(*map)}}.dump(), buffer, capacity);
    } catch (...) {
        return 0;  // an unreadable file, layout or process: nothing to report
    }
}

std::size_t nosvibebot_check_layout(const wchar_t* executable, const char* layout, std::size_t layout_size,
                                  char* buffer, std::size_t capacity) noexcept {
    try {
        std::string text;
        try {
            const auto spec = game::layout::parse_spec(std::string_view{layout, layout_size});
            const auto resolution = game::layout::resolve(*image_of(executable), spec);
            json checks = json::array();
            for (const auto& check : resolution.checks) {
                checks.push_back({{"kind", check.kind}, {"name", check.name}, {"ok", check.ok}, {"detail", check.detail}});
            }
            text = json{{"ok", resolution.layout.has_value()}, {"checks", std::move(checks)}}.dump();
        } catch (const std::exception& error) {
            text = error_json(error.what());
        }
        return write(text, buffer, capacity);
    } catch (...) {
        return 0;
    }
}

std::size_t nosvibebot_probe(const wchar_t* executable, const char* request, std::size_t request_size, char* buffer,
                           std::size_t capacity) noexcept {
    try {
        std::string text;
        try {
            text = probe(*image_of(executable), json::parse(std::string_view{request, request_size})).dump();
        } catch (const std::exception& error) {
            text = error_json(error.what());
        }
        return write(text, buffer, capacity);
    } catch (...) {
        return 0;
    }
}

std::size_t nosvibebot_layout_template(char* buffer, std::size_t capacity) noexcept {
    try {
        return write(game::layout::spec_template().dump(), buffer, capacity);
    } catch (...) {
        return 0;
    }
}
