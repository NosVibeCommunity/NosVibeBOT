#include "game/memory.hpp"

#include <windows.h>

#include <algorithm>

namespace nosvibebot::game::memory {
namespace {

// Nothing the game allocates lives in the first 64 KiB; smaller values are not pointers.
constexpr Address kLowestAddress = 0x10000;
constexpr std::size_t kMaxStringBytes = 256;

/// The process a ProcessScope redirects this thread's reads to; null for the current one.
thread_local HANDLE other_process = nullptr;

/// Encodes UTF-16 text in `code_page`.
std::string narrow(const std::wstring& text, UINT code_page) {
    if (text.empty()) return {};
    const int length = static_cast<int>(text.size());
    const int size = WideCharToMultiByte(code_page, 0, text.data(), length, nullptr, 0, nullptr, nullptr);
    if (size <= 0) return {};
    std::string bytes(static_cast<std::size_t>(size), '\0');
    WideCharToMultiByte(code_page, 0, text.data(), length, bytes.data(), size, nullptr, nullptr);
    return bytes;
}

/// Decodes text in `code_page` to UTF-16.
std::wstring widen(std::string_view bytes, UINT code_page) {
    if (bytes.empty()) return {};
    const int size = static_cast<int>(bytes.size());
    const int length = MultiByteToWideChar(code_page, 0, bytes.data(), size, nullptr, 0);
    if (length <= 0) return {};
    std::wstring wide(static_cast<std::size_t>(length), L'\0');
    MultiByteToWideChar(code_page, 0, bytes.data(), size, wide.data(), length);
    return wide;
}

std::string to_utf8(const std::wstring& text) {
    return narrow(text, CP_UTF8);
}

bool has_control_characters(const std::wstring& text) {
    return std::any_of(text.begin(), text.end(), [](wchar_t c) { return c < L' '; });
}

/// Converts text in the system's ANSI code page; empty if it contains control characters.
std::string ansi_to_utf8(const std::string& ansi) {
    const std::wstring wide = widen(ansi, CP_ACP);
    return has_control_characters(wide) ? std::string{} : to_utf8(wide);
}

/// Length field stored just before the characters of a Delphi string; 0 if implausible.
std::size_t string_bytes(Address characters) {
    if (characters < kLowestAddress) return 0;
    const auto length = read<std::int32_t>(characters - 4);
    if (!length || *length <= 0 || static_cast<std::size_t>(*length) > kMaxStringBytes) return 0;
    return static_cast<std::size_t>(*length);
}

}  // namespace

ProcessScope::ProcessScope(void* process) {
    other_process = process;
}

ProcessScope::~ProcessScope() {
    other_process = nullptr;
}

bool copy(Address address, void* target, std::size_t size) {
    const HANDLE process = other_process != nullptr ? other_process : GetCurrentProcess();
    SIZE_T copied = 0;
    return address >= kLowestAddress &&
           ReadProcessMemory(process, reinterpret_cast<LPCVOID>(address), target, size, &copied) && copied == size;
}

Address pointer(Address address) {
    const auto value = read<std::uint32_t>(address);
    return value && *value >= kLowestAddress ? *value : 0;
}

Address global(Address slot) {
    return pointer(pointer(slot));
}

bool is_instance(Address object, Address vmt) {
    return vmt != 0 && object != 0 && pointer(object) == vmt;
}

std::string ansi_string(Address characters) {
    const auto bytes = string_bytes(characters);
    std::string ansi(bytes, '\0');
    if (bytes == 0 || !copy(characters, ansi.data(), bytes)) return {};
    return ansi_to_utf8(ansi);
}

std::string c_string(Address characters) {
    // The terminator may sit right before an unreadable page, so read in small steps.
    constexpr std::size_t kStep = 16;
    std::string ansi;
    while (ansi.size() < kMaxStringBytes) {
        char chunk[kStep];
        std::size_t readable = kStep;
        while (readable > 0 && !copy(characters + ansi.size(), chunk, readable)) readable /= 2;
        if (readable == 0) return {};
        const auto end = std::find(chunk, chunk + readable, '\0');
        ansi.append(chunk, end);
        if (end != chunk + readable) return ansi_to_utf8(ansi);
    }
    return {};  // no terminator within a plausible length: not a string
}

std::string utf8_from_ansi(std::string_view ansi) {
    return to_utf8(widen(ansi, CP_ACP));
}

std::string ansi_from_utf8(std::string_view utf8) {
    return narrow(widen(utf8, CP_UTF8), CP_ACP);
}

std::string wide_string(Address characters) {
    const auto bytes = string_bytes(characters);
    if (bytes == 0 || bytes % sizeof(wchar_t) != 0) return {};
    std::wstring wide(bytes / sizeof(wchar_t), L'\0');
    if (!copy(characters, wide.data(), bytes)) return {};
    return has_control_characters(wide) ? std::string{} : to_utf8(wide);
}

}  // namespace nosvibebot::game::memory
