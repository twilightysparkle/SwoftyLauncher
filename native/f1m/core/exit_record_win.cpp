#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <intrin.h>

#include <atomic>
#include <cstdarg>
#include <cstdio>
#include <cstring>

#include <safetyhook.hpp>

#include "crash.hpp"
#include "exit_record.hpp"

namespace {

constexpr size_t STACK_SHOWN = 8;
constexpr ULONG THREAD_NAME_INFORMATION = 38;

using QueryThread = LONG(NTAPI *)(HANDLE, ULONG, void *, ULONG, ULONG *);

struct ThreadName {
    USHORT length;
    USHORT maximum;
    const wchar_t *buffer;
    wchar_t text[64];
};

HANDLE g_log = INVALID_HANDLE_VALUE;
QueryThread g_query_thread = nullptr;
std::atomic<bool> g_done{false};
// Never destroyed: a static destructor would take the hooks out before the exit they are there to record.
safetyhook::InlineHook &g_exit = *new safetyhook::InlineHook, &g_terminate = *new safetyhook::InlineHook,
                       &g_abort = *new safetyhook::InlineHook;
f1m::crash::Fault g_stack;
ThreadName g_name;
char g_line[1536];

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

bool hook(safetyhook::InlineHook &slot, const wchar_t *module, const char *function, void *detour)
{
    HMODULE m = GetModuleHandleW(module);
    FARPROC at = m ? GetProcAddress(m, function) : nullptr;
    if (!at)
        return false;
    auto made = safetyhook::InlineHook::create(reinterpret_cast<void *>(at), detour);
    if (!made)
        return false;
    slot = std::move(*made);
    return true;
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
    const bool exit = hook(g_exit, L"ntdll.dll", "RtlExitUserProcess", reinterpret_cast<void *>(on_exit_process));
    const bool terminate = hook(g_terminate, L"ntdll.dll", "NtTerminateProcess", reinterpret_cast<void *>(on_terminate));
    const bool abort = hook(g_abort, L"ucrtbase.dll", "abort", reinterpret_cast<void *>(on_abort));
    if (!exit || !terminate)
        return "exit record: off (a hook did not go in)";
    return abort ? "exit record: on" : "exit record: on (abort is not hooked)";
}

} // namespace f1m::exit_record
