// The Windows half of the crash context (crash.hpp): a vectored exception handler, first in line, that on a hard fault
// writes the record to a file opened when it was installed and then lets the search go on, so the game's own crash
// report runs as before. The handler allocates nothing and takes no lock; it works in static buffers, under SEH.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <intrin.h>

#include <atomic>
#include <cstddef>

#include "crash.hpp"

namespace {

struct UnicodeString {
    USHORT length;
    USHORT maximum;
    PVOID buffer;
};

struct LdrEntry {
    LIST_ENTRY load_links;
    LIST_ENTRY memory_links;
    LIST_ENTRY init_links;
    PVOID base;
    PVOID entry;
    ULONG size;
    UnicodeString full_name;
    UnicodeString base_name;
};

static_assert(offsetof(LdrEntry, base) == 0x30, "LDR_DATA_TABLE_ENTRY.DllBase");
static_assert(offsetof(LdrEntry, size) == 0x40, "LDR_DATA_TABLE_ENTRY.SizeOfImage");
static_assert(offsetof(LdrEntry, base_name) == 0x58, "LDR_DATA_TABLE_ENTRY.BaseDllName");

constexpr size_t PEB_LDR = 0x18;
constexpr size_t LDR_LOAD_ORDER = 0x10;
constexpr size_t SCAN_BYTES = 0x4000;
constexpr int MODULE_WALK_CAP = 1024;

HANDLE g_file = INVALID_HANDLE_VALUE;
std::atomic<HANDLE> g_flag{INVALID_HANDLE_VALUE};
std::atomic<bool> g_busy{false};
std::atomic<f1m::crash::BlameExempt> g_exempt{nullptr};
std::atomic<int> g_flagged{0};
thread_local bool t_flagged = false;
f1m::crash::Fault g_fault;
char g_text[f1m::crash::TEXT_CAP];
std::atomic<uint64_t> g_damaged[f1m::crash::MAX_RECORDS];

bool watched(DWORD code)
{
    switch (code) {
    case EXCEPTION_ACCESS_VIOLATION:
    case EXCEPTION_IN_PAGE_ERROR:
    case EXCEPTION_ILLEGAL_INSTRUCTION:
    case EXCEPTION_PRIV_INSTRUCTION:
    case EXCEPTION_INT_DIVIDE_BY_ZERO:
    case EXCEPTION_ARRAY_BOUNDS_EXCEEDED:
    case EXCEPTION_STACK_OVERFLOW:
        return true;
    default:
        return false;
    }
}

const LIST_ENTRY *module_list()
{
    auto peb = reinterpret_cast<const uint8_t *>(__readgsqword(0x60));
    if (!peb)
        return nullptr;
    auto ldr = *reinterpret_cast<const uint8_t *const *>(peb + PEB_LDR);
    return ldr ? reinterpret_cast<const LIST_ENTRY *>(ldr + LDR_LOAD_ORDER) : nullptr;
}

} // namespace

namespace f1m::crash {

void place_of(uint64_t address, Place *out)
{
    out->address = address;
    out->base = 0;
    out->module[0] = 0;
    const LIST_ENTRY *head = module_list();
    if (!head)
        return;
    int walked = 0;
    for (const LIST_ENTRY *e = head->Flink; e && e != head && walked < MODULE_WALK_CAP; e = e->Flink, walked++) {
        auto *m = reinterpret_cast<const LdrEntry *>(e);
        auto base = reinterpret_cast<uint64_t>(m->base);
        if (address < base || address >= base + m->size)
            continue;
        out->base = base;
        auto *name = static_cast<const wchar_t *>(m->base_name.buffer);
        size_t n = m->base_name.length / sizeof(wchar_t);
        size_t i = 0;
        for (; name && i < n && i + 1 < MODULE_NAME; i++)
            out->module[i] = name[i] < 0x80 ? static_cast<char>(name[i]) : '?';
        out->module[i] = 0;
        return;
    }
}

} // namespace f1m::crash

