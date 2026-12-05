#include "game/layout/scanner.hpp"

#include <algorithm>
#include <charconv>
#include <cstring>
#include <optional>

namespace nosvibebot::game::layout {
namespace {

// Offsets of the header that precedes a Delphi VMT, relative to the VMT itself.
constexpr Address kVmtSelfPointer = 0x4c;   // points back at the VMT
constexpr Address kVmtClassName = 0x2c;     // points at the length-prefixed class name
constexpr Address kVmtInstanceSize = 0x28;  // u32

/// One byte of a pattern: a fixed value, or a wildcard when empty.
using PatternByte = std::optional<std::uint8_t>;

std::vector<PatternByte> parse_pattern(std::string_view text) {
    std::vector<PatternByte> pattern;
    std::size_t position = 0;
    while (position < text.size()) {
        if (text[position] == ' ') {
            ++position;
            continue;
        }
        const auto token = text.substr(position, 2);
        position += token.size();
        std::uint8_t value = 0;
        if (token == "??") {
            pattern.emplace_back(std::nullopt);
        } else if (token.size() == 2 && std::from_chars(token.data(), token.data() + 2, value, 16).ec == std::errc{}) {
            pattern.emplace_back(value);
        } else {
            return {};
        }
    }
    return pattern;
}

bool matches(const std::uint8_t* bytes, const std::vector<PatternByte>& pattern) {
    for (std::size_t i = 0; i < pattern.size(); ++i) {
        if (pattern[i] && *pattern[i] != bytes[i]) return false;
    }
    return true;
}

/// Index of the first byte that does not vary; the pattern's size if every byte does.
std::size_t first_fixed(const std::vector<PatternByte>& pattern) {
    std::size_t index = 0;
    while (index < pattern.size() && !pattern[index]) ++index;
    return index;
}

}  // namespace

bool is_valid_pattern(std::string_view text) {
    const auto pattern = parse_pattern(text);
    return !pattern.empty() && first_fixed(pattern) < pattern.size();
}

std::size_t pattern_length(std::string_view text) {
    return parse_pattern(text).size();
}

std::vector<Address> find_code(const Image& image, std::string_view text) {
    std::vector<Address> found;
    const auto pattern = parse_pattern(text);
    const std::size_t anchor = first_fixed(pattern);
    if (anchor >= pattern.size()) return found;
    const auto anchor_byte = static_cast<int>(*pattern[anchor]);

    for (const auto& section : image.sections()) {
        if (!section.executable || section.bytes.size() < pattern.size()) continue;
        const std::uint8_t* const bytes = section.bytes.data();
        const std::size_t last = section.bytes.size() - pattern.size();
        // Jump from one occurrence of the first fixed byte to the next.
        std::size_t offset = 0;
        while (offset <= last) {
            const void* hit = std::memchr(bytes + offset + anchor, anchor_byte, last - offset + 1);
            if (hit == nullptr) break;
            offset = static_cast<std::size_t>(static_cast<const std::uint8_t*>(hit) - bytes) - anchor;
            if (matches(bytes + offset, pattern)) found.push_back(section.address + offset);
            ++offset;
        }
    }
    return found;
}

std::vector<Address> find_classes(const Image& image, std::string_view name) {
    // The class name is stored as a length-prefixed string…
    std::vector<std::uint8_t> needle{static_cast<std::uint8_t>(name.size())};
    needle.insert(needle.end(), name.begin(), name.end());

    std::vector<Address> found;
    for (const auto& names : image.sections()) {
        auto hit = names.bytes.begin();
        while ((hit = std::search(hit, names.bytes.end(), needle.begin(), needle.end())) != names.bytes.end()) {
            const auto name_address = static_cast<std::uint32_t>(names.address + (hit - names.bytes.begin()));
            ++hit;

            // …and the header of the class's VMT points at it.
            for (const auto& section : image.sections()) {
                for (std::size_t offset = 0; offset + sizeof(name_address) <= section.bytes.size(); offset += 4) {
                    if (std::memcmp(section.bytes.data() + offset, &name_address, sizeof(name_address)) != 0) continue;
                    const Address vmt = section.address + offset + kVmtClassName;
                    const bool is_vmt = image.read_u32(vmt - kVmtSelfPointer) == vmt;
                    if (is_vmt && std::find(found.begin(), found.end(), vmt) == found.end()) found.push_back(vmt);
                }
            }
        }
    }
    return found;
}

std::uint32_t instance_size(const Image& image, Address vmt) {
    return image.read_u32(vmt - kVmtInstanceSize).value_or(0);
}

}  // namespace nosvibebot::game::layout
