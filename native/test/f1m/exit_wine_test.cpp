// Ends itself the way argv[2] says, with the exit record writing to argv[1].
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <cstddef>
#include <cstdio>
#include <cstring>
#include <cwchar>

#include "crash.hpp"
#include "exit_record.hpp"

static void raise_handled(DWORD code)
{
    __try {
        RaiseException(code, 0, 0, nullptr);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
}

static DWORD WINAPI raise_elsewhere(void *)
{
    raise_handled(0xE0000002);
    return 0;
}

// Its own function: clang's __try catches a fault only from inside a call.
__attribute__((noinline)) static char load(const volatile char *at) { return *at; }

static void read_null_handled()
{
    __try {
        static const volatile char *volatile nothing = nullptr;
        load(nothing);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
}

// The layout MSVC's throw passes to RaiseException, with offsets from the struct's own address as the image base.
struct Thrown {
    int32_t info[4];
    int32_t types[2];
    int32_t type[3];
    struct {
        void *vtable;
        void *spare;
        char name[32];
    } descriptor;
    struct {
        void *vtable;
        const char *what;
    } object;
};

static void throw_as_msvc()
{
    static Thrown t = {};
    t.info[3] = offsetof(Thrown, types);
    t.types[0] = 1;
    t.types[1] = offsetof(Thrown, type);
    t.type[1] = offsetof(Thrown, descriptor);
    std::strcpy(t.descriptor.name, ".?AVexception@std@@");
    t.object.what = "no such thing in C:\\Users\\Some Body\\file";
    const ULONG_PTR args[4] = {0x19930520, reinterpret_cast<ULONG_PTR>(&t.object), reinterpret_cast<ULONG_PTR>(&t.info),
                               reinterpret_cast<ULONG_PTR>(&t)};
    __try {
        RaiseException(0xE06D7363, 0, 4, args);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
}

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
    if (std::strcmp(on, "exit record: on, its start too") != 0)
        return 92;
    f1m::crash::note_state("race_weekend", 5);
    if (!wcscmp(how, L"exit"))
        ExitProcess(5);
    if (!wcsncmp(how, L"quit", 4)) {
        f1m::crash::context().game_thread = wcscmp(how, L"quit_elsewhere") ? GetCurrentThreadId() : GetCurrentThreadId() + 1;
        raise_handled(0xE0000006);
        PostQuitMessage(0);
        raise_handled(0xE0000007);
        TerminateProcess(GetCurrentProcess(), 1);
    }
    if (!wcsncmp(how, L"begins", 6)) {
        const bool elsewhere = !wcscmp(how, L"begins_elsewhere");
        if (wcscmp(how, L"begins_early"))
            f1m::crash::context().game_thread = elsewhere ? GetCurrentThreadId() + 1 : GetCurrentThreadId();
        PostQuitMessage(7);
        PostQuitMessage(7);
        MSG m;
        // The quit message still arrives as the game posted it.
        if (GetMessageW(&m, nullptr, 0, 0) != 0 || m.message != WM_QUIT || m.wParam != 7)
            return 93;
        return 7;
    }
    if (!wcscmp(how, L"raised")) {
        read_null_handled();
        raise_handled(0xE0000001);
        TerminateProcess(GetCurrentProcess(), 1);
    }
    if (!wcscmp(how, L"printed")) {
        OutputDebugStringA("Assertion failed for 76561198012345678 in C:\\Users\\Some Body\\x.cpp (42)");
        throw_as_msvc();
        TerminateProcess(GetCurrentProcess(), 1);
    }
    if (!wcscmp(how, L"elsewhere")) {
        HANDLE other = CreateThread(nullptr, 0, raise_elsewhere, nullptr, 0, nullptr);
        WaitForSingleObject(other, INFINITE);
        TerminateProcess(GetCurrentProcess(), 1);
    }
    if (!wcscmp(how, L"old")) {
        raise_handled(0xE0000003);
        Sleep(6000);
        TerminateProcess(GetCurrentProcess(), 1);
    }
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
