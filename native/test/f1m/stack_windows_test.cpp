// Fills a thread's stack by endless recursion with the core's handlers in, as the game's thread has them: argv[1] is the
// file the crash record goes to, argv[2] how many bytes reserve_stack keeps free (0 leaves the call out). A file named
// guard<n>-... has another thread read n of the pages the stack grows into first, and the stack then grows, far from
// full. What the record says is run_f1m_stack_windows_test.sh's to read.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <intrin.h>

#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <cwchar>
#include <string>

#include "crash.hpp"
#include "crash_room.hpp"
#include "exit_record.hpp"

__attribute__((noinline)) static char touch(const volatile char *at) { return *at; }

static uint32_t g_reserve = 0;
static volatile int g_forever = 1;

__attribute__((noinline)) static int climb(int left)
{
    volatile char used[1024];
    used[left % 1024] = 1;
    return left ? climb(left - 1) + used[left % 1024] : 0;
}

static LONG CALLBACK passes(EXCEPTION_POINTERS *) { return EXCEPTION_CONTINUE_SEARCH; }

static std::atomic<uint64_t> g_limit{0};
static std::atomic<bool> g_read{false};

__attribute__((noinline)) static void read_page(const volatile char *at)
{
    __try {
        touch(at);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
}

// The other ways a program looks at memory it does not know: "api-" ReadProcessMemory, "outside-" the same from another
// process, "bad-" IsBadReadPtr, "asks-" only when VirtualQuery says it is no guard page.
// The Windows error of the read, 0 when it went through.
static DWORD take_page(const wchar_t *how, const char *at)
{
    DWORD error = 0;
    char got[8];
    SIZE_T n = 0;
    if (wcsstr(how, L"api-")) {
        if (!ReadProcessMemory(GetCurrentProcess(), at, got, sizeof got, &n))
            error = GetLastError();
    } else if (wcsstr(how, L"outside-")) {
        wchar_t self[MAX_PATH], line[MAX_PATH + 80];
        GetModuleFileNameW(nullptr, self, MAX_PATH);
        swprintf(line, MAX_PATH + 80, L"\"%ls\" peek %lu %llu", self, GetCurrentProcessId(),
                 static_cast<unsigned long long>(reinterpret_cast<uintptr_t>(at)));
        STARTUPINFOW si = {};
        si.cb = sizeof si;
        PROCESS_INFORMATION pi = {};
        if (!CreateProcessW(nullptr, line, nullptr, nullptr, FALSE, 0, nullptr, nullptr, &si, &pi))
            return GetLastError();
        WaitForSingleObject(pi.hProcess, INFINITE);
        GetExitCodeProcess(pi.hProcess, &error);
    } else if (wcsstr(how, L"bad-")) {
        IsBadReadPtr(at, 8);
    } else if (wcsstr(how, L"asks-")) {
        MEMORY_BASIC_INFORMATION page = {};
        if (VirtualQuery(at, &page, sizeof page) && page.State == MEM_COMMIT && !(page.Protect & (PAGE_GUARD | PAGE_NOACCESS)))
            read_page(at);
    } else {
        read_page(at);
    }
    return error;
}

// Another thread reads the page Windows keeps below this one's stack in use; then the stack grows past it, far from full.
static DWORD WINAPI grows(void *)
{
    if (!wcsstr(GetCommandLineW(), L"unwatched"))
        f1m::crash::watch_guard_pages();
    if (g_reserve && !f1m::crash::reserve_stack(g_reserve))
        ExitProcess(94);
    g_limit = __readgsqword(0x10);
    while (!g_read)
        Sleep(1);
    return static_cast<DWORD>(climb(200));
}

__attribute__((noinline)) static int fill(int depth)
{
    volatile char used[200];
    used[depth % 200] = static_cast<char>(depth);
    return g_forever ? fill(depth + 1) + used[depth % 200] : 0;
}

__attribute__((noinline)) static int leads_to_it(int depth) { return fill(depth) + g_forever; }

static bool g_past_end;

// Reads a guard page from a thread whose stack seems to go on past its end (with g_past_end), so that the record's own scan of it faults:
// the fault stays inside, and the thread goes on. False when something is mapped behind this thread's stack.
static DWORD WINAPI scan_faults(void *page)
{
    if (!g_past_end) {
        read_page(static_cast<const volatile char *>(page));
        return 1;
    }
    const uint64_t base = __readgsqword(0x08);
    MEMORY_BASIC_INFORMATION behind = {};
    VirtualQuery(reinterpret_cast<const void *>(base), &behind, sizeof behind);
    if (behind.State == MEM_COMMIT) {
        Sleep(2000);
        return 0;
    }
    __writegsqword(0x08, base + 0x8000);
    read_page(static_cast<const volatile char *>(page));
    __writegsqword(0x08, base);
    return 1;
}

static int survives_a_faulting_scan()
{
    f1m::crash::watch_guard_pages();
    void *page = VirtualAlloc(nullptr, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE | PAGE_GUARD);
    for (int i = 0; i < 32; i++) {
        HANDLE t = CreateThread(nullptr, 0, scan_faults, page, 0, nullptr);
        DWORD did = 0;
        if (WaitForSingleObject(t, 500) == WAIT_OBJECT_0 && GetExitCodeThread(t, &did) && did)
            return 0;
    }
    return 97;
}

static DWORD WINAPI overflow(void *)
{
    if (g_reserve && !f1m::crash::reserve_stack(g_reserve))
        ExitProcess(94);
    if (g_reserve) {
        // A smaller one never takes the larger back.
        ULONG has = 0;
        if (!f1m::crash::reserve_stack(1) || !SetThreadStackGuarantee(&has) || has < g_reserve)
            ExitProcess(95);
    }
    return static_cast<DWORD>(leads_to_it(1));
}

// A read of null that catches that and nothing else: a fault in a handler on the way there goes unhandled.
__attribute__((noinline)) static int read_null()
{
    __try {
        touch(nullptr);
    } __except (GetExceptionCode() == EXCEPTION_ACCESS_VIOLATION &&
                        GetExceptionInformation()->ExceptionRecord->ExceptionInformation[1] == 0
                    ? EXCEPTION_EXECUTE_HANDLER
                    : EXCEPTION_CONTINUE_SEARCH) {
        return 0;
    }
    return 1;
}

// Takes the thread's stack down to g_left bytes and meets a fault it handles.
static uint64_t g_left = 0;

// Commits this thread's whole stack, its guard pages too, so that it never has to grow: a test that goes low, or that
// moves the TEB's word for the stack's end, would otherwise meet the overflow Windows raises on growing near that end.
static bool commit_stack()
{
    const uint64_t lowest = __readgsqword(0x1478) + 0x1000, limit = __readgsqword(0x10);
    DWORD was = 0;
    if (!VirtualAlloc(reinterpret_cast<void *>(lowest), limit - lowest, MEM_COMMIT, PAGE_READWRITE) ||
        !VirtualProtect(reinterpret_cast<void *>(lowest), limit - lowest, PAGE_READWRITE, &was))
        return false;
    __writegsqword(0x10, lowest);
    return true;
}

static DWORD WINAPI reads_low(void *)
{
    if (!commit_stack())
        return 87;
    const uint64_t room = f1m::crash::stack_room();
    if (room <= g_left)
        return 89;
    auto pad = static_cast<volatile char *>(__builtin_alloca(room - g_left));
    pad[0] = 1;
    return static_cast<DWORD>(read_null() + pad[0] - 1);
}

// Runs before the core's handlers, from the frame ntdll calls them from, and leaves them g_left bytes by the TEB's word.
static uint64_t g_bottom = 0;

static LONG CALLBACK spends(EXCEPTION_POINTERS *)
{
    if (g_left)
        __writegsqword(0x1478, reinterpret_cast<uint64_t>(_AddressOfReturnAddress()) - 0x1000 - g_left);
    return EXCEPTION_CONTINUE_SEARCH;
}

// The stack is committed first: how much an exception's dispatch takes is the processor's (11 KB of registers to save with
// AMX, under 3 KB without), and it has to fit below the end these handlers are told of.
static DWORD WINAPI spent(void *)
{
    if (!commit_stack())
        return 87;
    AddVectoredExceptionHandler(1, spends);
    g_bottom = __readgsqword(0x1478);
    const int first = read_null();
    __writegsqword(0x1478, g_bottom);
    g_left = 0;
    return static_cast<DWORD>(first + read_null());
}

static bool faulting_exempt(uint64_t, uint64_t)
{
    RaiseException(EXCEPTION_ILLEGAL_INSTRUCTION, 0, 0, nullptr);
    return false;
}

static DWORD WINAPI reads_null_unhandled(void *) { return static_cast<DWORD>(touch(nullptr)); }

static int run(LPTHREAD_START_ROUTINE start, size_t reserve)
{
    HANDLE t = CreateThread(nullptr, reserve, start, nullptr, STACK_SIZE_PARAM_IS_A_RESERVATION, nullptr);
    if (!t)
        return 93;
    DWORD code = 88;
    WaitForSingleObject(t, INFINITE);
    GetExitCodeThread(t, &code);
    return static_cast<int>(code);
}

int wmain(int argc, wchar_t **argv)
{
    if (argc < 3)
        return 90;
    if (!wcscmp(argv[1], L"peek")) {
        char got[8];
        SIZE_T n = 0;
        HANDLE game = OpenProcess(PROCESS_VM_READ, FALSE, static_cast<DWORD>(_wtoi(argv[2])));
        if (!game)
            return 98;
        const auto at = reinterpret_cast<const void *>(static_cast<uintptr_t>(_wtoi64(argv[3])));
        return ReadProcessMemory(game, at, got, sizeof got, &n) ? 0 : static_cast<int>(GetLastError());
    }
    if (argc == 3) {
        // The real exit code: a shell shows a fault's as its own.
        std::wstring line = L"\"" + std::wstring(argv[0]) + L"\" " + argv[1] + L" " + argv[2] + L" run";
        STARTUPINFOW si = {};
        si.cb = sizeof si;
        PROCESS_INFORMATION pi = {};
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        if (!CreateProcessW(nullptr, line.data(), nullptr, nullptr, FALSE, 0, nullptr, nullptr, &si, &pi))
            return 96;
        WaitForSingleObject(pi.hProcess, INFINITE);
        DWORD code = 0;
        GetExitCodeProcess(pi.hProcess, &code);
        std::printf("exit code 0x%08lx\n", code);
        return code != 0;
    }
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    const std::wstring record = argv[1], log = record + L".native", flag = record + L".flag";
    g_reserve = static_cast<uint32_t>(_wtoi(argv[2]));
    HANDLE h = CreateFileW(log.c_str(), GENERIC_WRITE, FILE_SHARE_READ, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE)
        return 91;
    CloseHandle(h);
    // "bare-left": the same fault at the same depth with handlers that take nothing, to compare with.
    if (wcsstr(argv[1], L"left")) {
        g_left = g_reserve;
        g_reserve = 0;
        if (wcsstr(argv[1], L"bare")) {
            AddVectoredExceptionHandler(1, passes);
            AddVectoredExceptionHandler(1, passes);
            return run(reads_low, 1 << 20);
        }
    }
    // "bare-small": the small thread's overflow with handlers that take nothing.
    if (wcsstr(argv[1], L"bare-small")) {
        g_reserve = 0;
        AddVectoredExceptionHandler(1, passes);
        AddVectoredExceptionHandler(1, passes);
        return run(overflow, 64 * 1024);
    }
    // The core's four handlers, in its order: the track guard's, the exit record's, the crash record's, the draw guard's.
    AddVectoredExceptionHandler(1, passes);
    f1m::exit_record::install(log.c_str());
    if (!f1m::crash::install(record.c_str(), nullptr))
        return 92;
    AddVectoredExceptionHandler(1, passes);
    f1m::crash::arm_fault_flag(flag.c_str());
    if (wcsstr(argv[1], L"left"))
        return run(reads_low, 1 << 20);
    if (wcsstr(argv[1], L"spent")) {
        // Argument two is what is left; then a fault with the stack as it is, which is recorded whole.
        g_left = g_reserve;
        g_reserve = 0;
        return run(spent, 1 << 20);
    }
    if (wcsstr(argv[1], L"small")) {
        g_reserve = 0;
        return run(overflow, 64 * 1024);
    }
    if (wcsstr(argv[1], L"inner")) {
        f1m::crash::set_blame_exempt(faulting_exempt);
        return run(reads_null_unhandled, 1 << 20);
    }
    g_past_end = wcsstr(argv[1], L"scanfault") != nullptr;
    if (g_past_end || wcsstr(argv[1], L"elsewhere"))
        return survives_a_faulting_scan();
    const bool guard = wcsstr(argv[1], L"guard") != nullptr;
    // The size of the game's own main thread.
    HANDLE t = CreateThread(nullptr, 12000000, guard ? grows : overflow, nullptr, STACK_SIZE_PARAM_IS_A_RESERVATION, nullptr);
    if (!t)
        return 93;
    if (guard) {
        while (!g_limit)
            Sleep(1);
        const wchar_t *pages = wcsstr(argv[1], L"guard") + 5;
        FILE *seen = _wfopen((record + L".pages").c_str(), L"w");
        if (!seen)
            return 99;
        for (int page = 1; page <= _wtoi(pages); page++) {
            const char *at = reinterpret_cast<const char *>(g_limit.load() - 4096ull * page + 8);
            const DWORD error = take_page(argv[1], at);
            MEMORY_BASIC_INFORMATION now = {};
            VirtualQuery(at, &now, sizeof now);
            std::fprintf(seen, " %s (error %lu)", now.Protect & PAGE_GUARD ? "kept" : "used up", error);
        }
        std::fclose(seen);
        g_read = true;
    }
    WaitForSingleObject(t, INFINITE);
    return 0;
}
