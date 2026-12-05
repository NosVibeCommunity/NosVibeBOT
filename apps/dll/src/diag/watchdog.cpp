#include "diag/watchdog.hpp"

#include <windows.h>

#include <dbghelp.h>

#include <algorithm>
#include <cstdio>
#include <cstring>
#include <optional>
#include <thread>
#include <vector>

#include "diag/log.hpp"
#include "game/game_thread.hpp"

namespace nosvibebot::diag {
namespace {

using Clock = std::chrono::steady_clock;
using nlohmann::json;

constexpr auto kStallAfter = std::chrono::seconds(3);
constexpr auto kReportAgainAfter = std::chrono::seconds(15);
constexpr auto kLookEvery = std::chrono::milliseconds(250);
/// How much of a thread's stack is looked through for return addresses.
constexpr std::size_t kStackWords = 16 * 1024;
constexpr std::size_t kMaxFrames = 24;

const char* name_of(Watchdog::Thread thread) {
    return thread == Watchdog::kReader ? "reader" : "worker";
}

bool readable(const void* address, void* target, std::size_t size) {
    SIZE_T copied = 0;
    return ReadProcessMemory(GetCurrentProcess(), address, target, size, &copied) && copied == size;
}

/// True if `address` lies in executable code of a loaded module.
bool is_code(std::uintptr_t address) {
    MEMORY_BASIC_INFORMATION info{};
    if (VirtualQuery(reinterpret_cast<const void*>(address), &info, sizeof(info)) != sizeof(info)) return false;
    constexpr DWORD kExecutable = PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
    return info.State == MEM_COMMIT && info.Type == MEM_IMAGE && (info.Protect & kExecutable) != 0;
}

/// True if the bytes before `address` are a call instruction, so that it is a return address.
bool follows_call(std::uintptr_t address) {
    if (address < 7 || !is_code(address - 7)) return false;
    std::uint8_t b[7] = {};
    if (!readable(reinterpret_cast<const void*>(address - 7), b, sizeof(b))) return false;
    const auto is_call_modrm = [](std::uint8_t modrm) { return (modrm & 0x38) == 0x10; };  // FF /2
    return b[2] == 0xE8                                           // call rel32
           || (b[1] == 0xFF && is_call_modrm(b[2]))               // call [disp32] / [reg+disp32]
           || (b[0] == 0xFF && is_call_modrm(b[1]))               // same with a SIB byte
           || (b[4] == 0xFF && is_call_modrm(b[5]))               // call [reg+disp8]
           || (b[3] == 0xFF && is_call_modrm(b[4]))               // same with a SIB byte
           || (b[5] == 0xFF && is_call_modrm(b[6]));              // call reg / [reg]
}

/// Where a thread is: the instruction it runs, and the return addresses on its stack.
struct Stack {
    std::uintptr_t pc = 0;
    std::vector<std::uintptr_t> returns;
};

/// Stops `thread_id` for a moment and copies its registers and stack. Nothing is allocated
/// while it is stopped: it might hold the heap's lock.
std::optional<Stack> capture(DWORD thread_id, std::vector<std::uintptr_t>& buffer) {
    if (thread_id == 0 || thread_id == GetCurrentThreadId()) return std::nullopt;
    const HANDLE thread = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, FALSE,
                                     thread_id);
    if (thread == nullptr) return std::nullopt;

    CONTEXT context{};
    context.ContextFlags = CONTEXT_CONTROL | CONTEXT_INTEGER;
    std::size_t words = 0;
    bool ok = false;
    if (SuspendThread(thread) != static_cast<DWORD>(-1)) {
        if (GetThreadContext(thread, &context)) {
#ifdef _M_IX86
            const std::uintptr_t sp = context.Esp;
#else
            const std::uintptr_t sp = context.Rsp;
#endif
            MEMORY_BASIC_INFORMATION info{};
            if (VirtualQuery(reinterpret_cast<const void*>(sp), &info, sizeof(info)) == sizeof(info)) {
                const std::uintptr_t end = reinterpret_cast<std::uintptr_t>(info.BaseAddress) + info.RegionSize;
                words = std::min(buffer.size(), (end - sp) / sizeof(std::uintptr_t));
                SIZE_T copied = 0;
                if (!ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<const void*>(sp), buffer.data(),
                                       words * sizeof(std::uintptr_t), &copied)) {
                    words = copied / sizeof(std::uintptr_t);
                }
            }
            ok = true;
        }
        ResumeThread(thread);
    }
    CloseHandle(thread);
    if (!ok) return std::nullopt;

    Stack stack;
#ifdef _M_IX86
    stack.pc = context.Eip;
#else
    stack.pc = context.Rip;
#endif
    for (std::size_t i = 0; i < words && stack.returns.size() < kMaxFrames; ++i) {
        if (follows_call(buffer[i])) stack.returns.push_back(buffer[i]);
    }
    return stack;
}

