#include "core/diagnostics/load_stall_logic.hpp"
#include "core/diagnostics/crash/capture.hpp"
#include "core/diagnostics/crash/exit_logic.hpp"
#include "core/diagnostics/crash/stall_report.hpp"
#include "core/diagnostics/frozen_notice.hpp"
#include "core/diagnostics/graphics_heap.hpp"
#include "core/diagnostics/loader_lock_watch.hpp"
#include "core/diagnostics/session_freeze.hpp"
#include "core/diagnostics/session_freeze_logic.hpp"
#include "core/diagnostics/start_watch_logic.hpp"
#include "core/diagnostics/steps.hpp"
#include "core/diagnostics/window_watch_logic.hpp"
#include "core/frontend/view_state.hpp"
#include "core/render/d3d12_hooks.hpp"
#include "core/diagnostics/race_watch.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>

// Load-stall watchdog. A load that stops moving (1.9.9: a Time Trial at Suzuka sat on loading_transitions for three
// minutes after "State launch exited", rendering at 242 fps, with no StateLoadSession) leaves nothing in the log, so
// this thread checks every second whether a load has stopped (load_stall_logic.hpp) and asks the crash code for a
// report: every thread's stack, unwound with the modules' exception data, to loader.log and to swofty\stall-<time>.txt
// beside the crash reports (crash.cpp, runtime::stall_report). The watch's lock is never held while the report runs.
//
// The game's own hang signals wake the thread at once (load_stall_signal): the game log's deadlock WARN, seen by
// crash.cpp's log tap on the thread that logs it, and the boot watchdog grace holding the game's kill, on the game's
// watchdog thread. Those threads only store the time in an atomic and set an event; the report runs here.
//
// The same thread writes a report per boot when StateFrontendWorld has been entered for 60 s without StateIntro
// and a second one 30 s later (FrontendStall in load_stall_logic.hpp; SWOFTY_FRONTEND_STALL_MS shortens the 60 s for
// tests). SWOFTY_STALL_SAMPLES=0 leaves out the second one and every report's later thread samples.
//
// It also reports a session that froze (session_freeze_logic.hpp): no frame, or a physics update that has not come back,
// for 6 s while StateSession runs. SWOFTY_SESSION_FREEZE=0 turns that off, SWOFTY_SESSION_FREEZE_MS sets the 6 s, and
// the test-only SWOFTY_TEST_SESSION_FREEZE=<seconds> holds the frame tick that long, once, 20 s into a session.
//
// A front end scene change that stays pending has reports of its own (scene_change_logic.hpp): the game's warnings can
// spend both of the stall's reports before the object it waits for exists.
//
// Between its reports it also decides when the player is told that the game has frozen (frozen_notice.cpp).
//
// And it logs the game window's changes: in front or not, minimised, place and size (window_watch_logic.hpp).
//
// While the game starts it logs a window that has stopped answering Windows, and writes swofty\not_responding.json for
// the launcher while that lasts (start_watch_logic.hpp). SWOFTY_START_WATCH=0 turns that off.
//
// A second thread watches the loader lock and asks for the same report when one thread keeps it
// (loader_lock_watch_logic.hpp).
//
// SWOFTY_LOAD_STALL=0 turns it all off; SWOFTY_LOAD_STALL_MS sets the loading-screen threshold (tests). The test-only
// SWOFTY_TEST_LOAD_STALL=<seconds> holds the first game thread that moves a flow to Exiting on a loading screen other
// than the boot's splash_transition outside a session load, which is where the 1.9.9 load stopped, for that long;
// with SWOFTY_TEST_LOAD_STALL_AT=<flow> it holds the first thread that moves that flow to Entering instead
// (StateSession: where the 1.9.x first-session loads hang until the game logs its deadlock WARN).
// SWOFTY_TEST_LOAD_STALL_REPORT=1 writes one report at once, before setup returns (the Wine test).

