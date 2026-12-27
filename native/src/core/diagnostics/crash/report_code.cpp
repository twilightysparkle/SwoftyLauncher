#include "core/diagnostics/crash/report_sections.hpp"

#include <algorithm>
#include <cstdio>
#include <cstring>

#include "core/diagnostics/crash/capture.hpp"
#include "core/diagnostics/crash/code_bytes_logic.hpp"
#include "core/diagnostics/crash/constants.hpp"
#include "core/diagnostics/crash/process.hpp"
#include "core/diagnostics/crash/report_writer.hpp"
#include "core/diagnostics/crash/symbolizer.hpp"

// The crash report's Game code section: the game's own code at the fault, of the function called last before it and of
// the functions on the stack, and whether each is still what the exe's file holds. It is the last section, after the
// minidump, so a slow disk holds up nothing else. Memory is read through ReadProcessMemory, which fails where a plain
// read would fault. The exe's file is opened at attach, so that the section itself only reads: nothing here allocates.
// SWOFTY_CRASH_CODE=0 leaves the section out.
namespace crash {

namespace {

namespace cb = code_bytes;

// The exe's file, open from attach on, and why there is nothing to compare with when there is not.
struct ExeFile {
    HANDLE file;
    const char *why;
    bool off;
    cb::Image image;
};

constinit ExeFile disk{};
constinit uint8_t in_memory[4096]{}, in_file[4096]{};

bool copy_memory(uintptr_t from, void *to, size_t n)
{
    SIZE_T got = 0;
    return ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<const void *>(from), to, n, &got) && got == n;
}

bool copy_file(uint64_t from, void *to, DWORD n)
{
    OVERLAPPED at{};
    at.Offset = DWORD(from);
    at.OffsetHigh = DWORD(from >> 32);
    DWORD got = 0;
    return ReadFile(disk.file, to, n, &got, &at) && got == n;
}

void compare(cb::Span s)
{
    const char *why = disk.why;
    static cb::Difference d;
    d.checked = d.bytes = d.first = 0;
    d.nrows = 0;
    for (uint32_t rva = s.from; !why && rva < s.to;) {
        uint32_t n = std::min<uint32_t>(s.to - rva, sizeof in_memory);
        uint64_t offset;
        if (!cb::file_offset(disk.image, rva, n, offset))
            why = "not all of it comes from the file";
        else if (!copy_file(offset, in_file, n))
            why = "the exe's file cannot be read";
        else if (!copy_memory(process.exe_base + rva, in_memory, n))
            why = "the code in memory cannot be read";
        else
            d.add(rva, in_memory, in_file, n);
        rva += n;
    }
    if (why) {
        report_writer.out.put("    matches the file on disk: not checked (%s)\n", why);
        return;
    }
    if (!d.bytes) {
        report_writer.out.put("    matches the file on disk: yes (%u bytes from base+0x%x)\n", d.checked, s.from);
        return;
    }
    report_writer.out.put("    matches the file on disk: no (%u of %u bytes from base+0x%x differ, the first at base+0x%x; the "
                          "launcher's and addons' own hooks change code too)\n",
                          d.bytes, d.checked, s.from, d.first);
    for (int i = 0; i < d.nrows; i++) {
        const cb::Difference::Row &r = d.rows[i];
        for (const uint8_t *b : {r.file, r.memory}) {
            report_writer.out.put("      %s base+0x%07x ", b == r.file ? "file  " : "memory", r.rva);
            for (int k = 0; k < r.n; k++)
                report_writer.out.put(" %02x", b[k]);
            report_writer.out.put("\n");
        }
    }
}

void show(cb::Span s, uint32_t mark)
{
    if (!copy_memory(process.exe_base + s.from, in_memory, s.size())) {
        report_writer.out.put("    the code in memory cannot be read\n");
        return;
    }
    for (uint32_t i = 0; i < s.size(); i += 16) {
        uint32_t rva = s.from + i;
        report_writer.out.put("    base+0x%07x%s", rva, rva <= mark && mark < rva + 16 ? ">" : " ");
        for (uint32_t k = i; k < std::min(i + 16, s.size()); k++)
            report_writer.out.put(" %02x", in_memory[k]);
        report_writer.out.put("\n");
    }
}

bool game_code(uintptr_t a)
{
    const Mod *m = modules.at(a);
    return m && m->base == process.exe_base && code_at(a);
}

struct Function {
    uint32_t begin, end;
};

// The function around a, or what is shown around it when the exe has no entry for it, as for a function that calls none.
Function function_at(uintptr_t a, bool start)
{
    DWORD64 base = 0;
    uint32_t rva = uint32_t(a - process.exe_base);
    auto f = RtlLookupFunctionEntry(a, &base, nullptr);
    if (f && base == process.exe_base && f->BeginAddress <= rva && rva < f->EndAddress)
        return {f->BeginAddress, f->EndAddress};
    uint32_t before = start ? 0 : std::min<uint32_t>(rva, 128);
    return {rva - before, uint32_t(std::min<uint64_t>(uint64_t(rva) + 128, process.exe_size))};
}

struct Shown {
    uint32_t begin[cb::FUNCTIONS];
    int n = 0;
};

void function(Shown &shown, const char *role, uintptr_t a, uintptr_t look, bool start)
{
    Function f = function_at(look, start);
    for (int i = 0; i < shown.n; i++)
        if (shown.begin[i] == f.begin)
            return;
    if (shown.n == cb::FUNCTIONS)
        return;
    shown.begin[shown.n++] = f.begin;
    char w[512];
    where_into(w, sizeof w, a, false);
    uint32_t at = uint32_t(look - process.exe_base);
    report_writer.out.put("  %s: %s, %u bytes from base+0x%x\n", role, w, f.end - f.begin, f.begin);
    compare(cb::window(f.begin, f.end, at, cb::COMPARED));
    show(cb::window(f.begin, f.end, at, cb::SHOWN), at);
}

// The function called last before the fault: the code right before the return address just below rsp is a direct call into
// the game's code, and rip follows that address closely in the same function. Windows leaves that slot alone when it raises
// the exception; Wine writes the saved CPU state over it at most stack positions, and then there is no such line.
uintptr_t called_last(const CONTEXT &c)
{
    uint64_t ret;
    uint8_t call[5];
    if (!copy_memory(c.Rsp - 8, &ret, sizeof ret))
        return 0;
    Function f = function_at(c.Rip, false);
    if (!cb::returned_from(ret, c.Rip, process.exe_base + f.begin, process.exe_base + f.end) ||
        !copy_memory(ret - sizeof call, call, sizeof call))
        return 0;
    uint64_t target = cb::direct_call(call, ret);
    return target && game_code(target) ? target : 0;
}

}