/// `module!symbol+0x12 (file.cpp:34)`, or `module+0x1234` without symbols.
std::string describe(std::uintptr_t address) {
    HMODULE module = nullptr;
    std::string module_name = "?";
    if (GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                           reinterpret_cast<LPCSTR>(address), &module)) {
        char path[MAX_PATH] = {};
        GetModuleFileNameA(module, path, MAX_PATH);
        module_name = path;
        if (const auto slash = module_name.find_last_of("\\/"); slash != std::string::npos) {
            module_name.erase(0, slash + 1);
        }
    }

    char text[512];
    alignas(SYMBOL_INFO) char storage[sizeof(SYMBOL_INFO) + 256] = {};
    auto* symbol = reinterpret_cast<SYMBOL_INFO*>(storage);
    symbol->SizeOfStruct = sizeof(SYMBOL_INFO);
    symbol->MaxNameLen = 255;
    DWORD64 displacement = 0;
    if (SymFromAddr(GetCurrentProcess(), address, &displacement, symbol)) {
        std::snprintf(text, sizeof(text), "%s!%s+0x%llx", module_name.c_str(), symbol->Name,
                      static_cast<unsigned long long>(displacement));
        IMAGEHLP_LINE64 line{};
        line.SizeOfStruct = sizeof(line);
        DWORD line_displacement = 0;
        if (SymGetLineFromAddr64(GetCurrentProcess(), address, &line_displacement, &line) && line.FileName) {
            std::string file = line.FileName;
            if (const auto slash = file.find_last_of("\\/"); slash != std::string::npos) file.erase(0, slash + 1);
            const auto length = std::strlen(text);
            std::snprintf(text + length, sizeof(text) - length, " (%s:%lu)", file.c_str(), line.LineNumber);
        }
    } else {
        const auto base = reinterpret_cast<std::uintptr_t>(module);
        std::snprintf(text, sizeof(text), "%s+0x%llx", module_name.c_str(),
                      static_cast<unsigned long long>(module ? address - base : address));
    }
    return text;
}

json describe(const Stack& stack) {
    json frames = json::array({describe(stack.pc)});
    for (const auto address : stack.returns) frames.push_back(describe(address));
    return frames;
}

void start_symbols() {
    SymSetOptions(SYMOPT_DEFERRED_LOADS | SYMOPT_UNDNAME | SYMOPT_LOAD_LINES | SYMOPT_FAIL_CRITICAL_ERRORS |
                  SYMOPT_NO_PROMPTS);
    // No symbol server: only what sits next to the modules or where they were built.
    SymInitialize(GetCurrentProcess(), nullptr, TRUE);
}

std::int64_t ms_between(Clock::time_point from, Clock::time_point to) {
    return std::chrono::duration_cast<std::chrono::milliseconds>(to - from).count();
}

}  // namespace

void Watchdog::begin(Thread thread, std::uint64_t id, std::string_view method) {
    const auto now = Clock::now();
    const std::lock_guard lock(mutex_);
    Slot& slot = slots_[thread];
    slot.busy = true;
    slot.id = id;
    slot.method.assign(method);
    slot.thread_id = GetCurrentThreadId();
    slot.started = now;
    slot.next_report = now + kStallAfter;
    slot.reports = 0;
}

void Watchdog::end(Thread thread) {
    json data;
    Report report;
    {
        const std::lock_guard lock(mutex_);
        Slot& slot = slots_[thread];
        slot.busy = false;
        if (slot.reports == 0) return;
        data = {{"thread", name_of(thread)},
                {"method", slot.method},
                {"id", slot.id},
                {"elapsedMs", ms_between(slot.started, Clock::now())},
                {"finished", true}};
        report = report_;
    }
    log("call " + data["method"].get<std::string>() + " #" + std::to_string(data["id"].get<std::uint64_t>()) + " finished after " +
        std::to_string(data["elapsedMs"].get<std::int64_t>()) + " ms");
    if (report) report(data);
}

void Watchdog::run(std::stop_token stop, Report report) {
    static const bool symbols = (start_symbols(), true);
    (void)symbols;
    {
        const std::lock_guard lock(mutex_);
        report_ = report;
    }
    std::vector<std::uintptr_t> buffer(kStackWords);

    while (!stop.stop_requested()) {
        std::this_thread::sleep_for(kLookEvery);
        for (int index = 0; index < kThreadCount; ++index) {
            const auto thread = static_cast<Thread>(index);
            std::string method;
            std::uint64_t id = 0;
            DWORD thread_id = 0;
            Clock::time_point started;
            {
                const std::lock_guard lock(mutex_);
                Slot& slot = slots_[index];
                const auto now = Clock::now();
                if (!slot.busy || now < slot.next_report) continue;
                slot.next_report = now + kReportAgainAfter;
                ++slot.reports;
                method = slot.method;
                id = slot.id;
                thread_id = slot.thread_id;
                started = slot.started;
            }

            json threads = json::array();
            if (const auto stack = capture(thread_id, buffer)) {
                threads.push_back({{"name", name_of(thread)}, {"frames", describe(*stack)}});
            }
            const DWORD game = game::game_thread::thread_id();
            if (game != 0 && game != thread_id) {
                if (const auto stack = capture(game, buffer)) {
                    threads.push_back({{"name", "game"}, {"frames", describe(*stack)}});
                }
            }
            const json data = {{"thread", name_of(thread)},
                               {"method", method},
                               {"id", id},
                               {"elapsedMs", ms_between(started, Clock::now())},
                               {"finished", false},
                               {"threads", threads}};
            // The log first: if the pipe is what is stuck, the report below never gets through.
            log("call " + method + " #" + std::to_string(id) + " still running on the " + name_of(thread) +
                " thread: " + data.dump(2));
            report(data);
        }
    }

    const std::lock_guard lock(mutex_);
    report_ = nullptr;
}

}  // namespace nosvibebot::diag
