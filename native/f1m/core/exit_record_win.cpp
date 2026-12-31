#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <intrin.h>

#include <atomic>
#include <cstdarg>
#include <cstdio>
#include <cstring>

#include <safetyhook.hpp>

#include "crash.hpp"
#include "crash_room.hpp"
#include "exit_exception.hpp"
#include "exit_record.hpp"

namespace {

constexpr size_t STACK_SHOWN = 8;
constexpr ULONG THREAD_NAME_INFORMATION = 38;
// The stack a note may take.
constexpr uint64_t NOTE_ROOM = 4096;

using QueryThread = LONG(NTAPI *)(HANDLE, ULONG, void *, ULONG, ULONG *);

struct ThreadName {
    USHORT length;
    USHORT maximum;
    const wchar_t *buffer;
    wchar_t text[64];
};

HANDLE g_log = INVALID_HANDLE_VALUE;
PVOID g_noting = nullptr;
QueryThread g_query_thread = nullptr;
std::atomic<bool> g_done{false};
std::atomic<bool> g_began{false};
thread_local bool t_noting = false;
uintptr_t g_exe = 0, g_exe_size = 0;
// Never destroyed: a static destructor would take the hooks out before the exit they are there to record.
safetyhook::InlineHook &g_exit = *new safetyhook::InlineHook, &g_terminate = *new safetyhook::InlineHook,
                       &g_abort = *new safetyhook::InlineHook, &g_quit = *new safetyhook::InlineHook;
f1m::crash::Fault g_stack;
ThreadName g_name;
char g_line[3072];
f1m::exit_record::Ring g_raised;
char g_user[64], g_computer[64];

struct Line {
    size_t len = 0;

    void add(const char *fmt, ...) __attribute__((format(printf, 2, 3)))
    {
        va_list ap;
        va_start(ap, fmt);
        int n = vsnprintf(g_line + len, sizeof g_line - 1 - len, fmt, ap);
        va_end(ap);
        if (n > 0)
            len = len + static_cast<size_t>(n) < sizeof g_line - 2 ? len + static_cast<size_t>(n) : sizeof g_line - 2;
    }
};

bool system_module(const char *name)
{
    for (const char *s : {"ntdll.dll", "kernel32.dll", "kernelbase.dll", "ucrtbase.dll", "msvcrt.dll", "vcruntime140.dll"})
        if (_stricmp(name, s) == 0)
            return true;
    return false;
}

void place(Line &line, const f1m::crash::Place &p)
{
    line.add("%s+0x%llx", p.module, static_cast<unsigned long long>(p.address - p.base));
}

const char *thread_name()
{
    static char out[64];
    out[0] = 0;
    ULONG size = 0;
    if (g_query_thread &&
        g_query_thread(GetCurrentThread(), THREAD_NAME_INFORMATION, &g_name, sizeof g_name - sizeof(wchar_t), &size) >= 0) {
        size_t n = g_name.length / sizeof(wchar_t), i = 0;
        for (; i < n && i + 1 < sizeof out; i++)
            out[i] = g_name.buffer[i] >= 0x20 && g_name.buffer[i] < 0x7f ? static_cast<char>(g_name.buffer[i]) : '?';
        out[i] = 0;
    }
    return out;
}

// The handler reads the game's memory through ReadProcessMemory, which fails on a bad pointer where a load would fault.
bool read(uint64_t from, void *to, size_t n)
{
    SIZE_T got = 0;
    return from && ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<const void *>(from), to, n, &got) && got == n;
}

template <class T> T value(uint64_t from)
{
    T v{};
    read(from, &v, sizeof v);
    return v;
}

