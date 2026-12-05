#include "game/layout/resolver.hpp"

#include <cstdio>
#include <optional>
#include <sstream>

#include "game/layout/scanner.hpp"

namespace nosvibebot::game::layout {
namespace {

constexpr const char* kMissing = "missing from the layout";

std::string hex(std::uint64_t value) {
    char text[24];
    std::snprintf(text, sizeof(text), "0x%llx", static_cast<unsigned long long>(value));
    return text;
}

std::string occurrences(std::size_t count) {
    return count == 0 ? "not found" : "found " + std::to_string(count) + " times, expected exactly one";
}

/// Where a routine whose pattern no longer matches starts with a hook: a `jmp rel32` over its
/// first instructions (which may leave a few more bytes overwritten), the rest unchanged.
std::optional<Address> find_hooked(const Image& image, const std::string& pattern) {
    constexpr std::size_t kPatched = 8;  // the jump plus whatever was cut mid-instruction
    std::istringstream tokens(pattern);
    std::string token;
    std::string hooked;
    std::size_t index = 0;
    std::size_t fixed = 0;
    while (tokens >> token) {
        if (index == 0) {
            token = "E9";
        } else if (index < kPatched) {
            token = "??";
        } else if (token != "??") {
            ++fixed;
        }
        hooked += (index++ == 0 ? "" : " ") + token;
    }
    if (fixed < 8) return std::nullopt;  // too little left to be sure it is the same routine
    const auto matches = find_code(image, hooked);
    if (matches.size() != 1) return std::nullopt;
    return matches.front();
}

/// Locates one global; returns its address, or 0 after recording why not.
Address resolve_global(const Image& image, const char* name, const std::optional<GlobalSignature>& signature,
                       std::vector<Check>& checks) {
    if (!signature) {
        checks.push_back({"global", name, false, kMissing});
        return 0;
    }
    if (!is_valid_pattern(signature->pattern)) {
        checks.push_back({"global", name, false, "the pattern is malformed: hex bytes and ?? separated by spaces"});
        return 0;
    }
    if (signature->operand + 4 > pattern_length(signature->pattern)) {
        checks.push_back({"global", name, false, "the operand lies beyond the end of the pattern"});
        return 0;
    }
    const auto matches = find_code(image, signature->pattern);
    if (matches.size() != 1) {
        checks.push_back({"global", name, false, occurrences(matches.size())});
        return 0;
    }
    const auto address = image.read_u32(matches.front() + signature->operand);
    if (!address || !image.contains(*address)) {
        checks.push_back({"global", name, false,
                          "matched at " + hex(matches.front()) + " but its operand does not point into the executable"});
        return 0;
    }
    checks.push_back({"global", name, true, hex(*address) + " (code at " + hex(matches.front()) + ")"});
    return *address;
}

/// Locates one routine; returns its entry point, or 0 after recording why not.
Address resolve_function(const Image& image, const char* name, const std::optional<FunctionSignature>& signature,
                         std::vector<Check>& checks) {
    if (!signature) {
        checks.push_back({"function", name, false, kMissing});
        return 0;
    }
    if (!is_valid_pattern(signature->pattern)) {
        checks.push_back({"function", name, false, "the pattern is malformed: hex bytes and ?? separated by spaces"});
        return 0;
    }
    const auto matches = find_code(image, signature->pattern);
    if (matches.empty()) {
        // Client mods often hook the same routines. Our own hook then goes in front of theirs:
        // MinHook carries their jump into its trampoline, so calling the original still runs
        // the mod and, through it, the game's routine. (Another copy of the NosVibeBOT DLL is
        // refused before injection, so this is someone else's hook.)
        if (const auto hooked = find_hooked(image, signature->pattern)) {
            const auto target = image.read_u32(*hooked + 1);
            const auto destination = target ? hex(static_cast<std::uint32_t>(*hooked + 5 + *target)) : "?";
            checks.push_back({"function", name, true,
                              hex(*hooked) + " (already hooked by another module, jumping to " + destination +
                                  "; hooked over it)"});
            return *hooked;
        }
    }
    if (matches.size() != 1) {
        checks.push_back({"function", name, false, occurrences(matches.size())});
        return 0;
    }
    checks.push_back({"function", name, true, hex(matches.front())});
    return matches.front();
}

/// Locates one class; returns its VMT, or 0 after recording why not.
Address resolve_class(const Image& image, const char* name, const std::optional<ClassInfo>& type,
                      std::vector<Check>& checks) {
    if (!type) {
        checks.push_back({"class", name, false, kMissing});
        return 0;
    }
    const auto vmts = find_classes(image, type->name);
    if (vmts.size() != 1) {
        checks.push_back({"class", name, false, type->name + " " + occurrences(vmts.size())});
        return 0;
    }
    const auto size = instance_size(image, vmts.front());
    if (size != type->instance_size) {
        checks.push_back({"class", name, false,
                          type->name + ": instance size is " + hex(size) + ", expected " + hex(type->instance_size) +
                              ": the class changed, re-verify its field offsets"});
        return 0;
    }
    checks.push_back({"class", name, true, type->name + ", vmt " + hex(vmts.front()) + ", size " + hex(size)});
    return vmts.front();
}

/// Checks one field; false after recording why it is wrong.
bool check_field(const Spec& spec, std::size_t index, std::uint32_t extent, std::vector<Check>& checks) {
    const FieldInfo& field = kFields[index];
    const auto& offset = spec.fields[index];
    if (!offset) {
        checks.push_back({"field", field.key, false, kMissing});
        return false;
    }
    if (field.owner == Class::kUntracked) {
        checks.push_back({"field", field.key, true, hex(*offset)});
        return true;
    }
    const auto& owner = spec.classes[static_cast<std::size_t>(field.owner)];
    if (!owner) {
        checks.push_back({"field", field.key, false, hex(*offset) + ", but its class is missing from the layout"});
        return false;
    }
    if (std::uint64_t{*offset} + extent > owner->instance_size) {
        checks.push_back({"field", field.key, false,
                          hex(*offset) + " (" + std::to_string(extent) + " bytes) lies outside " + owner->name +
                              " (size " + hex(owner->instance_size) + ")"});
        return false;
    }
    checks.push_back({"field", field.key, true, hex(*offset) + " in " + owner->name});
    return true;
}

}  // namespace

Resolution resolve(const Image& image, const Spec& spec) {
    Resolution resolution;
    ResolvedLayout layout;
    auto& checks = resolution.checks;
    bool ok = true;

    for (std::size_t i = 0; i < kCountOf<Global>; ++i) {
        layout.globals_[i] = resolve_global(image, kGlobalNames[i], spec.globals[i], checks);
        ok = ok && layout.globals_[i] != 0;
    }
    for (std::size_t i = 0; i < kCountOf<Function>; ++i) {
        layout.functions_[i] = resolve_function(image, kFunctionNames[i], spec.functions[i], checks);
        ok = ok && layout.functions_[i] != 0;
    }
    for (std::size_t i = 0; i < kCountOf<Class>; ++i) {
        layout.classes_[i] = resolve_class(image, kClassNames[i], spec.classes[i], checks);
        ok = ok && layout.classes_[i] != 0;
    }

    // The character selection's slots are one block of records whose size is a constant.
    const auto slot_size = spec.constants[static_cast<std::size_t>(ConstantId::character_select_kSlotSize)];
    for (std::size_t i = 0; i < kCountOf<FieldId>; ++i) {
        std::uint32_t extent = kFields[i].size;
        if (static_cast<FieldId>(i) == FieldId::character_select_kSlots && slot_size) {
            extent = character_select::kSlotCount * *slot_size;
        }
        ok = check_field(spec, i, extent, checks) && ok;
        layout.values_.fields[i] = spec.fields[i].value_or(0);
    }
    for (std::size_t i = 0; i < kCountOf<ConstantId>; ++i) {
        const auto& value = spec.constants[i];
        checks.push_back({"constant", kConstantNames[i], value.has_value(),
                          value ? std::to_string(*value) + " (" + hex(*value) + ")" : kMissing});
        ok = ok && value.has_value();
        layout.values_.constants[i] = value.value_or(0);
    }
    for (const auto& key : spec.unknown) {
        // A newer layout may name entries this DLL does not use; that is no reason to refuse it.
        checks.push_back({"layout", key, true, "not used by this version of NosVibeBOT"});
    }

    if (ok) resolution.layout = layout;
    return resolution;
}

std::string Resolution::problems() const {
    std::string text;
    for (const auto& check : checks) {
        if (check.ok) continue;
        if (!text.empty()) text += "; ";
        text += std::string(check.kind) + " '" + check.name + "' " + check.detail;
    }
    return text;
}

}  // namespace nosvibebot::game::layout
