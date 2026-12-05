#include "game/client.hpp"

#include <functional>
#include <stdexcept>

#include <nlohmann/json.hpp>

#include "error.hpp"

namespace nosvibebot::game {

const layout::ResolvedLayout& GameClient::layout() const {
    if (const auto* layout = layout_.load(std::memory_order_acquire)) return *layout;
    const std::lock_guard lock(reason_mutex_);
    if (!unsupported_reason_.empty()) throw Error(ErrorCode::kUnsupportedClient, unsupported_reason_);
    throw Error(ErrorCode::kLayoutMissing, "no layout has been loaded for this game client yet");
}

GameClient::LoadOutcome GameClient::load(const nlohmann::json& json) {
    const std::size_t hash = std::hash<std::string>{}(json.dump());
    const std::lock_guard loading(loading_);
    if (owned_) {
        if (hash == loaded_hash_) return {.unchanged = true};
        return {.unchanged = true,
                .note = "this client already runs with another layout; restart the game client to use the new one"};
    }

    layout::Spec spec;
    try {
        spec = layout::parse_spec(json);
    } catch (const std::exception& error) {
        throw Error(ErrorCode::kInvalidParams, error.what());
    }

    auto resolution = layout::resolve(layout::Image::of_current_process(), spec);
    loaded_hash_ = hash;
    if (!resolution.layout) {
        const auto reason = "this game client build does not match the layout: " + resolution.problems();
        const std::lock_guard lock(reason_mutex_);
        unsupported_reason_ = reason;
        throw Error(ErrorCode::kUnsupportedClient, reason);
    }

    {
        const std::lock_guard lock(reason_mutex_);
        unsupported_reason_.clear();
    }
    owned_ = std::make_unique<const layout::ResolvedLayout>(*resolution.layout);
    // Never freed: other threads may read the values at any time from now on.
    layout::install(&owned_->values());
    layout_.store(owned_.get(), std::memory_order_release);
    return {.checks = std::move(resolution.checks)};
}

}  // namespace nosvibebot::game