// A string up to its NUL, cut to fit, read a piece at a time so it never crosses into a page it does not reach.
bool copy_text(uint64_t from, char *to, size_t cap)
{
    size_t i = 0;
    while (from && i + 1 < cap) {
        size_t n = 0x1000 - ((from + i) & 0xfff);
        n = n < cap - 1 - i ? n : cap - 1 - i;
        n = n < 64 ? n : 64;
        if (!read(from + i, to + i, n))
            break;
        const void *end = std::memchr(to + i, 0, n);
        if (end) {
            i = static_cast<size_t>(static_cast<const char *>(end) - to);
            break;
        }
        i += n;
    }
    to[i] = 0;
    return i != 0;
}

// A thrown MSVC C++ object: the name of its most derived type, and for one from std::exception the text it was made
// with (the _What pointer behind the vtable). Reads only; what() is never called.
void cpp_exception(const EXCEPTION_RECORD *r, f1m::exit_record::Raised *out)
{
    if (r->NumberParameters < 3)
        return;
    const uint64_t object = r->ExceptionInformation[1], info = r->ExceptionInformation[2];
    const uint64_t base = r->NumberParameters >= 4 ? r->ExceptionInformation[3] : 0;
    auto at = [base](int32_t rva) { return base + static_cast<uint32_t>(rva); };
    const uint64_t types = at(value<int32_t>(info + 12));
    const int32_t count = value<int32_t>(types);
    for (int32_t i = 0; i < count && i < 8; i++) {
        const uint64_t type = at(value<int32_t>(types + 4 + 4 * static_cast<uint64_t>(i)));
        const uint64_t name = at(value<int32_t>(type + 4)) + 16;
        if (!i)
            copy_text(name, out->type, sizeof out->type);
        char this_name[32];
        copy_text(name, this_name, sizeof this_name);
        if (!std::strcmp(this_name, ".?AVexception@std@@")) {
            const uint64_t what = value<uint64_t>(object + static_cast<uint32_t>(value<int32_t>(type + 8)) + 8);
            copy_text(what, out->text, sizeof out->text);
            break;
        }
    }
}

__attribute__((noinline)) LONG CALLBACK note_raised(EXCEPTION_POINTERS *info)
{
    const EXCEPTION_RECORD *r = info->ExceptionRecord;
    const uint32_t code = r->ExceptionCode;
    const uint32_t thread = GetCurrentThreadId();
    if (f1m::crash::guarded(thread))
        return EXCEPTION_CONTINUE_SEARCH;
    t_noting = true;
    const DWORD last_error = GetLastError();
    const uint64_t now = GetTickCount64();
    if (code == 0x40010006 || code == 0x4001000A) {
        // OutputDebugString: {length with the NUL, the text}; the wide one carries its ANSI copy third and fourth.
        const size_t text = code == 0x40010006 ? 1 : 3;
        if (r->NumberParameters > text) {
            auto &slot = g_raised.slot(thread, now);
            if (copy_text(r->ExceptionInformation[text], slot.said, sizeof slot.said))
                slot.said_ms = now;
        }
    } else {
        f1m::exit_record::Raised what;
        what.code = code;
        what.address = reinterpret_cast<uint64_t>(r->ExceptionAddress);
        what.at_ms = now;
        if ((code == EXCEPTION_ACCESS_VIOLATION || code == EXCEPTION_IN_PAGE_ERROR) && r->NumberParameters >= 2) {
            what.access = static_cast<int>(r->ExceptionInformation[0]);
            what.target = r->ExceptionInformation[1];
        }
        if (code == 0xE06D7363)
            cpp_exception(r, &what);
        g_raised.raised(thread, what);
    }
    SetLastError(last_error);
    t_noting = false;
    return EXCEPTION_CONTINUE_SEARCH;
}

// Sees every exception first and only notes it: the search always goes on. It only decides, without taking stack, as the
// crash record's handler does, and passes on a fault raised while this thread is noting one.
LONG CALLBACK on_raised(EXCEPTION_POINTERS *info)
{
    if (!info || !info->ExceptionRecord || t_noting || f1m::exit_record::noise(info->ExceptionRecord->ExceptionCode) ||
        f1m::crash::stack_room() < NOTE_ROOM)
        return EXCEPTION_CONTINUE_SEARCH;
    [[clang::musttail]] return note_raised(info);
}

