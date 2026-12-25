// Test for src/loader/alog.h, the loader.log writer: every line of a burst reaches the file in order, and with a file
// that takes no more once the writer runs (a pipe nobody reads, as a drive that hangs) no caller waits long, the
// lines without room are counted and the crash lines still get out. native/test/run_alog_test.sh builds and runs it.
#include "../src/loader/alog.h"

#include <cstdlib>
#include <string>
#include <thread>
#include <vector>

static int failed = 0;
static void expect(bool ok, const char *what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static bool push(const char *body)
{
    FILETIME now;
    GetSystemTimeAsFileTime(&now);
    return alog_push(body, unsigned(strlen(body)), &now, GetCurrentThreadId());
}

static std::string read_all(HANDLE h)
{
    static char b[1 << 16];
    std::string s;
    DWORD got = 0;
    while (ReadFile(h, b, sizeof b, &got, nullptr) && got)
        s.append(b, got);
    return s;
}

// How many "line <i>" are in s, or -1 when they are out of order.
static int lines_in_order(const std::string &s)
{
    int n = 0;
    long last = -1;
    for (size_t at = s.find("] line "); at != std::string::npos; at = s.find("] line ", at + 1)) {
        long i = strtol(s.c_str() + at + 7, nullptr, 10);
        if (i <= last)
            return -1;
        last = i;
        n++;
    }
    return n;
}

static HANDLE temp_file(const wchar_t *name)
{
    wchar_t path[MAX_PATH];
    GetTempPathW(MAX_PATH - 32, path);
    wcscat(path, name);
    return CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, nullptr);
}

static std::string stop_and_read(HANDLE h)
{
    alog_stop();
    SetFilePointer(h, 0, nullptr, FILE_BEGIN);
    std::string s = read_all(h);
    CloseHandle(h);
    return s;
}

static void wait_for_the_writer()
{
    while (!alog_state.started)
        Sleep(1);
}

static void burst()
{
    alog_state = Alog{};
    HANDLE h = temp_file(L"swofty-alog-burst.log");
    expect(alog_start(h), "the writer starts");
    char b[64];
    const int N = 50000;
    for (int i = 0; i < N; i++) {
        snprintf(b, sizeof b, "line %d", i);
        push(b);
    }
    push("[crash] report");
    alog_flush();
    expect(alog_state.flushed == alog_state.head, "a flush returns with every line written");
    expect(!alog_state.dropped, "a healthy drive drops no line of a burst");
    std::string s = stop_and_read(h);
    expect(lines_in_order(s) == N && s.find("] [crash] report") != std::string::npos, "every line is in the file, in order");
}

static void dead_writer()
{
    alog_state = Alog{};
    HANDLE h = temp_file(L"swofty-alog-dead.log");
    alog_start(h);
    // A thread killed while it starts can keep the loader lock, and no thread starts after that.
    wait_for_the_writer();
    push("line 0");
    alog_flush();
    EnterCriticalSection(&alog_state.drain_lock);
    TerminateThread(alog_state.thread, 0);
    WaitForSingleObject(alog_state.thread, INFINITE);
    LeaveCriticalSection(&alog_state.drain_lock);
    char b[64];
    bool all = true;
    for (int i = 1; i < 3000; i++) {
        snprintf(b, sizeof b, "line %d", i);
        all = push(b) && all;
    }
    alog_flush();
    std::string s = stop_and_read(h);
    expect(all && lines_in_order(s) == 3000, "with the writer gone the callers write the lines themselves");
}

static void hang_once_the_writer_runs()
{
    alog_state = Alog{};
    const wchar_t *name = L"\\\\.\\pipe\\swofty-alog-test";
    HANDLE in = CreateNamedPipeW(name, PIPE_ACCESS_INBOUND, PIPE_TYPE_BYTE | PIPE_WAIT, 1, 512, 512, 0, nullptr);
    HANDLE out = CreateFileW(name, GENERIC_WRITE, 0, nullptr, OPEN_EXISTING, 0, nullptr);
    expect(in != INVALID_HANDLE_VALUE && out != INVALID_HANDLE_VALUE, "the pipe opens");
    alog_start(out);
    // Not covered: before the writer runs a full queue is written by the caller, who hangs with the drive himself.
    wait_for_the_writer();
    char b[128];
    const int N = 5000;
    ULONGLONG began = GetTickCount64();
    for (int i = 0; i < N; i++) {
        snprintf(b, sizeof b, "line %d of a log whose drive does not answer, with some more text to fill the pipe", i);
        push(b);
    }
    ULONGLONG took = GetTickCount64() - began;
    printf("      %d lines in %llu ms, %ld dropped\n", N, took, alog_state.dropped);
    expect(took < 1500, "the callers wait briefly once, not for every line");
    const int dropped = int(alog_state.dropped);
    expect(dropped > 0, "the lines without room are counted");
    began = GetTickCount64();
    for (int i = 0; i < 20; i++) {
        push("[crash] the report");
        alog_flush();
    }
    took = GetTickCount64() - began;
    printf("      20 crash lines in %llu ms\n", took);
    expect(took < 1500, "the crash lines have a time limit");
    expect(int(alog_state.dropped) == dropped, "and a place of their own in the queue");
    std::string s;
    std::thread reader([&] { s = read_all(in); });
    alog_flush();
    ULONGLONG until = GetTickCount64() + 10000;
    while (alog_state.flushed != alog_state.head && GetTickCount64() < until)
        Sleep(10);
    push("line 100000");
    alog_flush();
    alog_stop();
    CloseHandle(out);
    reader.join();
    CloseHandle(in);
    int crash = 0;
    for (size_t at = s.find("[crash] the report"); at != std::string::npos; at = s.find("[crash] the report", at + 1))
        crash++;
    expect(crash == 20, "every crash line gets out once the drive answers");
    expect(lines_in_order(s) == N - dropped + 1, "so do the lines that were kept, and the ones after");
    snprintf(b, sizeof b, "log: %d line(s) dropped", dropped);
    expect(s.find(b) != std::string::npos, "the log says how many are missing");
}

int main()
{
    setvbuf(stdout, nullptr, _IONBF, 0);
    burst();
    dead_writer();
    hang_once_the_writer_runs();
    if (failed) {
        printf("%d check(s) failed\n", failed);
        return 1;
    }
    printf("alog: all checks passed\n");
    return 0;
}
