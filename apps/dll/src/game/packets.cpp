#include "game/packets.hpp"

#include <windows.h>

#include <algorithm>
#include <chrono>
#include <cstring>
#include <thread>

#include <MinHook.h>

#include "error.hpp"
#include "game/entities.hpp"
#include "game/game_thread.hpp"
#include "game/layout/layout.hpp"
#include "game/memory.hpp"

#ifndef _M_IX86
#error "The packet hooks are written for the 32-bit game client."
#endif

namespace nosvibebot::game {
namespace {

using layout::Address;
using layout::Function;

/// Longest packet that is captured or injected in full. Real ones stay far below it.
constexpr std::size_t kMaxPacketBytes = 64 * 1024;
/// How many captured packets wait for next_batch() before the oldest are thrown away.
constexpr std::size_t kMaxCaptured = 4096;
/// How long packets are gathered into one batch.
constexpr auto kBatchInterval = std::chrono::milliseconds(100);
/// How long the game gets to start on an injected packet.
constexpr auto kInjectTimeout = std::chrono::seconds(2);

// ---- the hooks -------------------------------------------------------------------------
//
// The hooked routines take their arguments in EAX and EDX (see layout.hpp), which a C++
// function cannot receive. Each detour therefore saves the two registers, asks
// PacketHub::filter about the packet, and then either continues into the original routine
// with the registers restored (EDX now the string filter answered: the packet itself, or
// one with other names) or returns to the game as if the routine had run.

PacketHub* hub = nullptr;          // set once, before the hooks are enabled
void* send_original = nullptr;     // the original routines, callable past the hooks
void* receive_original = nullptr;

const char* __stdcall let_through(const char* text, std::uint32_t direction) noexcept {
    return hub->filter(static_cast<PacketDirection>(direction), text);
}

__declspec(naked) void send_detour() {
    __asm {
        push eax
        push edx
        push 0  // PacketDirection::kSent
        push edx
        call let_through
        pop edx
        cmp eax, 1  // PacketHub::kDropped
        je drop
        mov edx, eax
        pop eax
        jmp dword ptr [send_original]
    drop:
        pop eax
        ret
    }
}

__declspec(naked) void receive_detour() {
    __asm {
        push eax
        push edx
        push 1  // PacketDirection::kReceived
        push edx
        call let_through
        pop edx
        cmp eax, 1  // PacketHub::kDropped
        je drop
        mov edx, eax
        pop eax
        jmp dword ptr [receive_original]
    drop:
        pop eax
        ret
    }
}

void check(MH_STATUS status, const char* what) {
    if (status != MH_OK) {
        throw Error(ErrorCode::kInternal, std::string("cannot ") + what + ": " + MH_StatusToString(status));
    }
}

// ---- calling the game ------------------------------------------------------------------

/// Calls a routine that uses Delphi's `register` convention.
void call_register(Address routine, std::uintptr_t first, std::uintptr_t second = 0, std::uintptr_t third = 0) {
    __asm {
        mov eax, first
        mov edx, second
        mov ecx, third
        call routine
    }
}

/// Calls `routine(self, text)` with `text` as a string of the game's own kind, allocated
/// and released by the game. False if the game raised an exception on the way.
bool call_with_string(const layout::ResolvedLayout& layout, void* routine, Address self, const char* text,
                      std::size_t size) noexcept {
    __try {
        Address string = 0;
        call_register(layout.address(Function::kNewString), reinterpret_cast<std::uintptr_t>(&string),
                      reinterpret_cast<std::uintptr_t>(text), size);
        __try {
            call_register(reinterpret_cast<Address>(routine), self, string);
        } __finally {
            call_register(layout.address(Function::kFreeString), reinterpret_cast<std::uintptr_t>(&string));
        }
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

/// Sets one of the game's string variables to `text`, the way the game does it. False if the
/// game raised an exception on the way.
bool assign_string(const layout::ResolvedLayout& layout, Address variable, const char* text, std::size_t size) noexcept {
    __try {
        call_register(layout.address(Function::kNewString), variable, reinterpret_cast<std::uintptr_t>(text), size);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

// ---- packets ---------------------------------------------------------------------------

/// The text of one of the game's strings: a pointer to the characters, with their count
/// in the four bytes before them; null for the empty string.
std::string_view text_of(const char* string) {
    if (string == nullptr) return {};
    const auto length = *reinterpret_cast<const std::int32_t*>(string - 4);
    if (length <= 0) return {};
    return {string, std::min(static_cast<std::size_t>(length), kMaxPacketBytes)};
}

/// The first word of a packet, which names its kind. The game hands on some packets with the
/// line break that ended them, which is no part of it.
std::string_view header_of(std::string_view text) {
    return text.substr(0, text.find_first_of(" \r\n"));
}

std::int64_t unix_time_ms() {
    using namespace std::chrono;
    return duration_cast<milliseconds>(system_clock::now().time_since_epoch()).count();
}

}  // namespace

PacketHub::PacketHub(GameClient& game) : game_(game) {}

void PacketHub::install() {
    if (installed_) return;
    const auto& layout = game_.layout();
    const auto send = reinterpret_cast<void*>(layout.address(Function::kSendPacket));
    const auto receive = reinterpret_cast<void*>(layout.address(Function::kReceivePacket));

    hub = this;
    const MH_STATUS started = MH_Initialize();
    if (started != MH_ERROR_ALREADY_INITIALIZED) check(started, "prepare the packet hooks");
    try {
        check(MH_CreateHook(send, &send_detour, &send_original), "hook the game's send routine");
        check(MH_CreateHook(receive, &receive_detour, &receive_original), "hook the game's receive routine");
        check(MH_EnableHook(MH_ALL_HOOKS), "enable the packet hooks");
    } catch (...) {
        MH_RemoveHook(send);
        MH_RemoveHook(receive);
        throw;
    }
    installed_ = true;
}

void PacketHub::configure(bool capture, std::vector<PacketRule> blocked) {
    const std::lock_guard lock(mutex_);
    if (capture || !blocked.empty()) install();
    capture_ = capture;
    blocked_ = std::move(blocked);
    if (!capture_) {
        captured_.clear();
        dropped_ = 0;
    }
    update_active();
}

void PacketHub::reset() {
    configure(false, {});
}

void PacketHub::update_active() {
    active_ = capture_ || !blocked_.empty() || names_.enabled();
}

void PacketHub::configure_names(NameSettings settings) {
    {
        const std::lock_guard lock(mutex_);
        if (settings.enabled) install();
        names_.configure(std::move(settings));
        update_active();
    }
    // The characters the game already knows keep the names they came with otherwise. A game
    // that is busy gets them with the next map, whose packets name everyone again.
    game_thread::run(
        [this] {
            try {
                rename_on_map();
            } catch (...) {
                // No layout yet, or no map: the next map names everyone again.
            }
        },
        kInjectTimeout);
}

void PacketHub::rename_on_map() {
    const auto& layout = game_.layout();
    const std::uint32_t field = layout::player::kName.offset();
    for (const Address object : objects_of(layout, EntityType::kPlayer)) {
        const auto id = read_id(object);
        const std::string_view now = text_of(reinterpret_cast<const char*>(memory::pointer(object, layout::player::kName)));
        if (!id || now.empty()) continue;
        std::string name;
        {
            const std::lock_guard lock(mutex_);
            name = names_.shown(*id, names_.real(*id, now));
        }
        if (name == now) continue;
        // An object that went away meanwhile: the next map names everyone again.
        if (!assign_string(layout, object + field, name.data(), name.size())) return;
    }
}

const char* PacketHub::filter(PacketDirection direction, const char* text) noexcept {
    if (!active_) return text;
    try {
        const std::lock_guard lock(mutex_);
        std::string_view packet = text_of(text);
        const bool blocked = is_blocked(direction, packet);
        const char* passed = text;
        // A dropped packet is captured with other names as much as one that passes.
        const auto renamed = direction == PacketDirection::kReceived ? names_.received(packet) : names_.sent(packet);
        std::string_view captured = packet;
        if (renamed && renamed->size() <= kMaxPacketBytes) {
            // What the game reads is captured; of what it sends, what it wrote: the real
            // name a whisper goes to is not for whoever reads the packets.
            if (direction == PacketDirection::kReceived) captured = *renamed;
            if (!blocked) passed = replacement(text, *renamed);
        }
        if (capture_) record(direction, captured, blocked, false);
        return blocked ? kDropped : passed;
    } catch (...) {
        return text;  // out of memory while capturing: the game's traffic comes first
    }
}

const char* PacketHub::replacement(const char* original, std::string_view text) {
    // The game's strings: what it keeps about the string, the reference count (-1 for one
    // that is never freed, as the strings in its code), the length, the characters and a 0.
    std::string& buffer = replacements_[next_replacement_++ % replacements_.size()];
    buffer.assign(16 + text.size() + 1, char{0});
    if (original != nullptr) std::memcpy(buffer.data() + 4, original - 12, 4);
    const std::int32_t never_freed = -1;
    const auto length = static_cast<std::int32_t>(text.size());
    std::memcpy(buffer.data() + 8, &never_freed, 4);
    std::memcpy(buffer.data() + 12, &length, 4);
    std::memcpy(buffer.data() + 16, text.data(), text.size());
    return buffer.data() + 16;
}

bool PacketHub::is_blocked(PacketDirection direction, std::string_view text) const {
    const std::string_view header = header_of(text);
    return std::any_of(blocked_.begin(), blocked_.end(), [&](const PacketRule& rule) {
        return rule.direction == direction && rule.header == header;
    });
}

void PacketHub::record(PacketDirection direction, std::string_view text, bool blocked, bool injected) {
    if (captured_.size() >= kMaxCaptured) {
        captured_.pop_front();
        ++dropped_;
    }
    captured_.push_back({++last_sequence_, unix_time_ms(), direction, std::string(text), blocked, injected});
    captured_changed_.notify_all();
}

std::optional<PacketBatch> PacketHub::next_batch(std::stop_token stop) {
    {
        std::unique_lock lock(mutex_);
        if (!captured_changed_.wait(lock, stop, [&] { return !captured_.empty(); })) return std::nullopt;
    }
    // Packets come in bursts; give the rest of this one a moment to arrive.
    std::this_thread::sleep_for(kBatchInterval);

    const std::lock_guard lock(mutex_);
    PacketBatch batch{{std::make_move_iterator(captured_.begin()), std::make_move_iterator(captured_.end())}, dropped_};
    captured_.clear();
    dropped_ = 0;
    return batch;
}

void PacketHub::inject(PacketDirection direction, std::string_view text) {
    const std::string packet = memory::ansi_from_utf8(text);
    if (packet.empty() || packet.size() > kMaxPacketBytes) {
        throw Error(ErrorCode::kInvalidParams, "a packet must be between 1 and 65536 bytes long");
    }
    if (std::any_of(packet.begin(), packet.end(), [](unsigned char c) { return c < ' '; })) {
        throw Error(ErrorCode::kInvalidParams, "a packet is one line of text, without control characters");
    }

    const auto& layout = game_.layout();
    {
        const std::lock_guard lock(mutex_);
        install();  // so that the original routines can be called past the hooks
    }

    enum class Outcome { kDone, kNoConnection, kFailed } outcome = Outcome::kDone;
    const bool started = game_thread::run(
        [&] {
            const Address network = memory::global(layout.address(layout::Global::kNetwork));
            const bool sending = direction == PacketDirection::kSent;
            const Address self = sending ? network : memory::pointer(network, layout::network::kPacketHandlers);
            if (self == 0) {
                outcome = Outcome::kNoConnection;
                return;
            }
            {
                // Recorded first, so that it precedes whatever the game does in response.
                const std::lock_guard lock(mutex_);
                if (capture_) record(direction, packet, false, true);
            }
            if (!call_with_string(layout, sending ? send_original : receive_original, self, packet.data(),
                                  packet.size())) {
                outcome = Outcome::kFailed;
            }
        },
        kInjectTimeout);

    if (!started) throw Error(ErrorCode::kUnavailable, "the game is busy and did not take the packet");
    if (outcome == Outcome::kNoConnection) {
        throw Error(ErrorCode::kUnavailable, "the game is not connected to a server");
    }
    if (outcome == Outcome::kFailed) throw Error(ErrorCode::kInternal, "the game failed to handle the packet");
}

}  // namespace nosvibebot::game
