#include "ipc/pipe_client.hpp"

#include <cstdint>

#include "ipc/protocol.hpp"

namespace nosvibebot::ipc {
namespace {

enum class Direction { kRead, kWrite };

/// Reads or writes exactly `size` bytes, waiting on `event` for each overlapped operation.
bool transfer(Direction direction, HANDLE pipe, HANDLE event, void* buffer, std::uint32_t size) {
    auto* cursor = static_cast<std::uint8_t*>(buffer);
    while (size > 0) {
        OVERLAPPED overlapped{};
        overlapped.hEvent = event;
        const BOOL started = direction == Direction::kRead ? ReadFile(pipe, cursor, size, nullptr, &overlapped)
                                                           : WriteFile(pipe, cursor, size, nullptr, &overlapped);
        if (!started && GetLastError() != ERROR_IO_PENDING) return false;

        DWORD transferred = 0;
        if (!GetOverlappedResult(pipe, &overlapped, &transferred, TRUE) || transferred == 0) return false;
        cursor += transferred;
        size -= transferred;
    }
    return true;
}

UniqueHandle manual_reset_event() {
    return UniqueHandle(CreateEventW(nullptr, TRUE, FALSE, nullptr));
}

}  // namespace

std::unique_ptr<PipeClient> PipeClient::connect() {
    // SECURITY_IDENTIFICATION: the server may learn who we are, but not act as us.
    UniqueHandle pipe(CreateFileW(kPipeName, GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING,
                                  FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, nullptr));
    if (!pipe) return nullptr;

    std::unique_ptr<PipeClient> client(new PipeClient(std::move(pipe)));
    if (!client->read_event_ || !client->write_event_) return nullptr;
    return client;
}

PipeClient::PipeClient(UniqueHandle pipe)
    : pipe_(std::move(pipe)), read_event_(manual_reset_event()), write_event_(manual_reset_event()) {}

std::optional<std::string> PipeClient::read_frame() {
    std::uint32_t size = 0;  // little-endian on the wire, as on every Windows target
    if (!transfer(Direction::kRead, pipe_.get(), read_event_.get(), &size, sizeof(size))) return std::nullopt;
    if (size > kMaxFrameBytes) return std::nullopt;

    std::string payload(size, '\0');
    if (!transfer(Direction::kRead, pipe_.get(), read_event_.get(), payload.data(), size)) return std::nullopt;
    return payload;
}

bool PipeClient::write_frame(std::string_view payload) {
    if (payload.size() > kMaxFrameBytes) return false;

    // Header and body go out as one write so that frames from different threads never interleave.
    const auto size = static_cast<std::uint32_t>(payload.size());
    std::string frame(reinterpret_cast<const char*>(&size), sizeof(size));
    frame.append(payload);

    const std::scoped_lock lock(write_mutex_);
    return transfer(Direction::kWrite, pipe_.get(), write_event_.get(), frame.data(),
                    static_cast<std::uint32_t>(frame.size()));
}

}  // namespace nosvibebot::ipc
