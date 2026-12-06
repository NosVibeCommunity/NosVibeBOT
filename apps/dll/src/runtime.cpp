#include "runtime.hpp"

#include <windows.h>

#include <cstdint>
#include <exception>
#include <stop_token>
#include <string>
#include <thread>

#include <nlohmann/json.hpp>

#include "api/api.hpp"
#include "api/json.hpp"
#include "diag/log.hpp"
#include "error.hpp"
#include "ipc/pipe_client.hpp"
#include "ipc/protocol.hpp"

namespace nosvibebot {
namespace {

using nlohmann::json;

constexpr DWORD kReconnectDelayMs = 1000;
/// A game-thread call that waited this long for the worker is answered with an error
/// instead of being carried out: the app gives up on a call after 5 seconds
/// (REQUEST_TIMEOUT in crates/link/src/session.rs), and an action it no longer
/// waits for must not happen late.
constexpr auto kMaxQueueWait = std::chrono::seconds(4);

json error_json(ErrorCode code, const char* message) {
    return {{"code", to_string(code)}, {"message", message}};
}

json packets_event(const game::PacketBatch& batch) {
    json packets = json::array();
    for (const auto& packet : batch.packets) packets.push_back(api::to_json(packet));
    return {{"type", "event"}, {"event", "packets"}, {"data", {{"packets", std::move(packets)}, {"dropped", batch.dropped}}}};
}

/// Undoes whatever an app asked of the packets once its connection is gone: a game
/// without an app must behave like a game without NosVibeBOT.
struct PacketsReset {
    game::PacketHub& packets;
    ~PacketsReset() { packets.reset(); }
};

}  // namespace

Runtime::Runtime() {
    api::register_client_api(router_);
    api::register_layout_api(router_, game_);
    api::register_player_api(router_, game_);
    api::register_map_api(router_, game_);
    api::register_entities_api(router_, game_);
    api::register_inventory_api(router_, game_);
    api::register_skills_api(router_, game_);
    api::register_actions_api(router_, actions_);
    api::register_companions_api(router_, game_);
    api::register_login_api(router_, game_);
    api::register_friends_api(router_, game_);
    api::register_packets_api(router_, packets_);
    api::register_minigame_api(router_, game_);
}

void Runtime::run() {
    for (;;) {
        if (const auto pipe = ipc::PipeClient::connect()) {
            serve(*pipe);
        }
        Sleep(kReconnectDelayMs);
    }
}

void Runtime::serve(ipc::PipeClient& pipe) {
    const json hello = {{"type", "hello"},
                        {"protocol", ipc::kProtocolVersion},
                        {"version", NOSVIBEBOT_DLL_VERSION},
                        {"log", diag::log_path()}};
    if (!pipe.write_frame(hello.dump())) return;
    diag::log("connected to NosVibeBOT");

    // Captured packets are sent by a thread of their own, for as long as this connection
    // lives. Declared in this order so that the threads end before the reset happens.
    const PacketsReset reset{packets_};
    const std::jthread events([&](std::stop_token stop) {
        while (const auto batch = packets_.next_batch(stop)) {
            if (!pipe.write_frame(packets_event(*batch).dump())) return;
        }
    });
    // Calls that wait for the game's thread, so that they never hold up the ones that don't.
    const std::jthread worker([&](std::stop_token stop) { work(pipe, stop); });
    // Reports calls that take long, with where they are stuck.
    const std::jthread watchdog([&](std::stop_token stop) {
        watchdog_.run(stop, [&](const json& data) {
            pipe.write_frame(json{{"type", "event"}, {"event", "stall"}, {"data", data}}.dump());
        });
    });

    while (const auto frame = pipe.read_frame()) {
        try {
            handle(pipe, *frame);
        } catch (const std::exception& error) {
            // A frame we cannot make sense of means the two sides disagree on the protocol;
            // drop the connection and start over rather than guess.
            diag::log("dropping the connection: " + std::string(error.what()));
            return;
        }
    }
    diag::log("the connection to NosVibeBOT ended");
}

void Runtime::handle(ipc::PipeClient& pipe, std::string_view frame) {
    const json message = json::parse(frame);
    if (message.at("type") != "request") return;  // nothing else is defined yet

    const auto id = message.at("id").get<std::uint64_t>();
    auto method = message.at("method").get<std::string>();
    auto params = message.value("params", json());
    const api::Lane lane = router_.lane(method);
    if (lane == api::Lane::kInline) {
        watchdog_.begin(diag::Watchdog::kReader, id, method);
        answer(pipe, id, method, params);
        watchdog_.end(diag::Watchdog::kReader);
        return;
    }
    {
        const std::lock_guard lock(queue_mutex_);
        queue_.push_back({id, std::move(method), std::move(params), lane, std::chrono::steady_clock::now()});
    }
    queue_changed_.notify_one();
}

void Runtime::work(ipc::PipeClient& pipe, std::stop_token stop) {
    for (;;) {
        Queued call{};
        {
            std::unique_lock lock(queue_mutex_);
            queue_changed_.wait(lock, stop, [&] { return !queue_.empty(); });
            if (stop.stop_requested()) {
                queue_.clear();  // the connection is gone; nobody waits for these anymore
                return;
            }
            call = std::move(queue_.front());
            queue_.pop_front();
        }
        const auto waited = std::chrono::steady_clock::now() - call.received;
        if (call.lane == api::Lane::kGameThread && waited > kMaxQueueWait) {
            diag::log("gave up " + call.method + " #" + std::to_string(call.id) + ": it waited " +
                      std::to_string(std::chrono::duration_cast<std::chrono::milliseconds>(waited).count()) +
                      " ms for the worker");
            const json response = {
                {"type", "response"},
                {"id", call.id},
                {"error", error_json(ErrorCode::kUnavailable, "the game is busy; the call waited too long to be carried out")}};
            pipe.write_frame(response.dump());
            continue;
        }
        watchdog_.begin(diag::Watchdog::kWorker, call.id, call.method);
        answer(pipe, call.id, call.method, call.params);
        watchdog_.end(diag::Watchdog::kWorker);
    }
}

void Runtime::answer(ipc::PipeClient& pipe, std::uint64_t id, const std::string& method, const json& params) {
    json response = {{"type", "response"}, {"id", id}};
    try {
        response["result"] = router_.call(method, params);
    } catch (const Error& error) {
        response["error"] = error_json(error.code(), error.what());
    } catch (const std::exception& error) {
        response["error"] = error_json(ErrorCode::kInternal, error.what());
    }
    pipe.write_frame(response.dump());
}

}  // namespace nosvibebot
