#pragma once

#include <functional>
#include <map>
#include <string>
#include <string_view>

#include <nlohmann/json.hpp>

namespace nosvibebot::api {

/// Where a method runs (see Runtime::handle). Calls are answered one at a time per lane, so
/// a method that may wait must not hold up the ones that never do.
enum class Lane {
    /// Answered right away on the thread that reads the pipe: reads of the game's memory,
    /// which never wait for anything.
    kInline,
    /// Waits for the game's thread (up to a couple of seconds when the game is busy). Runs
    /// on the worker, after the calls queued before it; given up if it waited too long there.
    kGameThread,
    /// Takes long but must not be given up (loading a layout scans the whole executable).
    /// Runs on the worker too, so that the game-thread calls that need it come after it.
    kLong,
};

/// Maps method names (`"<group>.<name>"`) to the code that carries them out.
class Router final {
public:
    /// Takes the call's params, returns its result. Throws nosvibebot::Error to report a failure.
    using Handler = std::function<nlohmann::json(const nlohmann::json& params)>;

    void add(std::string method, Handler handler, Lane lane = Lane::kInline);

    /// The lane of a method; kInline for one that does not exist (it fails right away).
    Lane lane(std::string_view method) const;

    /// Runs a method. Throws Error(kUnknownMethod) if it was never added.
    nlohmann::json call(std::string_view method, const nlohmann::json& params) const;

private:
    struct Entry {
        Handler handler;
        Lane lane;
    };
    std::map<std::string, Entry, std::less<>> handlers_;
};

}  // namespace nosvibebot::api
