#pragma once

// Checks a layout (spec.hpp) against an actual executable and turns it into addresses.

#include <array>
#include <optional>
#include <string>
#include <vector>

#include "game/layout/image.hpp"
#include "game/layout/layout.hpp"
#include "game/layout/spec.hpp"

namespace nosvibebot::game::layout {

struct Resolution;

/// A layout resolved for one executable: where its globals and classes actually are, and
/// the values of its fields and constants.
class ResolvedLayout final {
public:
    /// Address of a global: a slot to follow with memory::global(), except Global::kMapId
    /// and Global::kClock, which are the address of the value itself.
    Address address(Global global) const { return globals_[static_cast<std::size_t>(global)]; }

    /// Entry point of a routine of the game.
    Address address(Function function) const { return functions_[static_cast<std::size_t>(function)]; }

    /// VMT of a class, to check what an object really is with memory::is_instance().
    Address vmt(Class type) const { return classes_[static_cast<std::size_t>(type)]; }

    /// The offsets and constants, for install() or a ValuesScope.
    const Values& values() const { return values_; }

private:
    friend Resolution resolve(const Image& image, const Spec& spec);

    std::array<Address, kCountOf<Global>> globals_{};
    std::array<Address, kCountOf<Function>> functions_{};
    std::array<Address, kCountOf<Class>> classes_{};
    Values values_;
};

/// The outcome of checking one entry of a layout.
struct Check {
    const char* kind;    // "global", "function", "class", "field", "constant" or "layout"
    std::string name;    // as the layout JSON names it
    bool ok;
    std::string detail;  // where it was found, or what is wrong with it
};

/// The outcome of checking a whole layout against one executable.
struct Resolution {
    std::vector<Check> checks;
    /// Present only if every check passed.
    std::optional<ResolvedLayout> layout;

    /// The failed checks as one line, for error messages.
    std::string problems() const;
};

/// Locates every global, function and class of `spec` in `image` and verifies that each is
/// unambiguous, that no class changed size, that every field fits in its class and that
/// nothing layout.def names is missing from `spec`.
Resolution resolve(const Image& image, const Spec& spec);

}  // namespace nosvibebot::game::layout
