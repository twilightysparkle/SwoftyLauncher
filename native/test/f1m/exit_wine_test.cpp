// Ends itself the way argv[2] says, with the exit record writing to argv[1].
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <cstdio>
#include <cstring>
#include <cwchar>

#include "crash.hpp"
#include "exit_record.hpp"

int wmain(int argc, wchar_t **argv)
{
    if (argc < 3)
        return 90;
    HANDLE h = CreateFileW(argv[1], GENERIC_WRITE, FILE_SHARE_READ, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE)
        return 91;
    CloseHandle(h);
    const char *on = f1m::exit_record::install(argv[1]);
    std::puts(on);
    std::fflush(stdout);
    const wchar_t *how = argv[2];
    if (!wcscmp(how, L"off")) {
        if (std::strcmp(on, "exit record: off (SWOFTY_F1M_EXIT_RECORD=0)") != 0)
            return 92;
        ExitProcess(5);
    }
    if (std::strcmp(on, "exit record: on") != 0)
        return 92;
    f1m::crash::note_state("race_weekend", 5);
    if (!wcscmp(how, L"exit"))
        ExitProcess(5);
    if (!wcscmp(how, L"terminate"))
        TerminateProcess(GetCurrentProcess(), 1);
    if (!wcscmp(how, L"abort")) {
        HMODULE crt = GetModuleHandleW(L"ucrtbase.dll");
        auto quiet = reinterpret_cast<unsigned(__cdecl *)(unsigned, unsigned)>(
            reinterpret_cast<void *>(GetProcAddress(crt, "_set_abort_behavior")));
        auto stop = reinterpret_cast<void(__cdecl *)()>(reinterpret_cast<void *>(GetProcAddress(crt, "abort")));
        quiet(0, 3);
        stop();
    }
    return 0;
}
