#include "game/layout/spec.hpp"

#include <charconv>
#include <cstdint>
#include <stdexcept>
#include <string_view>

#include <nlohmann/json.hpp>

namespace nosvibebot::game::layout {
namespace {

using nlohmann::json;

[[noreturn]] void malformed(const std::string& where, const std::string& what) {
    throw std::runtime_error("layout entry '" + where + "': " + what);
}

/// A number written as a JSON number, or as a decimal or "0x" hex string.
std::uint32_t number(const json& value, const std::string& where) {
    if (value.is_number_unsigned()) {
        const auto n = value.get<std::uint64_t>();
        if (n > UINT32_MAX) malformed(where, "the number does not fit in 32 bits");
        return static_cast<std::uint32_t>(n);
    }
    if (value.is_number_integer()) {
        const auto n = value.get<std::int64_t>();
        if (n < INT32_MIN || n > UINT32_MAX) malformed(where, "the number does not fit in 32 bits");
        return static_cast<std::uint32_t>(n);  // a negative constant keeps its bits
    }
    if (value.is_string()) {
        std::string_view text = value.get_ref<const std::string&>();
        while (!text.empty() && text.front() == ' ') text.remove_prefix(1);
        while (!text.empty() && text.back() == ' ') text.remove_suffix(1);
        bool negative = false;
        if (!text.empty() && text.front() == '-') {
            negative = true;
            text.remove_prefix(1);
        }
        int base = 10;
        if (text.size() > 2 && text[0] == '0' && (text[1] == 'x' || text[1] == 'X')) {
            base = 16;
            text.remove_prefix(2);
        }
        std::uint64_t n = 0;
        const auto [end, error] = std::from_chars(text.data(), text.data() + text.size(), n, base);
        if (error == std::errc{} && end == text.data() + text.size() && !text.empty() && n <= UINT32_MAX) {
            return negative ? static_cast<std::uint32_t>(-static_cast<std::int64_t>(n)) : static_cast<std::uint32_t>(n);
        }
    }
    malformed(where, "expected a number such as 32 or \"0x20\"");
}

std::string text(const json& value, const std::string& where) {
    if (!value.is_string()) malformed(where, "expected a string");
    return value.get<std::string>();
}

/// The object of a section ("globals", ...); empty if the layout has none.
const json& section(const json& layout, const char* name) {
    static const json kEmpty = json::object();
    const auto found = layout.find(name);
    if (found == layout.end() || found->is_null()) return kEmpty;
    if (!found->is_object()) malformed(name, "expected an object");
    return *found;
}

/// Index of `key` among `names`; -1 if it is not there.
template <std::size_t N>
int index_of(const char* const (&names)[N], const std::string& key) {
    for (std::size_t i = 0; i < N; ++i) {
        if (key == names[i]) return static_cast<int>(i);
    }
    return -1;
}

int field_index(const std::string& key) {
    for (std::size_t i = 0; i < std::size(kFields); ++i) {
        if (key == kFields[i].key) return static_cast<int>(i);
    }
    return -1;
}

/// The value of an entry: either an object holding `property`, or the bare value.
const json& property(const json& entry, const char* name) {
    if (!entry.is_object()) return entry;
    const auto found = entry.find(name);
    if (found == entry.end()) {
        static const json kNull;
        return kNull;
    }
    return *found;
}

}  // namespace

Spec parse_spec(const json& layout) {
    if (!layout.is_object()) throw std::runtime_error("the layout is not a JSON object");
    Spec spec;

    for (const auto& [key, entry] : section(layout, "globals").items()) {
        const int i = index_of(kGlobalNames, key);
        if (i < 0) {
            spec.unknown.push_back("globals." + key);
            continue;
        }
        spec.globals[i] = GlobalSignature{text(property(entry, "pattern"), key), number(property(entry, "operand"), key)};
    }
    for (const auto& [key, entry] : section(layout, "functions").items()) {
        const int i = index_of(kFunctionNames, key);
        if (i < 0) {
            spec.unknown.push_back("functions." + key);
            continue;
        }
        spec.functions[i] = FunctionSignature{text(property(entry, "pattern"), key)};
    }
    for (const auto& [key, entry] : section(layout, "classes").items()) {
        const int i = index_of(kClassNames, key);
        if (i < 0) {
            spec.unknown.push_back("classes." + key);
            continue;
        }
        if (!entry.is_object()) malformed(key, "expected an object with a name and a size");
        spec.classes[i] = ClassInfo{text(property(entry, "name"), key), number(property(entry, "size"), key)};
    }
    for (const auto& [key, entry] : section(layout, "fields").items()) {
        const int i = field_index(key);
        if (i < 0) {
            spec.unknown.push_back("fields." + key);
            continue;
        }
        spec.fields[i] = number(property(entry, "offset"), key);
    }
    for (const auto& [key, entry] : section(layout, "constants").items()) {
        const int i = index_of(kConstantNames, key);
        if (i < 0) {
            spec.unknown.push_back("constants." + key);
            continue;
        }
        spec.constants[i] = number(property(entry, "value"), key);
    }
    return spec;
}

Spec parse_spec(std::string_view text) {
    json layout;
    try {
        layout = json::parse(text);
    } catch (const json::exception& error) {
        throw std::runtime_error(std::string("the layout is not valid JSON: ") + error.what());
    }
    return parse_spec(layout);
}

json spec_template() {
    json layout = {{"globals", json::object()},
                   {"functions", json::object()},
                   {"classes", json::object()},
                   {"fields", json::object()},
                   {"constants", json::object()}};
    for (const char* name : kGlobalNames) layout["globals"][name] = {{"pattern", ""}, {"operand", 0}};
    for (const char* name : kFunctionNames) layout["functions"][name] = {{"pattern", ""}};
    for (const char* name : kClassNames) layout["classes"][name] = {{"name", ""}, {"size", "0x0"}};
    for (const auto& field : kFields) layout["fields"][field.key] = {{"offset", "0x0"}};
    for (const char* name : kConstantNames) layout["constants"][name] = {{"value", "0"}};
    return layout;
}

}  // namespace nosvibebot::game::layout
