#pragma once

#include <stdexcept>
#include <string>

namespace nosvibebot {

/// Why a call from the app could not be carried out. Mirrors `ErrorCode` in
/// crates/link/src/wire.rs.
enum class ErrorCode {
    kUnknownMethod,      // the method does not exist in this DLL
    kInvalidParams,      // the call's params are missing or of the wrong shape
    kUnavailable,        // the data does not exist right now (e.g. no character in the game)
    kUnsupportedClient,  // this build of the game client does not match the layout
    kLayoutMissing,      // no layout has been loaded yet (see `layout.load`)
    kInternal,
};

constexpr const char* to_string(ErrorCode code) {
    switch (code) {
        case ErrorCode::kUnknownMethod: return "unknown_method";
        case ErrorCode::kInvalidParams: return "invalid_params";
        case ErrorCode::kUnavailable: return "unavailable";
        case ErrorCode::kUnsupportedClient: return "unsupported_client";
        case ErrorCode::kLayoutMissing: return "layout_missing";
        case ErrorCode::kInternal: return "internal";
    }
    return "internal";
}

/// An error that is reported to the app with its code and message.
class Error final : public std::runtime_error {
public:
    Error(ErrorCode code, const std::string& message) : std::runtime_error(message), code_(code) {}

    ErrorCode code() const noexcept { return code_; }

private:
    ErrorCode code_;
};

}  // namespace nosvibebot
