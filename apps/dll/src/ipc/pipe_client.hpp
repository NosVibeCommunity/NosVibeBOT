#pragma once

#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>

#include "util/unique_handle.hpp"

namespace nosvibebot::ipc {

/// The DLL's end of the pipe to the app, exchanging whole frames.
///
/// One thread reads; any thread may write, also while a read is blocked — the pipe is
/// opened for overlapped I/O precisely so that the two never wait on each other.
class PipeClient final {
public:
    /// Connects to the app. Null if it is not running (or momentarily busy).
    static std::unique_ptr<PipeClient> connect();

    /// Blocks until the next frame arrives. Empty once the connection is gone.
    std::optional<std::string> read_frame();

    /// Sends one frame. False once the connection is gone.
    bool write_frame(std::string_view payload);

private:
    explicit PipeClient(UniqueHandle pipe);

    UniqueHandle pipe_;
    UniqueHandle read_event_;
    UniqueHandle write_event_;
    std::mutex write_mutex_;
};

}  // namespace nosvibebot::ipc