namespace {

using f1m::crash::place_of;

bool read_byte(uint64_t at, uint8_t *byte, void *)
{
    *byte = *reinterpret_cast<const volatile uint8_t *>(at);
    return true;
}

void scan_stack(uint64_t rsp, f1m::crash::Fault *f)
{
    auto limit = __readgsqword(0x08);
    uint64_t end = rsp + SCAN_BYTES;
    if (limit && end > limit)
        end = limit;
    for (uint64_t at = rsp & ~uint64_t{7}; at + 8 <= end && f->frame_count < f1m::crash::MAX_FRAMES; at += 8) {
        uint64_t v = *reinterpret_cast<const volatile uint64_t *>(at);
        if (v < 0x10000 || v >= 0x800000000000ull)
            continue;
        f1m::crash::Place p;
        place_of(v, &p);
        if (!p.base || !f1m::crash::after_call(v, read_byte, nullptr))
            continue;
        f->frames[f->frame_count++] = p;
    }
}

// How many of the `n` bytes at `at` could be read, into `out`. Through ReadProcessMemory, which fails on an unmapped
// address: a load inside __try does not do, as clang's __try only catches a fault that comes out of a call.
size_t peek(uint64_t at, uint8_t *out, size_t n)
{
    size_t done = 0;
    while (done < n) {
        size_t part = 0x1000 - ((at + done) & 0xfff);
        part = part < n - done ? part : n - done;
        SIZE_T got = 0;
        if (!ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<const void *>(at + done), out + done, part, &got) ||
            got != part)
            break;
        done += part;
    }
    return done;
}

void capture(const EXCEPTION_POINTERS *p, f1m::crash::Fault *f)
{
    const EXCEPTION_RECORD *r = p->ExceptionRecord;
    const CONTEXT *c = p->ContextRecord;
    f->code = r->ExceptionCode;
    f->thread = GetCurrentThreadId();
    f->access = -1;
    f->target = 0;
    if ((r->ExceptionCode == EXCEPTION_ACCESS_VIOLATION || r->ExceptionCode == EXCEPTION_IN_PAGE_ERROR) &&
        r->NumberParameters >= 2) {
        f->access = static_cast<int>(r->ExceptionInformation[0]);
        f->target = r->ExceptionInformation[1];
    }
    const DWORD64 regs[16] = {c->Rax, c->Rcx, c->Rdx, c->Rbx, c->Rsp, c->Rbp, c->Rsi, c->Rdi,
                              c->R8,  c->R9,  c->R10, c->R11, c->R12, c->R13, c->R14, c->R15};
    for (size_t i = 0; i < 16; i++)
        f->regs[i] = regs[i];
    for (size_t i = 0; i < 16; i++) {
        f->peek_len[i] = 0;
        if (i == 4 || regs[i] < 0x10000 || regs[i] >= 0x800000000000ull)
            continue;
        f->peek_len[i] = static_cast<uint8_t>(peek(regs[i], f->peek[i], f1m::crash::PEEK_BYTES));
    }
    place_of(c->Rip, &f->rip);
    f->frame_count = 0;
    scan_stack(c->Rsp, f);
}