void record(const char *how, bool has_code, UINT code, void *return_slot)
{
    if (g_done.exchange(true) || g_log == INVALID_HANDLE_VALUE)
        return;
    const DWORD last_error = GetLastError();
    SYSTEMTIME t;
    GetSystemTime(&t);
    auto &context = f1m::crash::context();
    Line line;
    line.add("%02u:%02u:%02u.%03u exit: ", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
    if (has_code && !code)
        line.add("normal quit, code 0 (%s)", how);
    else if (has_code)
        line.add("code %u (0x%x) by %s", code, code, how);
    else
        line.add("%s", how);
    const char *screen = context.screen.load(std::memory_order_relaxed);
    line.add(", screen %s, session_state %d", screen, context.session_state.load(std::memory_order_relaxed));
    if (!has_code || code) {
        f1m::crash::stack_from(reinterpret_cast<uint64_t>(return_slot), &g_stack);
        const f1m::crash::Place *from = nullptr;
        for (size_t i = 0; i < g_stack.frame_count && !from; i++)
            if (!system_module(g_stack.frames[i].module) && _stricmp(g_stack.frames[i].module, "swofty_std.dll") != 0)
                from = &g_stack.frames[i];
        if (from) {
            line.add(", from ");
            place(line, *from);
        }
        line.add(", thread %lu \"%s\", stack", GetCurrentThreadId(), thread_name());
        for (size_t i = 0; i < g_stack.frame_count && i < STACK_SHOWN; i++) {
            line.add(" ");
            place(line, g_stack.frames[i]);
        }
        const char *names[] = {g_user, g_computer};
        line.len += f1m::exit_record::describe(g_raised, GetCurrentThreadId(), GetTickCount64(), f1m::crash::place_of, names, 2,
                                               g_line + line.len, sizeof g_line - 1 - line.len);
    }
    g_line[line.len++] = '\n';
    DWORD wrote = 0;
    WriteFile(g_log, g_line, static_cast<DWORD>(line.len), &wrote, nullptr);
    SetLastError(last_error);
}

void NTAPI on_exit_process(LONG status)
{
    record("ExitProcess", true, static_cast<UINT>(status), _AddressOfReturnAddress());
    g_exit.unsafe_call<void>(status);
}

LONG NTAPI on_terminate(HANDLE process, LONG status)
{
    if (!process || process == GetCurrentProcess() || GetProcessId(process) == GetCurrentProcessId())
        record("TerminateProcess", true, static_cast<UINT>(status), _AddressOfReturnAddress());
    return g_terminate.unsafe_call<LONG>(process, status);
}

void __cdecl on_abort()
{
    record("abort()", false, 0, _AddressOfReturnAddress());
    g_abort.unsafe_call<void>();
}

// The first quit message of the game's own thread: a splash screen or a dialog posts one on its own thread too. One line
// from the stack through the handle opened at the start, with nothing looked up. When the game's own code posted it, the
// exception notes come off first: on_raised has faulted for want of stack while the game closed, and without it the game
// should end as it asked to. A quit posted by anything else in the process leaves them on.
void began(int code, uintptr_t from)
{
    const uint32_t thread = f1m::crash::context().game_thread.load(std::memory_order_relaxed);
    if (!thread || thread != GetCurrentThreadId() || g_log == INVALID_HANDLE_VALUE || g_began.exchange(true))
        return;
    const DWORD last_error = GetLastError();
    SYSTEMTIME t;
    GetSystemTime(&t);
    const bool game = from - g_exe < g_exe_size;
    const bool off = game && g_noting && RemoveVectoredExceptionHandler(g_noting);
    char line[192];
    const int n =
        snprintf(line, sizeof line,
                 "%02u:%02u:%02u.%03u exit begins: the game posted its quit message (%d), from %s+0x%llx, screen %s%s\n", t.wHour,
                 t.wMinute, t.wSecond, t.wMilliseconds, code, game ? "the game" : "outside the game",
                 static_cast<unsigned long long>(game ? from - g_exe : 0),
                 f1m::crash::context().screen.load(std::memory_order_relaxed), off ? ", exception record off" : "");
    if (n > 0 && static_cast<size_t>(n) < sizeof line) {
        DWORD wrote = 0;
        WriteFile(g_log, line, static_cast<DWORD>(n), &wrote, nullptr);
    }
    SetLastError(last_error);
}

void WINAPI on_quit_message(int code)
{
    began(code, reinterpret_cast<uintptr_t>(_ReturnAddress()));
    g_quit.unsafe_call<void>(code);
}

bool hook(safetyhook::InlineHook &slot, const wchar_t *module, const char *function, void *detour)
{
    HMODULE m = GetModuleHandleW(module);
    FARPROC at = m ? GetProcAddress(m, function) : nullptr;
    if (!at)
        return false;
    // In only once it is in its slot: another thread can call the function at any moment, and the detour goes on through it.
    auto made = safetyhook::InlineHook::create(reinterpret_cast<void *>(at), detour, safetyhook::InlineHook::StartDisabled);
    if (!made)
        return false;
    slot = std::move(*made);
    return slot.enable().has_value();
}

} // namespace

