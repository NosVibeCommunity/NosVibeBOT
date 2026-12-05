#pragma once

// Notices calls of the app that take long, and records where the threads involved are.
//
// Every call is carried out on one of two threads (see api::Lane): the one that reads the
// pipe, or the worker. Each marks the call it is busy with; a watchdog thread looks at them
// a few times a second. Once a call has run for kStallAfter it reports it, with the call
// stacks of that thread and of the game's thread, again every kReportAgainAfter while it
// lasts, and once more when it is over.

#include <windows.h>

#include <chrono>
#include <cstdint>
#include <functional>
#include <mutex>
#include <stop_token>
#include <string>
#include <string_view>

#include <nlohmann/json.hpp>

namespace nosvibebot::diag {

class Watchdog final {
public:
    enum Thread { kReader, kWorker, kThreadCount };

    /// Receives each report: the `data` of a `stall` event (see ipc/protocol.hpp).
    using Report = std::function<void(const nlohmann::json& data)>;

    /// Marks the calling thread, `thread`, as busy with the call `id` of `method`.
    void begin(Thread thread, std::uint64_t id, std::string_view method);
    /// Marks it as done; reports how long it took if the call was reported as stalled.
    void end(Thread thread);

    /// Watches the calls until `stop` is requested, handing reports to `report` (which is
    /// also what end() uses meanwhile).
    void run(std::stop_token stop, Report report);

private:
    struct Slot {
        bool busy = false;
        std::uint64_t id = 0;
        std::string method;
        DWORD thread_id = 0;
        std::chrono::steady_clock::time_point started;
        std::chrono::steady_clock::time_point next_report;
        int reports = 0;
    };

    std::mutex mutex_;  // guards everything below
    Slot slots_[kThreadCount];
    Report report_;
};

}  // namespace nosvibebot::diag
