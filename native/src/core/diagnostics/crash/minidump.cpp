#include "core/diagnostics/crash/minidump.hpp"

#include <cstdio>

#include "core/diagnostics/crash/crash_log.hpp"
#include "core/diagnostics/crash/fatal_paths.hpp"
#include "core/diagnostics/crash/constants.hpp"
#include "core/diagnostics/crash/report_writer.hpp"

namespace crash {

struct DumpBudget {
    DWORD tid;
    uint64_t stacks, cap;
    int dropped;
};

BOOL CALLBACK dump_callback(PVOID param, PMINIDUMP_CALLBACK_INPUT in, PMINIDUMP_CALLBACK_OUTPUT o)
{
    auto b = static_cast<DumpBudget *>(param);
    if (!in || !o)
        return TRUE;
    if (in->CallbackType == ThreadCallback && b->cap) {
        uint64_t size = in->Thread.StackEnd > in->Thread.StackBase ? in->Thread.StackEnd - in->Thread.StackBase : 0;
        if (in->Thread.ThreadId != b->tid && b->stacks + size > b->cap) {
            o->ThreadWriteFlags &= ~ULONG(ThreadWriteStack);
            b->dropped++;
        } else {
            b->stacks += size;
        }
    }
    return TRUE;
}

void minidump(Request &r)
{
    if (report_writer.dump_mode == DUMP_OFF) {
        snprintf(report_writer.dump_note, sizeof report_writer.dump_note, "not written (SWOFTY_CRASH_DUMP=off)");
        return;
    }
    if (!report_writer.write_dump) {
        snprintf(report_writer.dump_note, sizeof report_writer.dump_note, "not written: dbghelp.dll has no MiniDumpWriteDump");
        return;
    }
    if (r.loader_lock) {
        snprintf(report_writer.dump_note, sizeof report_writer.dump_note,
                 "not written: the reporting thread holds the loader lock, which the dump writer's thread needs");
        return;
    }
    HANDLE f = CreateFileW(report_writer.dump_path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ, nullptr, CREATE_ALWAYS,
                           FILE_ATTRIBUTE_NORMAL, nullptr);
    report_writer.dump_file = f;
    if (f == INVALID_HANDLE_VALUE) {
        snprintf(report_writer.dump_note, sizeof report_writer.dump_note, "not written: cannot create the file (error %lu)",
                 GetLastError());
        return;
    }
    EXCEPTION_RECORD rec{};
    alignas(16) CONTEXT ctx = r.ctx;
    DWORD tid = r.tid;
    if (r.has_exception) {
        rec = r.rec;
    } else if (r.has_prior) {
        rec = r.prior.rec;
        ctx = r.prior.ctx;
        tid = r.prior.tid;
    } else {
        rec.ExceptionCode = r.kind == K_EXIT ? CODE_EXIT : CODE_GAME_FATAL;
        rec.ExceptionAddress = reinterpret_cast<void *>(ctx.Rip);
        rec.NumberParameters = 1;
        rec.ExceptionInformation[0] = r.kind == K_FATAL && game_paths.heap_error.set ? ULONG_PTR(game_paths.heap_error.code) : 0;
    }
    EXCEPTION_POINTERS ptrs{&rec, &ctx};
    MINIDUMP_EXCEPTION_INFORMATION ex{tid, &ptrs, FALSE};
    MINIDUMP_USER_STREAM comment{CommentStreamA, ULONG(report_writer.out.kept ? report_writer.out.n : 0), report_writer.out.b};
    MINIDUMP_USER_STREAM_INFORMATION streams{comment.BufferSize ? 1ul : 0ul, &comment};
    DumpBudget budget{};
    MINIDUMP_CALLBACK_INFORMATION cb{dump_callback, &budget};
    bool full = report_writer.dump_mode == DUMP_FULL;
    DWORD t0 = GetTickCount(), err = 0;
    LARGE_INTEGER size{};
    int step = 0, dropped = 0;
    auto write = [&](HANDLE to, int at) {
        budget = {tid, 0, full ? 0 : at < 2 ? DUMP_STACKS : 1, 0};
        auto type = MINIDUMP_TYPE(MiniDumpWithThreadInfo | MiniDumpWithProcessThreadData | MiniDumpWithUnloadedModules |
                                  MiniDumpWithFullMemoryInfo |
                                  (full      ? MiniDumpWithFullMemory | MiniDumpWithHandleData
                                   : at == 0 ? MiniDumpWithIndirectlyReferencedMemory
                                             : MiniDumpNormal));
        BOOL ok = report_writer.write_dump(GetCurrentProcess(), GetCurrentProcessId(), to, type, &ex, &streams, &cb);
        err = ok ? 0 : GetLastError();
        LARGE_INTEGER written{};
        GetFileSizeEx(to, &written);
        CloseHandle(to);
        report_writer.dump_file = INVALID_HANDLE_VALUE;
        return ok ? written : LARGE_INTEGER{};
    };
    size = write(f, 0);
    if (!size.QuadPart) {
        DeleteFileW(report_writer.dump_path);
        snprintf(report_writer.dump_note, sizeof report_writer.dump_note, "MiniDumpWriteDump failed (error %lu)", err);
        return;
    }
    dropped = budget.dropped;
    // A dump too big to send is tried again smaller: first without the memory the stacks and registers point at, then
    // with the reporting thread's stack alone. Each try is a file of its own that replaces the dump only once it is
    // whole. A full dump is asked for by hand and stays as it is.
    swprintf(report_writer.part_path, sizeof report_writer.part_path / sizeof *report_writer.part_path, L"%ls.part",
             report_writer.dump_path);
    for (int at = 1; !full && at <= 2 && uint64_t(size.QuadPart) > DUMP_SEND_LIMIT; at++) {
        HANDLE part = CreateFileW(report_writer.part_path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ, nullptr, CREATE_ALWAYS,
                                  FILE_ATTRIBUTE_NORMAL, nullptr);
        if (part == INVALID_HANDLE_VALUE)
            break;
        report_writer.writing_part = true;
        report_writer.dump_file = part;
        LARGE_INTEGER smaller = write(part, at);
        if (smaller.QuadPart && smaller.QuadPart < size.QuadPart &&
            MoveFileExW(report_writer.part_path, report_writer.dump_path, MOVEFILE_REPLACE_EXISTING)) {
            size = smaller;
            step = at;
            dropped = budget.dropped;
        } else {
            DeleteFileW(report_writer.part_path);
        }
        report_writer.writing_part = false;
    }
    char name[64];
    WideCharToMultiByte(CP_UTF8, 0, wcsrchr(report_writer.dump_path, L'\\') + 1, -1, name, sizeof name, nullptr, nullptr);
    const char *what = full        ? "all memory"
                       : step == 0 ? "thread stacks and registers"
                       : step == 1 ? "thread stacks and registers, without the memory they point at to stay sendable"
                                   : "the reporting thread's stack alone to stay sendable";
    snprintf(report_writer.dump_note, sizeof report_writer.dump_note, "%s, %.1f MB, %s, written in %.1f s%s", name,
             double(size.QuadPart) / (1 << 20), what, double(GetTickCount() - t0) / 1000,
             dropped && step < 2
                 ? fmt("; %d thread stack(s) left out past the %llu MB budget", dropped, (unsigned long long)(DUMP_STACKS >> 20))
                       .c_str()
                 : "");
}

}