namespace {

namespace ls = runtime::load_stall;

std::mutex lock;
ls::Watch watch;
ls::FrontendStall boot_front;
namespace sf = runtime::session_freeze;
sf::Watch freeze;
bool freeze_on = false;
bool start_on = false;
std::atomic<bool> started{false};
std::atomic<bool> in_session{false};
uint64_t freeze_hold_ms = 0;
std::atomic<uint64_t> freeze_hold_at{0};
uint64_t frontend_ms = ls::kFrontendMs;
std::atomic<bool> armed{false};
uint64_t test_hold_ms = 0;
char test_hold_at[ls::kName];
std::atomic<bool> test_held{false};
std::atomic<DWORD> test_thread{0};
HANDLE wake;
std::atomic<uint64_t> signal_at[ls::kTriggers];
std::atomic<uint64_t> signal_ms[ls::kTriggers];

uint64_t env_number(const char *name, uint64_t fallback)
{
    char v[32] = {};
    DWORD n = GetEnvironmentVariableA(name, v, sizeof v);
    if (!n || n >= sizeof v)
        return fallback;
    char *end = nullptr;
    unsigned long long x = std::strtoull(v, &end, 10);
    return end && end != v && !*end ? uint64_t(x) : fallback;
}

__attribute__((noinline)) void load_stall_test_hold(uint64_t ms)
{
    HANDLE never = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    ULONGLONG until = GetTickCount64() + ms;
    for (ULONGLONG now = GetTickCount64(); now < until; now = GetTickCount64()) {
        DWORD step = DWORD(std::min<ULONGLONG>(until - now, 1000));
        if (never)
            WaitForSingleObject(never, step);
        else
            Sleep(step);
    }
    if (never)
        CloseHandle(never);
}

HANDLE test_report_done;

DWORD front_process()
{
    HWND front = GetForegroundWindow();
    DWORD pid = 0;
    if (front)
        GetWindowThreadProcessId(front, &pid);
    return pid;
}

// The watch's lines and the loading screen view models'. Call with `lock` held.
size_t describe(char *out, size_t cap, uint64_t now)
{
    size_t n = watch.describe(out, cap, now);
    return n + 1 < cap ? n + runtime::loading_view_report(out + n, cap - n) : n;
}

sf::Look look_at_session()
{
    DWORD front = front_process();
    sf::Look l = sf::look(sf::beats, GetTickCount64(), front, GetCurrentProcessId());
    l.paused = frontend::view::pause_reasons() != 0;
    l.debugger = IsDebuggerPresent() != FALSE;
    exit_logic::Exit e{};
    e.now_ms = l.now;
    e.close_ms = crash::capture.close_ms;
    l.closing = exit_logic::window_closing(e);
    return l;
}

bool session_frozen(char *why, size_t why_cap, char *state, size_t state_cap, int &index)
{
    sf::Look l = look_at_session();
    std::lock_guard<std::mutex> g(lock);
    l.loading = watch.in_loading_screen();
    sf::Due d = freeze.poll(l);
    if (d.held_back)
        swofty::log("[stall] session freeze watch: no frame or physics update for %.1f s and no report, the game's window "
                    "was not in front when they stopped",
                    double(d.silent_ms) / 1000);
    if (!d.what)
        return false;
    index = d.index;
    sf::headline(d, why, why_cap);
    size_t n = freeze.describe(l, state, state_cap);
    describe(state + n, state_cap - n, l.now);
    return true;
}

void look_at_window()
{
    static runtime::window_watch::Watch seen;
    HWND wnd = render::d3d12::game_window();
    RECT r{};
    if (!wnd || !GetWindowRect(wnd, &r))
        return;
    runtime::window_watch::Look l;
    l.front = GetForegroundWindow() == wnd;
    l.minimised = IsIconic(wnd) != FALSE;
    l.framed = (GetWindowLongPtrW(wnd, GWL_STYLE) & WS_CAPTION) == WS_CAPTION;
    l.x = r.left, l.y = r.top, l.width = r.right - r.left, l.height = r.bottom - r.top;
    char line[256];
    if (seen.line(l, line, sizeof line))
        swofty::log("%s", line);
}

BOOL CALLBACK own_window(HWND wnd, LPARAM found)
{
    DWORD pid = 0;
    GetWindowThreadProcessId(wnd, &pid);
    if (pid != GetCurrentProcessId() || !IsWindowVisible(wnd) || GetWindow(wnd, GW_OWNER))
        return TRUE;
    *reinterpret_cast<HWND *>(found) = wnd;
    return FALSE;
}

std::wstring not_responding_file() { return runtime::swofty_root() + L"not_responding.json"; }

// The launcher reads only how fresh the file is, so it is written again while the window stays silent.
void tell_silent(bool silent, uint64_t now)
{
    constexpr uint64_t AGAIN_MS = 750;
    static bool told = false;
    static uint64_t wrote = 0;
    if (silent) {
        if (told && now - wrote < AGAIN_MS)
            return;
        HANDLE f = CreateFileW(not_responding_file().c_str(), GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_DELETE, nullptr,
                               CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (f != INVALID_HANDLE_VALUE) {
            DWORD n = 0;
            WriteFile(f, "{}\n", 3, &n, nullptr);
            CloseHandle(f);
        }
        told = true;
        wrote = now;
    } else if (told) {
        told = false;
        DeleteFileW(not_responding_file().c_str());
    }
}

double seconds_since_process_start()
{
    FILETIME created{}, exited, kernel, user, now{};
    if (!GetProcessTimes(GetCurrentProcess(), &created, &exited, &kernel, &user))
        return 0;
    GetSystemTimeAsFileTime(&now);
    auto ticks = [](const FILETIME &t) { return (uint64_t(t.dwHighDateTime) << 32) | t.dwLowDateTime; };
    return double(ticks(now) - ticks(created)) / 1e7;
}

// Sends the window nothing and takes no lock of the game's threads, which a frozen game may hold.
void look_at_start()
{
    namespace sw = runtime::start_watch;
    static sw::Watch start;
    if (!start_on || start.over())
        return;
    static uint64_t menu_at;
    const uint64_t now = GetTickCount64();
    if (!menu_at && started.load(std::memory_order_relaxed))
        menu_at = now;
    const bool due = sw::watch_due(in_session.load(std::memory_order_relaxed), menu_at, now);
    // The start's longest silence can come before the first Present, which is what names the game's window.
    HWND wnd = render::d3d12::game_window();
    const bool presented = wnd != nullptr;
    if (!wnd)
        EnumWindows(own_window, reinterpret_cast<LPARAM>(&wnd));
    // Until there is a window Windows has nothing to call not responding, so no line says nothing about that time.
    static bool had_window;
    if (wnd && !had_window) {
        had_window = true;
        swofty::log("[start] the game window watch has a window from %.1f s after the process started",
                    seconds_since_process_start());
    }
    sw::Look l;
    l.now = now;
    if (wnd) {
        l.presented = presented;
        l.window = true;
        l.hung = IsHungAppWindow(wnd) != FALSE;
        l.front = GetForegroundWindow() == wnd;
        DWORD thread = GetWindowThreadProcessId(wnd, nullptr);
        if (render::d3d12::thread_in_present(thread, l.now, l.place_ms))
            l.place = sw::Place::present;
        else if (render::d3d12::thread_in_paint(thread, l.now, l.place_ms))
            l.place = sw::Place::paint;
    }
    char after[128];
    if (wnd && perf::last_ran(after, sizeof after))
        l.after = after;
    char line[480];
    if (start.line(l, line, sizeof line))
        swofty::log("%s", line);
    if (start.finish(due, now, line, sizeof line))
        swofty::log("%s", line);
    tell_silent(wnd && !due && start.tell(now), now);
}

// A second until the next look at the load, or less when a signal wakes the thread. A short silence of the window during
// the start is only seen by looking more often.
void wait_for_next()
{
    constexpr DWORD STEP_MS = 250;
    for (int i = 0; i < 4; i++) {
        if (i)
            look_at_start();
        if (!wake)
            Sleep(STEP_MS);
        else if (WaitForSingleObject(wake, STEP_MS) == WAIT_OBJECT_0)
            return;
    }
}

void tell_frozen(bool reported)
{
    if (reported)
        runtime::frozen_notice::busy();
    sf::Look l = look_at_session();
    bool race, loading;
    {
        std::lock_guard<std::mutex> g(lock);
        loading = watch.in_loading_screen();
        race = freeze.running() && !loading;
    }
    runtime::frozen_notice::poll(l, race, loading);
}

DWORD WINAPI loop(void *)
{
    static char state[8192];
    static char why[512];
    runtime::stall_report_arm();
    if (test_report_done) {
        {
            std::lock_guard<std::mutex> g(lock);
            describe(state, sizeof state, GetTickCount64());
        }
        runtime::team_hq_poll();
        runtime::stall_report(1, 1, "test: SWOFTY_TEST_LOAD_STALL_REPORT asked for this report", state);
        SetEvent(test_report_done);
    }
    for (;;) {
        wait_for_next();
        look_at_window();
        look_at_start();
        runtime::team_hq_poll();
        runtime::graphics_heap_poll();
        runtime::spare_heap_poll();
        ls::Due d;
        int front = 0, front_max = 0;
        uint64_t front_for = 0;
        {
            std::lock_guard<std::mutex> g(lock);
            if (const uint64_t at = GetTickCount64(); boot_front.due(at, frontend_ms)) {
                front = boot_front.reports;
                front_max = boot_front.max;
                front_for = at - boot_front.since;
            }
            for (uint32_t k = 0; k < ls::kTriggers; k++)
                if (uint64_t at = signal_at[k].exchange(0))
                    watch.game(k, at, signal_ms[k].load());
            uint64_t now = GetTickCount64();
            d = watch.poll(now);
            if (d.report) {
                size_t n = describe(state, sizeof state, now);
                if (DWORD t = test_thread.load())
                    std::snprintf(state + n, sizeof state - n,
                                  "test: SWOFTY_TEST_LOAD_STALL is holding thread %lu in load_stall_test_hold\n",
                                  (unsigned long)t);
                ls::headline(d, why, sizeof why);
            }
        }
        if (d.report)
            runtime::stall_report(d.index, ls::kReportsPerStall, why, state);
        if (front) {
            swofty::log("[stall] the front end has been in StateFrontendWorld for %.1f s without the title (StateIntro)",
                        double(front_for) / 1000);
            std::snprintf(why, sizeof why,
                          "the front end has been in StateFrontendWorld for %.1f s and StateIntro (the title) has not followed",
                          double(front_for) / 1000);
            std::snprintf(state, sizeof state, "frontend: StateFrontendWorld entered, no StateIntro after %llu ms\n",
                          (unsigned long long)front_for);
            runtime::stall_report(front, front_max, why, state);
        }
        int late_index = 0, late_max = 0;
        bool in_session;
        {
            std::lock_guard<std::mutex> g(lock);
            in_session = freeze.running() || watch.session_flow();
        }
        bool late = runtime::scene_change_due(in_session, why, sizeof why, late_index, late_max);
        if (late) {
            {
                std::lock_guard<std::mutex> g(lock);
                describe(state, sizeof state, GetTickCount64());
            }
            late = runtime::stall_report(late_index, late_max, why, state);
            if (late)
                runtime::scene_change_taken();
        }
        int index = 0;
        bool froze = freeze_on && session_frozen(why, sizeof why, state, sizeof state, index);
        if (froze)
            runtime::stall_report(index, sf::kMaxReports, why, state);
        tell_frozen(d.report || front || late || froze);
        bool loading;
        {
            std::lock_guard<std::mutex> g(lock);
            loading = watch.in_loading_screen();
        }
        runtime::finish_stall_poll(loading);
    }
}

}

namespace runtime {

constinit session_freeze::Beats session_freeze::beats{};

void session_freeze::frame()
{
    uint64_t now = GetTickCount64();
    beats.frame(now);
    if (!beats.hold.load(std::memory_order_relaxed) || now < freeze_hold_at.load() || !beats.hold.exchange(false))
        return;
    uint64_t ms = freeze_hold_ms;
    freeze_hold_ms = 0;
    swofty::log("[stall] test: SWOFTY_TEST_SESSION_FREEZE holds the frame tick on thread %lu for %llu s",
                (unsigned long)GetCurrentThreadId(), (unsigned long long)(ms / 1000));
    load_stall_test_hold(ms);
}

void load_stall_signal(uint32_t trigger, uint64_t detail_ms)
{
    if (trigger >= ls::kTriggers || !armed.load(std::memory_order_relaxed))
        return;
    signal_ms[trigger].store(detail_ms);
    uint64_t none = 0;
    if (signal_at[trigger].compare_exchange_strong(none, GetTickCount64()) && wake)
        SetEvent(wake);
}

void load_stall_game_line(const char *line)
{
    race_watch_game_line(line);
    if (ls::game_deadlock_line(line))
        load_stall_signal(ls::GameDeadlock, 0);
    else
        team_hq_game_line(line);
}

void load_stall_describe(char *out, size_t cap)
{
    if (!armed.load(std::memory_order_relaxed)) {
        std::snprintf(out, cap, "flows and newest screen: not recorded (the load-stall watch is not running)\n");
        return;
    }
    std::lock_guard<std::mutex> g(lock);
    watch.describe(out, cap, GetTickCount64());
}

void load_stall_flow(uint32_t hash, uint32_t to, const char *name)
{
    race_watch_flow(hash, to, name);
    if (!armed.load(std::memory_order_relaxed))
        return;
    bool hold = false;
    {
        std::lock_guard<std::mutex> g(lock);
        watch.flow(hash, to, name, GetTickCount64());
        boot_front.flow(hash, to, name, GetTickCount64());
        sf::flow(freeze, sf::beats, to, name, GetTickCount64());
        if (freeze.running()) {
            started.store(true, std::memory_order_relaxed);
            in_session.store(true, std::memory_order_relaxed);
        }
        if (freeze_hold_ms && freeze.running() && to == ls::Updating && name && !std::strcmp(name, "StateSession")) {
            freeze_hold_at.store(GetTickCount64() + 20000);
            sf::beats.hold.store(true);
        }
        bool at = test_hold_at[0] ? to == ls::Entering && name && !std::strcmp(name, test_hold_at)
                                  : to == ls::Exiting && watch.in_loading_screen() && !watch.in_boot_loading_screen() &&
                                        !watch.session_flow();
        hold = test_hold_ms && at && !test_held.exchange(true);
    }
    if (!hold)
        return;
    test_thread.store(GetCurrentThreadId());
    swofty::log("[stall] test: SWOFTY_TEST_LOAD_STALL holds thread %lu in flow \"%s\" %s for %llu s",
                (unsigned long)GetCurrentThreadId(), name, ls::status_name(to), (unsigned long long)(test_hold_ms / 1000));
    load_stall_test_hold(test_hold_ms);
    test_thread.store(0);
    swofty::log("[stall] test: thread %lu released", (unsigned long)GetCurrentThreadId());
}

void load_stall_screen(const char *name)
{
    race_watch_screen(name);
    if (!armed.load(std::memory_order_relaxed))
        return;
    if (name && runtime::start_watch::start_over(name))
        started.store(true, std::memory_order_relaxed);
    std::lock_guard<std::mutex> g(lock);
    watch.screen(name, GetTickCount64());
}

void load_stall_setup()
{
    static bool done;
    if (done)
        return;
    done = true;
    if (!env_number("SWOFTY_LOAD_STALL", 1)) {
        swofty::log("[stall] load-stall watchdog off (SWOFTY_LOAD_STALL=0)");
        return;
    }
    {
        std::lock_guard<std::mutex> g(lock);
        watch.loading_ms = std::max<uint64_t>(1000, env_number("SWOFTY_LOAD_STALL_MS", ls::kLoadingMs));
        frontend_ms = std::max<uint64_t>(1000, env_number("SWOFTY_FRONTEND_STALL_MS", ls::kFrontendMs));
        boot_front.max = env_number("SWOFTY_STALL_SAMPLES", 1) ? 2 : 1;
    }
    test_hold_ms = env_number("SWOFTY_TEST_LOAD_STALL", 0) * 1000;
    freeze_hold_ms = env_number("SWOFTY_TEST_SESSION_FREEZE", 0) * 1000;
    freeze.silent_ms = std::max<uint64_t>(2000, env_number("SWOFTY_SESSION_FREEZE_MS", sf::kSilentMs));
    freeze_on = env_number("SWOFTY_SESSION_FREEZE", 1) != 0;
    start_on = env_number("SWOFTY_START_WATCH", 1) != 0;
    DWORD at_n = GetEnvironmentVariableA("SWOFTY_TEST_LOAD_STALL_AT", test_hold_at, sizeof test_hold_at);
    if (!at_n || at_n >= sizeof test_hold_at)
        test_hold_at[0] = 0;
    runtime::frozen_notice::setup();
    DeleteFileW(not_responding_file().c_str());
    wake = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    if (env_number("SWOFTY_TEST_LOAD_STALL_REPORT", 0))
        test_report_done = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    HANDLE t = CreateThread(nullptr, 256 << 10, loop, nullptr, STACK_SIZE_PARAM_IS_A_RESERVATION | CREATE_SUSPENDED, nullptr);
    if (!t) {
        swofty::log("[stall] load-stall watchdog not started: CreateThread failed (error %lu)", GetLastError());
        return;
    }
    using Describe = HRESULT(WINAPI *)(HANDLE, PCWSTR);
    HMODULE kb = GetModuleHandleW(L"kernelbase.dll");
    if (auto describe = reinterpret_cast<Describe>(
            reinterpret_cast<void *>(GetProcAddress(kb ? kb : GetModuleHandleW(L"kernel32.dll"), "SetThreadDescription"))))
        describe(t, L"swofty load-stall watchdog");
    ResumeThread(t);
    CloseHandle(t);
    armed.store(true);
    runtime::loader_lock_watch_start(started);
    if (test_report_done && WaitForSingleObject(test_report_done, 20000) != WAIT_OBJECT_0)
        swofty::log("[stall] test: the SWOFTY_TEST_LOAD_STALL_REPORT report did not finish in 20 s");
    swofty::log(
        "[stall] load-stall watchdog armed: a report of every thread's stack when a load sits still %llu s on a "
        "loading screen, %llu s in a session load or %llu s in a session unload, again at %llux, and at once when the game logs "
        "its deadlock warning or its watchdog kill is held, again %llu s later; at most %d per process%s%s%s",
        (unsigned long long)(watch.loading_ms / 1000), (unsigned long long)(ls::kSessionLoadMs / 1000),
        (unsigned long long)(ls::kUnloadMs / 1000), (unsigned long long)ls::kRepeatFactor,
        (unsigned long long)(ls::kFollowUpMs / 1000), ls::kMaxReports, test_hold_ms ? "; SWOFTY_TEST_LOAD_STALL is set" : "",
        test_hold_ms && test_hold_at[0] ? " at " : "", test_hold_ms && test_hold_at[0] ? test_hold_at : "");
    if (freeze_on)
        swofty::log("[stall] session freeze watch armed: a report of every thread's stack when a running session has no "
                    "frame, or a physics update that has not come back, for %.1f s (%.1f s while paused); at most %d per process",
                    double(freeze.silent_ms) / 1000, double(freeze.paused_ms) / 1000, sf::kMaxReports);
    else
        swofty::log("[stall] session freeze watch off (SWOFTY_SESSION_FREEZE=0)");
    if (!start_on)
        swofty::log("[start] window watch off (SWOFTY_START_WATCH=0)");
}

}