LONG CALLBACK on_exception(EXCEPTION_POINTERS *p)
{
    if (!p || !p->ExceptionRecord || !p->ContextRecord || !watched(p->ExceptionRecord->ExceptionCode) || g_busy.exchange(true))
        return EXCEPTION_CONTINUE_SEARCH;
    __try {
        const EXCEPTION_RECORD *rec = p->ExceptionRecord;
        uint64_t target = rec->NumberParameters >= 2 ? rec->ExceptionInformation[1] : 0;
        f1m::crash::BlameExempt exempt = g_exempt.load();
        if (HANDLE flag = g_flag.load(); flag != INVALID_HANDLE_VALUE && !f1m::crash::guarded(GetCurrentThreadId()) &&
                                         !(exempt && exempt(reinterpret_cast<uint64_t>(rec->ExceptionAddress), target))) {
            DWORD wrote = 0;
            LARGE_INTEGER start = {};
            SetFilePointerEx(flag, start, nullptr, FILE_BEGIN);
            WriteFile(flag, "1", 1, &wrote, nullptr);
            t_flagged = true;
            g_flagged.fetch_add(1);
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    __try {
        capture(p, &g_fault);
        size_t seq = 0;
        if (f1m::crash::admit(g_fault, f1m::crash::guarded(g_fault.thread), &seq) && g_file != INVALID_HANDLE_VALUE) {
            size_t n = f1m::crash::format(g_fault, f1m::crash::context(), seq, GetTickCount64(), g_text, sizeof g_text);
            DWORD wrote = 0;
            WriteFile(g_file, g_text, static_cast<DWORD>(n), &wrote, nullptr);
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    g_busy.store(false);
    return EXCEPTION_CONTINUE_SEARCH;
}

} // namespace

namespace f1m::crash {

void arm_fault_flag(const wchar_t *path)
{
    HANDLE h = CreateFileW(path, FILE_WRITE_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, CREATE_ALWAYS,
                           FILE_ATTRIBUTE_NORMAL, nullptr);
    g_flagged.store(0);
    HANDLE old = g_flag.exchange(h);
    if (old != INVALID_HANDLE_VALUE)
        CloseHandle(old);
}

void set_blame_exempt(BlameExempt exempt) { g_exempt.store(exempt); }

void retract_fault_flag()
{
    if (!t_flagged)
        return;
    t_flagged = false;
    if (g_flagged.fetch_sub(1) != 1)
        return;
    HANDLE flag = g_flag.load();
    LARGE_INTEGER start = {};
    if (flag != INVALID_HANDLE_VALUE && SetFilePointerEx(flag, start, nullptr, FILE_BEGIN))
        SetEndOfFile(flag);
}

void disarm_fault_flag(const wchar_t *path)
{
    HANDLE old = g_flag.exchange(INVALID_HANDLE_VALUE);
    if (old != INVALID_HANDLE_VALUE)
        CloseHandle(old);
    if (path)
        DeleteFileW(path);
}

void stack_from(uint64_t rsp, Fault *out)
{
    out->frame_count = 0;
    __try {
        scan_stack(rsp, out);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
}

void damaged_pointer(uint64_t rva, uint64_t value)
{
    if (g_file == INVALID_HANDLE_VALUE)
        return;
    for (auto &seen : g_damaged) {
        uint64_t held = 0;
        if (seen.compare_exchange_strong(held, rva)) {
            char line[160];
            size_t n = format_damaged(rva, value, line, sizeof line);
            DWORD wrote = 0;
            WriteFile(g_file, line, static_cast<DWORD>(n), &wrote, nullptr);
            return;
        }
        if (held == rva)
            return;
    }
}

bool install(const wchar_t *file, const wchar_t *previous)
{
    if (g_file != INVALID_HANDLE_VALUE || !file)
        return false;
    if (previous)
        MoveFileExW(file, previous, MOVEFILE_REPLACE_EXISTING);
    g_file = CreateFileW(file, FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, CREATE_ALWAYS,
                         FILE_ATTRIBUTE_NORMAL, nullptr);
    if (g_file == INVALID_HANDLE_VALUE)
        return false;
    static const char HEAD[] = "swofty std native crash context: one record per hard fault below; none means no fault was "
                               "seen this run\n\n";
    DWORD wrote = 0;
    WriteFile(g_file, HEAD, sizeof HEAD - 1, &wrote, nullptr);
    context().start_ms = GetTickCount64();
    return AddVectoredExceptionHandler(1, on_exception) != nullptr;
}

} // namespace f1m::crash