namespace f1m::exit_record {

const char *install(const wchar_t *log)
{
    if (g_log != INVALID_HANDLE_VALUE)
        return "exit record: on";
    char value[8] = {};
    const DWORD n = GetEnvironmentVariableA("SWOFTY_F1M_EXIT_RECORD", value, sizeof value);
    if (n && n < sizeof value && (!std::strcmp(value, "0") || !std::strcmp(value, "off")))
        return "exit record: off (SWOFTY_F1M_EXIT_RECORD=0)";
    g_log = CreateFileW(log, FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING,
                        FILE_ATTRIBUTE_NORMAL, nullptr);
    if (g_log == INVALID_HANDLE_VALUE)
        return "exit record: off (the log did not open again)";
    if (HMODULE ntdll = GetModuleHandleW(L"ntdll.dll"))
        g_query_thread =
            reinterpret_cast<QueryThread>(reinterpret_cast<void *>(GetProcAddress(ntdll, "NtQueryInformationThread")));
    if (GetEnvironmentVariableA("USERNAME", g_user, sizeof g_user) >= sizeof g_user)
        g_user[0] = 0;
    if (GetEnvironmentVariableA("COMPUTERNAME", g_computer, sizeof g_computer) >= sizeof g_computer)
        g_computer[0] = 0;
    g_exe = reinterpret_cast<uintptr_t>(GetModuleHandleW(nullptr));
    g_exe_size = reinterpret_cast<const IMAGE_NT_HEADERS64 *>(g_exe + reinterpret_cast<const IMAGE_DOS_HEADER *>(g_exe)->e_lfanew)
                     ->OptionalHeader.SizeOfImage;
    const bool exit = hook(g_exit, L"ntdll.dll", "RtlExitUserProcess", reinterpret_cast<void *>(on_exit_process));
    const bool terminate = hook(g_terminate, L"ntdll.dll", "NtTerminateProcess", reinterpret_cast<void *>(on_terminate));
    const bool abort = hook(g_abort, L"ucrtbase.dll", "abort", reinterpret_cast<void *>(on_abort));
    if (!exit || !terminate)
        return "exit record: off (a hook did not go in)";
    g_noting = AddVectoredExceptionHandler(1, on_raised);
    const bool quit = hook(g_quit, L"user32.dll", "PostQuitMessage", reinterpret_cast<void *>(on_quit_message));
    if (quit)
        return abort ? "exit record: on, its start too" : "exit record: on, its start too (abort is not hooked)";
    return abort ? "exit record: on" : "exit record: on (abort is not hooked)";
}

} // namespace f1m::exit_record
