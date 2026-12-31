#include "core/diagnostics/crash/report_writer.hpp"

#include <algorithm>
#include <cstdio>
#include <cstring>

#include "core/diagnostics/crash/capture.hpp"
#include "core/diagnostics/crash/crash_dir.hpp"
#include "core/diagnostics/crash/crash_log.hpp"
#include "core/diagnostics/crash/constants.hpp"
#include "core/diagnostics/crash/process.hpp"
#include "core/diagnostics/crash/report_sections.hpp"
#include "core/diagnostics/crash/symbolizer.hpp"

namespace crash {

ReportWriter report_writer;

void local_stamp(char *b, size_t n, bool file_name)
{
    SYSTEMTIME t;
    GetLocalTime(&t);
    snprintf(b, n, file_name ? "%04u%02u%02u-%02u%02u%02u" : "%04u-%02u-%02u %02u:%02u:%02u.%03u", t.wYear, t.wMonth, t.wDay,
             t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
}

bool create_report(const std::wstring &dir, const char *stamp)
{
    for (int i = 0; i < 100; i++) {
        snprintf(report_writer.report_name, sizeof report_writer.report_name - 4, i ? "crash-%s-%d" : "crash-%s", stamp, i + 1);
        wchar_t wname[64];
        MultiByteToWideChar(CP_UTF8, 0, report_writer.report_name, -1, wname, 64);
        swprintf(report_writer.report_path, MAX_PATH, L"%ls%ls.txt", dir.c_str(), wname);
        swprintf(report_writer.dump_path, MAX_PATH, L"%ls%ls.dmp", dir.c_str(), wname);
        report_writer.out.file = CreateFileW(report_writer.report_path, GENERIC_WRITE, FILE_SHARE_READ, nullptr, CREATE_NEW,
                                             FILE_ATTRIBUTE_NORMAL, nullptr);
        if (report_writer.out.file != INVALID_HANDLE_VALUE)
            return true;
        if (GetLastError() != ERROR_FILE_EXISTS)
            return false;
    }
    return false;
}

std::string narrow(const std::wstring &w)
{
    char b[MAX_PATH * 3];
    int n = WideCharToMultiByte(CP_UTF8, 0, w.c_str(), -1, b, sizeof b, nullptr, nullptr);
    return n > 0 ? std::string(b, n - 1) : std::string();
}

void report_names()
{
    char stamp[32];
    local_stamp(stamp, sizeof stamp, true);
    DWORD refused = 0;
    report_writer.crash_dir = process.swofty_dir;
    if (!create_report(report_writer.crash_dir, stamp)) {
        refused = GetLastError();
        std::wstring other = crash_dir::fallback(data_folder());
        if (!other.empty()) {
            CreateDirectoryW(other.c_str(), nullptr);
            if (create_report(other, stamp))
                report_writer.crash_dir = other;
        }
    }
    strcat(report_writer.report_name, ".txt");
    snprintf(report_writer.report_where, sizeof report_writer.report_where, "%s",
             crash_dir::logged(narrow(report_writer.crash_dir), narrow(process.swofty_dir), report_writer.report_name).c_str());
    if (report_writer.crash_dir != process.swofty_dir)
        cl("[crash] the game folder refused the crash report (error %lu); it goes to the data folder", refused);
}

static bool create_early(const std::wstring &dir, const char *stamp)
{
    EarlyReport &early = report_writer.early;
    char name[64];
    for (int i = 0; i < 100; i++) {
        snprintf(name, sizeof name, i ? "jump-%s-%d.txt" : "jump-%s.txt", stamp, i + 1);
        swprintf(early.path, MAX_PATH, L"%ls%hs", dir.c_str(), name);
        report_writer.out.file =
            CreateFileW(early.path, GENERIC_WRITE, FILE_SHARE_READ, nullptr, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (report_writer.out.file != INVALID_HANDLE_VALUE) {
            snprintf(early.where, sizeof early.where, "%s",
                     crash_dir::logged(narrow(dir), narrow(process.swofty_dir), name).c_str());
            return true;
        }
        if (GetLastError() != ERROR_FILE_EXISTS)
            break;
    }
    early.path[0] = 0;
    return false;
}

static bool writing_early() { return report_writer.current == &report_writer.early.req; }

// The early report has its own few steps, and gives way to a crash report that is waiting for the writer.
static bool skips(LONG step) { return writing_early() && (!STEPS[step].early || (report_writer.claimed && step != CLOSE_STEP)); }

void run_steps()
{
    while (report_writer.step_at < NSTEPS) {
        if (!skips(report_writer.step_at))
            STEPS[report_writer.step_at].run(*report_writer.current);
        report_writer.out.flush();
        report_writer.step_at = report_writer.step_at + 1;
    }
}

void write_report()
{
    Request &r = report_writer.req;
    report_writer.current = &r;
    if (r.handed)
        settle_handed(r);
    InterlockedExchange(&report_writer.writing, 1);
    cl("[crash] writing a crash report: %s", r.reason);
    modules.snapshot();
    report_names();
    report_writer.out.n = report_writer.out.written = 0;
    report_writer.out.kept = true;
    report_writer.step_at = 0;
    run_steps();
    InterlockedExchange(&report_writer.writing, 0);
}

void write_early()
{
    EarlyReport &early = report_writer.early;
    report_writer.current = &early.req;
    if (report_writer.claimed)
        return;
    InterlockedExchange(&report_writer.writing, 1);
    modules.snapshot();
    char stamp[32];
    local_stamp(stamp, sizeof stamp, true);
    std::wstring other = crash_dir::fallback(data_folder());
    bool created = create_early(process.swofty_dir, stamp);
    if (!created && !other.empty()) {
        CreateDirectoryW(other.c_str(), nullptr);
        created = create_early(other, stamp);
    }
    if (!created) {
        cl("[crash] no early report of the jump: its file could not be created (error %lu)", GetLastError());
        return;
    }
    report_writer.out.n = report_writer.out.written = 0;
    report_writer.out.kept = true;
    report_writer.step_at = 0;
    run_steps();
}

void drop_early()
{
    EarlyReport &early = report_writer.early;
    if (!early.path[0])
        return;
    if (DeleteFileW(early.path))
        cl("[crash] the early report %s goes, this process's crash report replaces it", early.where);
    early.path[0] = 0;
}

static void finish()
{
    InterlockedExchange(&report_writer.writing, 0);
    if (writing_early()) {
        report_writer.current = nullptr;
        report_writer.writer_faults = 0;
        if (report_writer.early.path[0])
            cl("[crash] early report %s: %s", report_writer.early.where, report_writer.early.req.reason);
        SetEvent(report_writer.early.done_event);
        return;
    }
    SetEvent(report_writer.text_event);
    SetEvent(report_writer.done_event);
}

[[noreturn]] void writer_loop()
{
    for (;;) {
        HANDLE go[] = {report_writer.go_event, report_writer.early.go_event};
        if (WaitForMultipleObjects(report_writer.early.go_event ? 2 : 1, go, FALSE, INFINITE) == WAIT_OBJECT_0 + 1)
            write_early();
        else
            write_report();
        finish();
    }
}

/* Entered in place of the faulting instruction, on a clean part of the writer's own stack. A thread
   the Threads section had suspended is resumed and a half-written minidump is dropped; the report
   notes what faulted where and goes on with the next step. */
[[noreturn]] void writer_resume()
{
    if (HANDLE h = report_writer.suspended) {
        report_writer.suspended = nullptr;
        ResumeThread(h);
        CloseHandle(h);
    }
    LONG step = report_writer.step_at, n = InterlockedIncrement(&report_writer.writer_faults);
    if (step == DUMP_STEP && report_writer.dump_file != INVALID_HANDLE_VALUE) {
        CloseHandle(report_writer.dump_file);
        report_writer.dump_file = INVALID_HANDLE_VALUE;
        if (report_writer.writing_part) {
            DeleteFileW(report_writer.part_path);
            report_writer.out.put("\n== Minidump\n  the writer faulted writing a smaller one; the first is kept\n");
        } else {
            DeleteFileW(report_writer.dump_path);
            report_writer.out.put("\n== Minidump\n  not written: the writer faulted while writing it\n");
        }
        report_writer.writing_part = false;
    }
    char w[512];
    where_into(w, sizeof w, report_writer.fault_ip, false);
    report_writer.out.put("\n[%s is cut short: the writer hit %s (0x%08lx) at %s]\n", STEPS[step].name,
                          code_name(report_writer.fault_code), report_writer.fault_code, w);
    report_writer.out.flush();
    cl("[crash] the crash report writer hit %s (0x%08lx) at %s in %s of %s; %s", code_name(report_writer.fault_code),
       report_writer.fault_code, w, STEPS[step].name, writing_early() ? report_writer.early.where : report_writer.report_where,
       n >= MAX_WRITER_FAULTS ? "too many faults, the report ends here" : "it goes on with the next step");
    report_writer.step_at = n >= MAX_WRITER_FAULTS ? std::max(step + 1, CLOSE_STEP) : step + 1;
    run_steps();
    finish();
    writer_loop();
}

/* A fatal-class fault on the writer thread while it writes moves it to writer_resume instead of
   ending the process. veh checks it first, before any other handler; a breakpoint is checked last
   (last_chance), since other code plants int3 hooks in APIs the writer calls (the offline hook does in
   GetModuleFileNameW) and its own handler takes those. */
bool writer_fault(EXCEPTION_POINTERS *e, bool breakpoint)
{
    if (!report_writer.writing || GetCurrentThreadId() != report_writer.writer_tid || !report_writer.writer_stack_top)
        return false;
    DWORD code = e->ExceptionRecord->ExceptionCode;
    if (breakpoint ? code != EXCEPTION_BREAKPOINT : !fatal(code))
        return false;
    report_writer.fault_code = code;
    report_writer.fault_ip = reinterpret_cast<uintptr_t>(e->ExceptionRecord->ExceptionAddress);
    e->ContextRecord->Rip = reinterpret_cast<DWORD64>(&writer_resume);
    e->ContextRecord->Rsp = ((report_writer.writer_stack_top - 0x4000) & ~0xfull) - 8;
    return true;
}

LONG CALLBACK last_chance(EXCEPTION_POINTERS *e)
{
    return writer_fault(e, true) ? EXCEPTION_CONTINUE_EXECUTION : EXCEPTION_CONTINUE_SEARCH;
}

DWORD WINAPI writer_main(void *)
{
    uintptr_t lo;
    stack_bounds(lo, report_writer.writer_stack_top);
    writer_loop();
}

void prune(const std::wstring &dir, const wchar_t *pattern, int keep)
{
    std::vector<std::wstring> names;
    WIN32_FIND_DATAW fd;
    HANDLE h = FindFirstFileW((dir + pattern).c_str(), &fd);
    if (h == INVALID_HANDLE_VALUE)
        return;
    do
        names.push_back(fd.cFileName);
    while (FindNextFileW(h, &fd));
    FindClose(h);
    std::sort(names.begin(), names.end());
    for (size_t i = 0; i + keep < names.size(); i++)
        DeleteFileW((dir + names[i]).c_str());
}

}
