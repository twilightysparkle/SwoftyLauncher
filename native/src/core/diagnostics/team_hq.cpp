#include "core/diagnostics/load_stall_logic.hpp"
#include "core/diagnostics/perf/sysmem.hpp"
#include "core/diagnostics/scene_change_logic.hpp"
#include "core/diagnostics/team_hq_cars_logic.hpp"
#include "core/diagnostics/team_hq_logic.hpp"
#include "core/diagnostics/team_hq_waiting_logic.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/guarded_copy.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdio>
#include <cstring>
#include <mutex>

// The load-stall report's Team HQ scene section and the career states' long Entering lines (team_hq_logic.hpp), and the
// front end's pending scene change, with its own reports and its line when it gets through (scene_change_logic.hpp).
// Nothing is hooked and nothing is written. The patterns are scanned once at the ready stage; where one does not match,
// the section says so and reads nothing.

namespace {

namespace th = runtime::team_hq;
namespace bp = runtime::build_proof;
namespace sc = runtime::scene_change;

constexpr bp::Proof LAYOUT{"the front end scene system's worlds (+0xf0, +0xf8, +0x100)",
                           bp::bit(bp::Build::kb) | bp::bit(bp::Build::ea) | bp::bit(bp::Build::steam_1_0_145) |
                               bp::bit(bp::Build::ea_1_0_145)};
constexpr bp::Gate GATE{"the Team HQ scene's worlds in the load-stall report", &LAYOUT};
constexpr bp::Proof PARTS{"the front end scene manager's parts (+0x80, +0x1d0, +0x6b60, +0x6fb8, +0x6fd8, +0x6ff8)",
                          bp::bit(bp::Build::kb) | bp::bit(bp::Build::ea) | bp::bit(bp::Build::steam_1_0_145) |
                              bp::bit(bp::Build::ea_1_0_145)};
constexpr bp::Gate PARTS_GATE{"the front end scene manager's parts in the load-stall report", &PARTS};

constinit std::atomic<bool> resolved{false};
constinit std::atomic<bool> worlds{false};
constinit std::atomic<uint64_t> node{0};
constinit std::atomic<uint64_t> since{0};
char why[192] = "not set up";
constinit th::Image image{};
constinit std::atomic<bool> cars_on{false};
constinit std::atomic<bool> decals_on{false};
constinit th::Cars cars;
constinit std::atomic<bool> waiting_on{false};
constinit std::atomic<bool> waiting_off{false};
// The report's alone, as `cars` is.
th::Waiting waiting;

constinit std::mutex missing_lock;
constinit sc::Missing missing{};

constinit std::atomic<bool> scene_on{false};
constinit sc::Copy scene_copy{};
constinit std::atomic<uint64_t> start_node{0};
constinit std::atomic<uint64_t> scene_manager{0};
// The game's name table behind the decal service's "body" lookup.
constinit std::atomic<uint64_t> body_names{0};
// The watchdog thread's alone.
constinit sc::Look poll_look{};
constinit sc::Wait scene_wait{};
char scene_line[sc::kLineMax];
// The report's alone: one report is written at a time.
constinit sc::Look report_look{};

constinit std::mutex lock;
constinit th::Waits waits{};
constinit th::Snapshot snapshot{};

bool read_game(uint64_t at, void *out, size_t n)
{
    return at && at + n >= at && runtime::guarded_copy_bytes(uintptr_t(at), out, n);
}

sc::Missing missing_now()
{
    std::lock_guard<std::mutex> g(missing_lock);
    return missing;
}

// The report's copy: whoever holds the list may be stopped for good.
sc::Missing try_missing_now()
{
    std::unique_lock<std::mutex> g(missing_lock, std::try_to_lock);
    if (g.owns_lock())
        return missing;
    sc::Missing none;
    none.busy = true;
    return none;
}

// SWOFTY_STALL_HQ_CARS=0 leaves out what waiting cars wait on, the waiting asset group sets and the memory line.
bool env_off(const char *name)
{
    char v[8] = {};
    DWORD n = GetEnvironmentVariableA(name, v, sizeof v);
    return n && n < sizeof v && (!strcmp(v, "0") || !strcmp(v, "off"));
}

bool matches_once(const th::Pattern &p, uintptr_t *found = nullptr)
{
    uintptr_t at = 0;
    int hits = swofty::api->scan(".xtls", p.bytes, &at);
    if (hits != 1 || !at)
        swofty::log("[stall] team hq: %s matched %d time(s) on this build", p.what, hits);
    if (found)
        *found = hits == 1 ? at : 0;
    return hits == 1 && at;
}

// Kept apart from the report's switches: the decal material guard needs it too.
void body_names_setup()
{
    uintptr_t body = 0, names = 0;
    bool found = matches_once(sc::kBodyPattern, &body);
    found = matches_once(sc::kNamesPattern, &names) && found;
    char name[5] = {};
    if (found && read_game(sc::rip_target(read_game, body + sc::kBodyNameLea, 3), name, sizeof name) && !memcmp(name, "body", 5))
        body_names.store(sc::rip_target(read_game, names, 3));
}

// The extra reads of a decal wait: state 3's four conditions, and a bake job's live result.
void decal_wait_setup(sc::Copy &copy)
{
    bool parts = true;
    for (const th::Pattern &p : sc::kPartPatterns)
        parts = matches_once(p) && parts;
    uintptr_t start = 0;
    if (parts && body_names.load()) {
        copy.parts = true;
        copy.names = body_names.load();
    }
    copy.live = copy.job && matches_once(sc::kTicketPatterns[0], &start) && sc::poll_proven(read_game, start + sc::kPollLea);
    if (!copy.parts || !copy.live)
        swofty::log("[stall] scene change: a report leaves out %s on this build",
                    !copy.parts && !copy.live ? "the decal wait's conditions and the bake's live result"
                    : !copy.parts             ? "the decal wait's conditions"
                                              : "the bake's live result");
}

// Only calls that take no lock a stalled thread may hold: no DXGI or loader call, and video memory as last sampled.
th::MemoryNow memory_now()
{
    th::MemoryNow m;
    MEMORYSTATUSEX s{};
    s.dwLength = sizeof s;
    if (GlobalMemoryStatusEx(&s)) {
        m.system = true;
        m.commit_limit = s.ullTotalPageFile, m.commit_free = s.ullAvailPageFile;
        m.ram_total = s.ullTotalPhys, m.ram_free = s.ullAvailPhys;
    }
    perf::sysmem::Video v;
    if (perf::sysmem::last_video(v)) {
        m.video = true;
        m.video_used = v.used, m.video_budget = v.budget;
        m.video_age_s = (GetTickCount64() - v.at_ms) / 1000;
    }
    return m;
}

// NtQueryEvent reads an event's type and state and takes nothing; it fails on a handle that names something else.
using QueryEventFn = LONG(WINAPI *)(HANDLE, int, void *, ULONG, ULONG *);
constinit std::atomic<QueryEventFn> query_event{nullptr};

int event_state(uint64_t handle)
{
    struct {
        ULONG type;
        LONG state;
    } info{};
    const QueryEventFn query = query_event.load();
    if (!query || query(reinterpret_cast<HANDLE>(uintptr_t(handle)), 0, &info, sizeof info, nullptr) < 0)
        return -1;
    return sc::event_code(info.type == 1, info.state != 0);
}

// The front end's scene manager, which the start page's and Team HQ's states hold; kept once seen.
uint64_t find_manager()
{
    uint64_t at = 0;
    if (uint64_t state = start_node.load())
        th::ms::fetch(read_game, state + th::ms::kManager, at);
    if (uint64_t state = node.load(); !at && state)
        th::ms::fetch(read_game, state + th::kManager, at);
    if (at)
        scene_manager.store(at);
    return scene_manager.load();
}

const char *scene_name() { return node.load() ? "Team HQ" : start_node.load() ? "The start screen" : "The front end"; }

using GameLogText = size_t (*)(char *, size_t);

// Looked up ahead by the watchdog's poll: a crash report must not ask the loader for it.
constinit std::atomic<GameLogText> game_log_steps{nullptr};
constinit std::atomic<GameLogText> game_log_recent{nullptr};

using GameLogBakes = int (*)(uint32_t, uint32_t *, uint32_t *);
constinit std::atomic<GameLogBakes> game_log_bakes{nullptr};

// The game log's kept lines, from swofty_gamelog.dll.
size_t game_log_text(char *out, size_t cap)
{
    GameLogText recent = game_log_recent.load();
    return recent ? recent(out, cap) : 0;
}

th::Image game_image()
{
    auto *base = reinterpret_cast<const unsigned char *>(GetModuleHandleW(nullptr));
    auto *dos = reinterpret_cast<const IMAGE_DOS_HEADER *>(base);
    auto *nt = reinterpret_cast<const IMAGE_NT_HEADERS64 *>(base + dos->e_lfanew);
    return {true, uint64_t(uintptr_t(base)), nt->OptionalHeader.SizeOfImage};
}

}

