#pragma once

// The DLL's own log: a file next to the other NosVibeBOT temp files, so that what the DLL
// notices is kept even when the pipe to NosVibeBOT is what got stuck.

#include <string>
#include <string_view>

namespace nosvibebot::diag {

/// `%TEMP%\NosVibeBOT\dll-<pid>.log`, as UTF-8; empty if there is no temp directory.
const std::string& log_path();

/// Appends a line, with the local time in front, to the log file and to the debugger output.
/// Safe to call from any thread.
void log(std::string_view line);

}  // namespace nosvibebot::diag
