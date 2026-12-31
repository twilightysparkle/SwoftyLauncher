// The DLL of write_behind_test.cpp: asks from inside DllMain whether this thread may wait.
#include "core/runtime/write_behind.hpp"

static int answer = -1;

extern "C" __declspec(dllexport) int in_dllmain() { return answer; }

BOOL WINAPI DllMain(HINSTANCE, DWORD reason, LPVOID)
{
    if (reason == DLL_PROCESS_ATTACH)
        answer = runtime::write_behind::cannot_wait() ? 1 : 0;
    return TRUE;
}
