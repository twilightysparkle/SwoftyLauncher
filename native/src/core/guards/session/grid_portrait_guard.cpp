#include "core/guards/session/grid_portrait_guard.hpp"
#include "core/career/ops/tables.hpp"
#include "core/guards/env.hpp"
#include "core/guards/session/grid_portrait_logic.hpp"
#include "core/registry/store.hpp"
#include "core/registry/table.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdio>
#include <cstring>

// The grid portrait timeout (grid_portrait_logic.hpp). It runs inside the session loader probe on Sess_Loader_Update,
// so on the thread and at the point where the game itself releases these ids. SWOFTY_GRID_PORTRAIT_GUARD=0 turns it off.

namespace runtime::grid_portraits {

namespace {

// The loader's release loop at the end of a load (KB 0x142d4ac29): call release; add rdi, 4; cmp rdi, rbx; jne; then the
// +0x168 list is emptied. Matches once on KB, Steam 1.0.145, EA App and EA App 1.0.145.
const runtime::Sig RELEASE{"Game_ThumbnailSystem_ReleaseThumbnail",
                           "E8 ?? ?? ?? ?? 48 83 C7 04 48 39 DF 75 E9 48 8B 86 68 01 00 00",
                           0x2e39ce0,
                           runtime::Sig::rel32,
                           0,
                           1,
                           5};

using Release = void (*)(void *thumbnails, uint32_t id);

enum class Test : uint8_t { none, hold, early };

constinit std::atomic<Release> release{nullptr};
constinit Test test = Test::none;
constinit Watch watch{};
constinit sl::LoadWait wait{};
constinit uint64_t polled = 0;
constinit std::atomic<uint32_t> released_count{0};

bool read_game(uint64_t at, void *out, size_t n)
{
    if (!at || at + n < at || !swofty::mem::readable(uintptr_t(at), n))
        return false;
    std::memcpy(out, reinterpret_cast<const void *>(at), n);
    return true;
}

uint8_t task_of(const sl::IdState &id)
{
    uint64_t task = 0;
    uint8_t state = 0xff;
    if (sl::fetch(read_game, id.row + kRowTask, task) && task)
        sl::fetch(read_game, task + kTaskStateByte, state);
    return state;
}

// " game/<driver record label>" of a packed entrant driver, and the add-ons' identity records for it.
std::string named(uint32_t driver)
{
    namespace rows = ::career::ops::live;
    if ((driver & 0xff) || !rows::labels())
        return {};
    const std::string label = rows::driver_label(driver >> 16);
    if (label.empty())
        return {};
    std::string records;
    for (const std::string &id : swofty_core::registry::store().list("driver.identity", ""))
        if (!id.starts_with("game/") && rows::record_label_of("driver.identity", id) == label)
            records += (records.empty() ? "" : " ") + id;
    return " game/" + label + " (" + (records.empty() ? "add-on unknown" : "add-on record " + records) + ")";
}

// The packed driver ids of the entrants that can be the one at position i: the list skips an entrant it finds no
// driver for, so position i is one of entrants i .. i + (entrants - portraits).
void entrants_of(uint64_t loader, size_t i, size_t portraits, char *out, size_t cap)
{
    uint64_t begin = 0, end = 0;
    std::snprintf(out, cap, "unreadable");
    if (!sl::fetch(read_game, loader + kEntrantsBegin, begin) || !sl::fetch(read_game, loader + kEntrantsEnd, end) ||
        end < begin || (end - begin) % kEntrantStride || (end - begin) / kEntrantStride > 128)
        return;
    size_t total = size_t((end - begin) / kEntrantStride);
    size_t last = total > portraits ? i + (total - portraits) : i;
    size_t at = 0;
    for (size_t e = i; e <= last && e < total && at + 96 < cap; e++) {
        uint32_t driver = 0;
        if (!sl::fetch(read_game, begin + e * kEntrantStride + kEntrantDriver, driver))
            return;
        at += std::snprintf(out + at, cap - at, "%s#%zu 0x%08x%s", at ? ", " : "", e, driver, named(driver).c_str());
    }
}

void drop(uint64_t loader, const bool (&out_of_list)[sl::kShownIds], const char *why, double seconds)
{
    Release call = release.load();
    void *thumbnails = reinterpret_cast<void *>(uintptr_t(wait.id_system));
    uint32_t keep[sl::kShownIds];
    size_t left = compact(wait.grid, out_of_list, keep);
    uint64_t begin = wait.grid.begin, end = begin + left * sizeof(uint32_t);
    if (!call || !thumbnails || !swofty::mem::readable(uintptr_t(begin), wait.grid.total * sizeof(uint32_t)) ||
        !swofty::mem::readable(uintptr_t(loader + sl::kLoadGridEnd), sizeof end))
        return;
    std::memcpy(reinterpret_cast<void *>(uintptr_t(begin)), keep, left * sizeof(uint32_t));
    *reinterpret_cast<volatile uint64_t *>(uintptr_t(loader + sl::kLoadGridEnd)) = end;
    for (size_t i = 0; i < wait.grid.shown; i++) {
        if (!out_of_list[i])
            continue;
        uint8_t state = task_of(wait.grid.id[i]);
        char who[640];
        entrants_of(loader, i, wait.grid.total, who, sizeof who);
        call(thumbnails, wait.grid.id[i].id);
        released_count++;
        swofty::log("[load] grid portrait %zu of %zu (id 0x%x, task state %u %s, entrant driver id %s) released after "
                    "%.1f s: %s",
                    i + 1, wait.grid.total, wait.grid.id[i].id, state, task_state_name(state), who, seconds, why);
    }
}

bool read_wait(uint64_t loader)
{
    sl::read_load_wait(read_game, loader, wait);
    return wait.read && wait.grid.read && wait.grid.got == wait.grid.total && wait.grid.shown == wait.grid.total;
}

void hold_last()
{
    if (watch.fired || wait.thumbs_done || !wait.grid.shown)
        return;
    const sl::IdState &last = wait.grid.id[wait.grid.shown - 1];
    if (last.where == sl::Found && last.row && swofty::mem::readable(uintptr_t(last.row + sl::kRowState), sizeof(uint32_t)))
        *reinterpret_cast<volatile uint32_t *>(uintptr_t(last.row + sl::kRowState)) = 1;
}

void release_early(uint64_t loader)
{
    if (watch.fired || wait.thumbs_done)
        return;
    for (size_t i = 0; i < wait.grid.shown; i++) {
        const sl::IdState &id = wait.grid.id[i];
        if (id.where != sl::Found || id.ready() || task_of(id) >= kTaskComplete)
            continue;
        bool out_of_list[sl::kShownIds] = {};
        out_of_list[i] = true;
        watch.fired = true;
        drop(loader, out_of_list, "SWOFTY_GRID_PORTRAIT_TEST=early", 0);
        return;
    }
}

}

uint32_t released() { return released_count.load(); }

void setup(const char *unavailable)
{
    char v[16] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_GRID_PORTRAIT_GUARD", v, sizeof v);
    if (n && n < sizeof v && swofty_core::guards::switch_off(v)) {
        swofty::log("[load] grid portrait timeout off (SWOFTY_GRID_PORTRAIT_GUARD=%s)", v);
        return;
    }
    if (unavailable) {
        swofty::log("[load] grid portrait timeout off: %s", unavailable);
        return;
    }
    uintptr_t at = runtime::find(RELEASE, "load", "core");
    if (!at) {
        swofty::log("[load] grid portrait timeout off: %s does not resolve on this build", RELEASE.what);
        return;
    }
    char t[16] = {};
    DWORD tn = GetEnvironmentVariableA("SWOFTY_GRID_PORTRAIT_TEST", t, sizeof t);
    if (tn && tn < sizeof t)
        test = !std::strcmp(t, "hold") ? Test::hold : !std::strcmp(t, "early") ? Test::early : Test::none;
    release.store(reinterpret_cast<Release>(at));
    swofty::log("[load] grid portrait timeout armed: a session load that waits only for driver portraits for %u s "
                "releases them and goes on (test %s)",
                unsigned(kWaitMs / 1000),
                test == Test::hold    ? "hold"
                : test == Test::early ? "early"
                                      : "none");
}

void tick(uint64_t loader, uint64_t load)
{
    if (!release.load())
        return;
    follow(watch, loader, load);
    uint64_t now = GetTickCount64();
    if (test == Test::none && (watch.fired || now - polled < kPollMs))
        return;
    polled = now;
    if (!read_wait(loader))
        return;
    if (test == Test::early)
        return release_early(loader);
    if (test == Test::hold) {
        hold_last();
        if (!read_wait(loader))
            return;
    }
    uint64_t waited = 0;
    if (!due(watch, wait, now, waited))
        return;
    bool out_of_list[sl::kShownIds] = {};
    for (size_t i = 0; i < wait.grid.shown; i++)
        out_of_list[i] = !wait.grid.id[i].ready();
    drop(loader, out_of_list, "it was the only thing the load waited for", double(waited) / 1000.0);
}

}
