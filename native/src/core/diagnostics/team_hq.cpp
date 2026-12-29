#include "core/diagnostics/load_stall_logic.hpp"
#include "core/diagnostics/team_hq_cars_logic.hpp"
#include "core/diagnostics/team_hq_logic.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdio>
#include <cstring>
#include <mutex>

// The load-stall report's Team HQ scene section and the career states' long Entering lines (team_hq_logic.hpp).
// Nothing is hooked and nothing is written. The patterns are scanned once at the ready stage; where one does not match,
// the section says which and reads nothing.

namespace {

namespace th = runtime::team_hq;
namespace bp = runtime::build_proof;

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

constinit std::mutex lock;
constinit th::Waits waits{};
constinit th::Snapshot snapshot{};

bool read_game(uint64_t at, void *out, size_t n)
{
    if (!at || at + n < at || !swofty::mem::readable(uintptr_t(at), n))
        return false;
    std::memcpy(out, reinterpret_cast<const void *>(at), n);
    return true;
}

bool matches_once(const th::Pattern &p)
{
    uintptr_t at = 0;
    int hits = swofty::api->scan(".xtls", p.bytes, &at);
    if (hits != 1 || !at)
        swofty::log("[stall] team hq: %s matched %d time(s) on this build", p.what, hits);
    return hits == 1 && at;
}

using GameLogText = size_t (*)(char *, size_t);

// Looked up ahead by the watchdog's poll: a crash report must not ask the loader for it.
constinit std::atomic<GameLogText> game_log_steps{nullptr};
constinit std::atomic<GameLogText> game_log_recent{nullptr};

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
    bool all = true;
    for (const th::Pattern &p : th::kCarPatterns)
        all = matches_once(p) && all;
    cars_on.store(all);
    decals_on.store(matches_once(th::kDecalPattern));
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
    char line[192];
    bool say;
    {
        std::lock_guard<std::mutex> g(lock);
        say = waits.flow(hash, to, name, runtime::load_stall::status_name(to), now, line, sizeof line);
    }
    if (say)
        swofty::log("%s", line);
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
    uint64_t state = node.load(), at = since.load();
    if (!state || !at)
        return 0;
    bool on = resolved.load();
    snapshot = th::Snapshot{};
    if (on)
        th::capture(read_game, state, worlds.load(), snapshot, image);
    size_t n = th::text(snapshot, GetTickCount64() - at, on ? nullptr : why, out, cap);
    uint64_t manager = 0;
    if (cars_on.load() && snapshot.read && n + 1 < cap && th::ms::fetch(read_game, state + th::kManager, manager)) {
        th::read_cars(read_game, manager, decals_on.load(), snapshot.image, cars);
        if (cars.read || cars.got)
            n += th::cars_text(cars, snapshot.image, out + n, cap - n);
    }
    if (n + 1 < cap)
        n += game_log_text(out + n, cap - n);
    return n;
}

}
