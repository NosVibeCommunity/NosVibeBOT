#pragma once

#include <atomic>
#include <cstddef>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

#include <nlohmann/json_fwd.hpp>

#include "game/layout/resolver.hpp"

namespace nosvibebot::game {

/// The game client this DLL is loaded into.
///
/// Entry point of the game layer: entities such as the player and the map are read through
/// the layout it resolves. layout() may be called from any thread, also while load() runs;
/// load() calls are carried out one at a time.
class GameClient final {
public:
    /// What load() did.
    struct LoadOutcome {
        /// The layout in use was already this one, or a working one that is kept (see load()).
        bool unchanged = false;
        /// Why a different layout was not taken; empty if it was.
        std::string note;
        /// The checks of the layout that was resolved; empty if nothing was resolved.
        std::vector<layout::Check> checks;
    };

    /// Where this executable keeps what layout.def describes. Throws Error(kLayoutMissing)
    /// until a layout is loaded, and Error(kUnsupportedClient), listing every failed check,
    /// if the last one loaded does not match this build.
    const layout::ResolvedLayout& layout() const;

    /// Validates `layout` (a layout JSON, see layout/spec.hpp) against this executable and
    /// uses it from now on. Throws Error(kInvalidParams) for a malformed layout and
    /// Error(kUnsupportedClient) if it does not match this build.
    ///
    /// Once a layout works it stays: the hooks and the reads of other threads rely on it.
    /// Loading another one then only reports that it was not taken (restarting the game
    /// client switches to it).
    LoadOutcome load(const nlohmann::json& layout);

private:
    /// The layout in use, published once it works and never changed or freed after that.
    std::atomic<const layout::ResolvedLayout*> layout_{nullptr};
    std::unique_ptr<const layout::ResolvedLayout> owned_;  // what layout_ points to

    std::mutex loading_;               // held by load() throughout; guards loaded_hash_ and owned_
    std::size_t loaded_hash_ = 0;      // of the JSON of the layout in use, or that last failed

    mutable std::mutex reason_mutex_;  // held briefly; never while resolving
    std::string unsupported_reason_;  // set while the last layout loaded failed its checks
};

}  // namespace nosvibebot::game