void open_exe_file()
{
    char v[16] = {0};
    GetEnvironmentVariableA("SWOFTY_CRASH_CODE", v, sizeof v);
    disk.off = !_stricmp(v, "off") || !strcmp(v, "0");
    if (disk.off)
        return;
    wchar_t path[MAX_PATH * 2];
    DWORD len = MAX_PATH * 2;
    disk.file = QueryFullProcessImageNameW(GetCurrentProcess(), 0, path, &len)
                    ? CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr,
                                  OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr)
                    : INVALID_HANDLE_VALUE;
    if (disk.file == INVALID_HANDLE_VALUE)
        disk.why = "the exe's file could not be opened";
    else if (!copy_file(0, in_file, sizeof in_file) || !cb::parse(in_file, sizeof in_file, disk.image))
        disk.why = "the exe file's headers could not be read";
    else if (disk.image.stamp != process.exe_stamp || disk.image.size != process.exe_size)
        disk.why = "the exe's file is another version";
    else if (disk.image.base != process.exe_base)
        disk.why = "the exe is loaded at another address than its file asks for";
}

void section_code(const Request &r)
{
    if (disk.off)
        return;
    bool prior = r.has_prior && !r.has_exception;
    const CONTEXT &c = prior ? r.prior.ctx : r.ctx;
    report_writer.out.put("\n== Game code at the fault and on the stack\n");
    Shown shown;
    if (game_code(c.Rip)) {
        function(shown, "at rip", c.Rip, c.Rip, false);
        if (uintptr_t last = prior ? 0 : called_last(c))
            function(shown, "called last before it", last, last, true);
    }
    // The thread of an earlier exception has run on since, over the stack it had then.
    if (!prior) {
        CONTEXT from = walk_from(r.has_exception ? &r.rec : nullptr, c, r.lo, r.hi);
        bool at_caller = from.Rip != c.Rip;
        walk(from, r.lo, r.hi, REPORT_FRAMES, [&](int i, const CONTEXT &frame) {
            if ((i || at_caller) && game_code(frame.Rip)) {
                char role[24];
                snprintf(role, sizeof role, "stack #%d", i);
                function(shown, role, frame.Rip, frame.Rip - 1, false);
            }
            return shown.n < cb::FUNCTIONS;
        });
    }
    if (!shown.n)
        report_writer.out.put("  none of it is the game's\n");
}

}
