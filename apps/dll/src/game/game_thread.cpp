#include "game/game_thread.hpp"

#include <windows.h>

#include <algorithm>
#include <condition_variable>
#include <deque>
#include <memory>
#include <mutex>
#include <string_view>

#include "error.hpp"
#include "game/layout/layout.hpp"

namespace nosvibebot::game::game_thread {
namespace {

/// Marks a window whose messages already pass through window_proc, so that it is never
/// hooked twice (which would make the two hooks call each other forever).
constexpr wchar_t kHookedProperty[] = L"NosVibeBOT.GameThread";

struct Job {
    enum class State { kWaiting, kRunning, kDone, kAbandoned };

    const std::function<void()>& task;  // outlives the job: run() waits for it
    State state = State::kWaiting;
};

// There is one game thread per process, so its state is process-wide. Everything below
// is guarded by `mutex`, except `previous`, which only the game thread reads.
std::mutex mutex;
std::condition_variable changed;
std::deque<std::shared_ptr<Job>> jobs;
HWND window = nullptr;
WNDPROC previous = nullptr;
UINT wake_message = 0;

/// Runs everything that is queued. Called on the game thread.
void run_jobs() {
    for (;;) {
        std::shared_ptr<Job> job;
        {
            const std::lock_guard lock(mutex);
            if (jobs.empty()) return;
            job = std::move(jobs.front());
            jobs.pop_front();
            if (job->state != Job::State::kWaiting) continue;  // its caller gave up
            job->state = Job::State::kRunning;
        }
        job->task();
        {
            const std::lock_guard lock(mutex);
            job->state = Job::State::kDone;
        }
        changed.notify_all();
    }
}

LRESULT CALLBACK window_proc(HWND target, UINT message, WPARAM wparam, LPARAM lparam) {
    if (message == wake_message) {
        run_jobs();
        return 0;
    }
    return CallWindowProcW(previous, target, message, wparam, lparam);
}

BOOL CALLBACK find_main_window(HWND candidate, LPARAM result) {
    DWORD process = 0;
    GetWindowThreadProcessId(candidate, &process);
    wchar_t name[64] = {};
    GetClassNameW(candidate, name, static_cast<int>(std::size(name)));
    if (process != GetCurrentProcessId() || std::wstring_view(name) != layout::kMainWindowClass) return TRUE;
    *reinterpret_cast<HWND*>(result) = candidate;
    return FALSE;
}

/// Makes sure the game's current main window hands our wake message to window_proc.
/// The game can recreate its window, so this is checked before every use.
void attach() {
    if (wake_message == 0) wake_message = RegisterWindowMessageW(L"NosVibeBOT.GameThread.Wake");
    if (wake_message == 0) throw Error(ErrorCode::kInternal, "cannot register a window message");

    if (window != nullptr && IsWindow(window) && GetPropW(window, kHookedProperty) != nullptr) return;

    HWND found = nullptr;
    EnumWindows(find_main_window, reinterpret_cast<LPARAM>(&found));
    if (found == nullptr) throw Error(ErrorCode::kUnavailable, "the game has no main window yet");

    if (GetPropW(found, kHookedProperty) == nullptr) {
        const auto original = reinterpret_cast<WNDPROC>(GetWindowLongPtrW(found, GWLP_WNDPROC));
        if (original == nullptr) throw Error(ErrorCode::kInternal, "cannot read the game's window procedure");
        // Set before the swap: window_proc may be entered the moment the swap is done.
        previous = original;
        SetLastError(ERROR_SUCCESS);
        if (SetWindowLongPtrW(found, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(&window_proc)) == 0 &&
            GetLastError() != ERROR_SUCCESS) {
            throw Error(ErrorCode::kInternal, "cannot hook into the game's window");
        }
        SetPropW(found, kHookedProperty, reinterpret_cast<HANDLE>(1));
    }
    window = found;
}

}  // namespace

bool run(const std::function<void()>& task, std::chrono::milliseconds timeout) {
    const auto job = std::make_shared<Job>(task);

    std::unique_lock lock(mutex);
    attach();
    jobs.push_back(job);
    if (!PostMessageW(window, wake_message, 0, 0)) {
        jobs.pop_back();
        throw Error(ErrorCode::kUnavailable, "cannot reach the game's window");
    }

    if (!changed.wait_for(lock, timeout, [&] { return job->state != Job::State::kWaiting; })) {
        job->state = Job::State::kAbandoned;
        jobs.erase(std::remove(jobs.begin(), jobs.end(), job), jobs.end());
        return false;
    }
    // Once started it runs to the end, and refers to the caller's task while it does.
    changed.wait(lock, [&] { return job->state == Job::State::kDone; });
    return true;
}

unsigned long thread_id() {
    HWND found = nullptr;
    EnumWindows(find_main_window, reinterpret_cast<LPARAM>(&found));
    return found == nullptr ? 0 : GetWindowThreadProcessId(found, nullptr);
}

}  // namespace nosvibebot::game::game_thread
