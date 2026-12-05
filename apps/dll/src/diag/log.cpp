#include "diag/log.hpp"

#include <windows.h>

#include <cstdio>
#include <mutex>

namespace nosvibebot::diag {
namespace {

std::mutex mutex;

std::wstring wide_log_path() {
    wchar_t temp[MAX_PATH + 1] = {};
    const DWORD length = GetTempPathW(MAX_PATH + 1, temp);
    if (length == 0 || length > MAX_PATH) return {};
    std::wstring directory = std::wstring(temp, length) + L"NosVibeBOT";
    CreateDirectoryW(directory.c_str(), nullptr);  // fails harmlessly if it exists
    return directory + L"\\dll-" + std::to_wstring(GetCurrentProcessId()) + L".log";
}

const std::wstring& wide_path() {
    static const std::wstring path = wide_log_path();
    return path;
}

}  // namespace

const std::string& log_path() {
    static const std::string path = [] {
        const std::wstring& wide = wide_path();
        if (wide.empty()) return std::string();
        const int size = WideCharToMultiByte(CP_UTF8, 0, wide.data(), static_cast<int>(wide.size()), nullptr, 0,
                                             nullptr, nullptr);
        std::string utf8(static_cast<std::size_t>(size > 0 ? size : 0), '\0');
        if (size > 0) {
            WideCharToMultiByte(CP_UTF8, 0, wide.data(), static_cast<int>(wide.size()), utf8.data(), size, nullptr,
                                nullptr);
        }
        return utf8;
    }();
    return path;
}

void log(std::string_view line) {
    SYSTEMTIME now;
    GetLocalTime(&now);
    char stamp[32];
    std::snprintf(stamp, sizeof(stamp), "%02u:%02u:%02u.%03u ", now.wHour, now.wMinute, now.wSecond,
                  now.wMilliseconds);
    std::string text = stamp;
    text.append(line);
    text.append("\r\n");

    OutputDebugStringA(("[nosvibebot.dll] " + text).c_str());

    const std::wstring& path = wide_path();
    if (path.empty()) return;
    const std::lock_guard lock(mutex);
    const HANDLE file = CreateFileW(path.c_str(), FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr,
                                    OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) return;
    DWORD written = 0;
    WriteFile(file, text.data(), static_cast<DWORD>(text.size()), &written, nullptr);
    CloseHandle(file);
}

}  // namespace nosvibebot::diag
