#include <windows.h>

#include "runtime.hpp"

namespace {

DWORD WINAPI MainThread(LPVOID /*parameter*/) {
    OutputDebugStringA("[nosvibebot.dll] attached\n");
    nosvibebot::Runtime().run();
}

}  // namespace

BOOL APIENTRY DllMain(HMODULE module, DWORD reason, LPVOID) {
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(module);
        // Never do real work under the loader lock; hand off to a thread.
        if (HANDLE thread = CreateThread(nullptr, 0, MainThread, nullptr, 0, nullptr)) {
            CloseHandle(thread);
        }
    }
    return TRUE;
}
