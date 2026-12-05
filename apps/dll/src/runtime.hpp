#pragma once

#include <chrono>
#include <condition_variable>
#include <cstdint>
#include <deque>
#include <mutex>
#include <stop_token>
#include <string>
#include <string_view>

#include <nlohmann/json.hpp>

#include "api/router.hpp"
#include "diag/watchdog.hpp"
#include "game/actions.hpp"
#include "game/client.hpp"
#include "game/packets.hpp"

namespace nosvibebot {

namespace ipc {
class PipeClient;
}

/// The DLL's main loop: keeps a session with the app alive and serves its calls.
class Runtime final {
public:
    Runtime();

    /// Never returns. Reconnects whenever the app goes away, so the DLL survives a
    /// restart of NosVibeBOT.
    [[noreturn]] void run();

private:
    /// A call that waits for its turn on the worker.
    struct Queued {
        std::uint64_t id;
        std::string method;
        nlohmann::json params;
        api::Lane lane;
        std::chrono::steady_clock::time_point received;
    };

    /// One connection, from hello until it drops.
    void serve(ipc::PipeClient& pipe);
    /// Answers a call right away, or queues it for the worker (see api::Lane).
    void handle(ipc::PipeClient& pipe, std::string_view frame);
    /// Carries out the queued calls one at a time, until `stop` is requested.
    void work(ipc::PipeClient& pipe, std::stop_token stop);
    /// Runs a call and sends its response.
    void answer(ipc::PipeClient& pipe, std::uint64_t id, const std::string& method, const nlohmann::json& params);

    game::GameClient game_;
    game::PacketHub packets_{game_};
    game::Actions actions_{game_};
    api::Router router_;

    diag::Watchdog watchdog_;

    std::mutex queue_mutex_;  // guards queue_
    std::condition_variable_any queue_changed_;
    std::deque<Queued> queue_;
};

}  // namespace nosvibebot