namespace runtime {

void team_hq_setup()
{
    static bool done;
    if (done)
        return;
    done = true;
    bool all = true;
    for (const th::Pattern &p : th::kCarPatterns)
        all = matches_once(p) && all;
    cars_on.store(all);
    decals_on.store(matches_once(th::kDecalPattern));
    waiting_off.store(env_off("SWOFTY_STALL_HQ_CARS"));
    if (!waiting_off.load()) {
        bool wait = true;
        for (const th::Pattern &p : th::kWaitPatterns)
            wait = matches_once(p) && wait;
        waiting_on.store(wait);
    }
    body_names_setup();
    bool scene = matches_once(sc::kUpdatePattern);
    scene = matches_once(sc::kStateTestPattern) && scene;
    if (scene) {
        bool job = true;
        for (const th::Pattern &p : sc::kJobPatterns)
            job = matches_once(p) && job;
        const bool wanted = job && !env_off("SWOFTY_STALL_HQ_CARS");
        bool ticket = wanted;
        if (ticket)
            for (const th::Pattern &p : sc::kTicketPatterns)
                ticket = matches_once(p) && ticket;
        scene_copy = {game_image(),
                      matches_once(sc::kCameraPattern),
                      all,
                      decals_on.load(),
                      matches_once(sc::kBakePattern),
                      job,
                      ticket,
                      wanted && !ticket};
        if (!env_off("SWOFTY_STALL_HQ_CARS"))
            decal_wait_setup(scene_copy);
        if (ticket)
            if (HMODULE nt = GetModuleHandleW(L"ntdll.dll"))
                query_event.store(reinterpret_cast<QueryEventFn>(reinterpret_cast<void *>(GetProcAddress(nt, "NtQueryEvent"))));
        scene_on.store(true);
        swofty::log("[stall] scene change: a report when one stays pending %llu s, and a line when it then gets through",
                    (unsigned long long)(sc::kPendingMs / 1000));
    } else
        swofty::log("[stall] scene change: not available on this copy");
    for (const th::Pattern &p : th::kPatterns) {
        uintptr_t at = 0;
        int hits = swofty::api->scan(".xtls", p.bytes, &at);
        if (hits != 1 || !at) {
            std::snprintf(why, sizeof why, "%s matched %d time(s) on this build", p.what, hits);
            swofty::log("[stall] team hq: the Team HQ scene section is off, %s", why);
            return;
        }
    }
    worlds.store(runtime::proven(GATE));
    if (runtime::proven(PARTS_GATE))
        image = game_image();
    resolved.store(true);
    if (!all)
        swofty::log("[stall] team hq: the load-stall report leaves out the front end cars");
    swofty::log("[stall] team hq: a load-stall report in StateCareerHQWorld Entering names what its enter step waits on");
}

void team_hq_flow(uint32_t hash, uint32_t to, const char *name, uint64_t state)
{
    uint64_t now = GetTickCount64();
    if (hash == th::kState) {
        bool entering = to == th::kEntering;
        node.store(entering ? state : 0, std::memory_order_relaxed);
        if (!entering)
            since.store(0, std::memory_order_relaxed);
        else {
            uint64_t none = 0;
            since.compare_exchange_strong(none, now);
        }
    }
    if (hash == th::ms::kStateFtue)
        start_node.store(to == 1 || to == 2 ? state : 0, std::memory_order_relaxed);
    char line[192];
    bool say;
    {
        std::lock_guard<std::mutex> g(lock);
        say = waits.flow(hash, to, name, runtime::load_stall::status_name(to), now, runtime::game_closing(), line, sizeof line);
    }
    if (say)
        swofty::log("%s", line);
}

void team_hq_game_line(const char *line)
{
    if (!sc::Missing::names_one(line))
        return;
    std::lock_guard<std::mutex> g(missing_lock);
    missing.line(line);
}

bool front_end_switch_pending() { return scene_on.load() && sc::switch_pending(read_game, find_manager(), scene_copy.image); }

uint64_t decal_body_names() { return body_names.load(); }

bool scene_change_due(bool in_session, char *why, size_t cap, int &index, int &max)
{
    if (!scene_on.load())
        return false;
    if (in_session) {
        scene_wait.reset();
        std::lock_guard<std::mutex> g(missing_lock);
        missing.clear();
        return false;
    }
    sc::read_look(read_game, find_manager(), scene_copy, poll_look);
    uint64_t now = GetTickCount64();
    const sc::Result result = scene_wait.look(poll_look, scene_copy, scene_name(), now);
    if (result == sc::Result::passed) {
        char line[sc::kLineMax];
        scene_wait.passed_line(line, sizeof line, runtime::game_closing());
        swofty::log("%s", line);
    }
    if (poll_look.read && !poll_look.change) {
        std::lock_guard<std::mutex> g(missing_lock);
        missing.clear();
    }
    if (result != sc::Result::report ||
        !sc::summary(poll_look, scene_name(), missing_now(), scene_wait.pending(now), scene_line, sizeof scene_line))
        return false;
    std::snprintf(why, cap, "%s", scene_line);
    index = scene_wait.index();
    max = sc::kReportsPerChange;
    return true;
}

void scene_change_taken()
{
    scene_wait.taken(GetTickCount64());
    swofty::log("[stall] %s", scene_line);
}

size_t decal_steps_text(char *out, size_t cap)
{
    GameLogText steps = game_log_steps.load();
    return steps ? steps(out, cap) : 0;
}

void team_hq_poll()
{
    if (!game_log_steps.load() || !game_log_recent.load())
        if (HMODULE module = GetModuleHandleW(L"swofty_gamelog.dll")) {
            game_log_recent.store(
                reinterpret_cast<GameLogText>(reinterpret_cast<void *>(GetProcAddress(module, "SwoftyGameLogRecent"))));
            game_log_steps.store(
                reinterpret_cast<GameLogText>(reinterpret_cast<void *>(GetProcAddress(module, "SwoftyGameLogSteps"))));
            game_log_bakes.store(
                reinterpret_cast<GameLogBakes>(reinterpret_cast<void *>(GetProcAddress(module, "SwoftyGameLogBakes"))));
        }
    char line[192];
    bool say;
    {
        std::lock_guard<std::mutex> g(lock);
        say = waits.due(GetTickCount64(), line, sizeof line);
    }
    if (say)
        swofty::log("%s", line);
}

size_t team_hq_report(char *out, size_t cap)
{
    size_t n = 0;
    if (scene_on.load())
        sc::read_look(read_game, find_manager(), scene_copy, report_look, true);
    if (GameLogBakes bakes = game_log_bakes.load(); bakes && scene_on.load())
        sc::add_counts(report_look, [bakes](uint32_t vehicle, uint32_t &skipped, uint32_t &errors) {
            return bakes(vehicle, &skipped, &errors) != 0;
        });
    sc::add_events(report_look, event_state);
    char line[sc::kLineMax];
    if (scene_on.load() && sc::summary(report_look, scene_name(), try_missing_now(), 0, line, sizeof line)) {
        int put = std::snprintf(out, cap, "\n%s\n", line);
        n = put < 0 ? 0 : size_t(put) >= cap ? cap - 1 : size_t(put);
    }
    if (n + 1 < cap)
        n += sc::text(report_look, scene_copy, out + n, cap - n);
    uint64_t state = node.load(), at = since.load();
    if (!state || !at || n + 1 >= cap)
        return n;
    bool on = resolved.load();
    snapshot = th::Snapshot{};
    if (on)
        th::capture(read_game, state, worlds.load(), snapshot, image);
    n += th::text(snapshot, GetTickCount64() - at, on ? nullptr : why, out + n, cap - n);
    uint64_t manager = 0;
    if (cars_on.load() && snapshot.read && n + 1 < cap && th::ms::fetch(read_game, state + th::kManager, manager)) {
        th::read_cars(read_game, manager, decals_on.load(), snapshot.image, cars);
        if (cars.read || cars.got)
            n += th::cars_text(cars, snapshot.image, out + n, cap - n);
        if (!waiting_off.load() && n + 1 < cap)
            n += th::waiting_report(read_game, cars, waiting_on.load(), waiting, out + n, cap - n);
    }
    if (!waiting_off.load()) {
        if (n + 1 < cap)
            n += runtime::cutscene_sets_report(out + n, cap - n);
        if (n + 1 < cap)
            n += th::memory_text(memory_now(), out + n, cap - n);
    }
    if (n + 1 < cap)
        n += game_log_text(out + n, cap - n);
    return n;
}

}
