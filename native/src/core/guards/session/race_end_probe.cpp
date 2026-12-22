#include "core/guards/guard.hpp"
#include "core/guards/memory.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include "core/guards/session/race_end_probe_logic.hpp"

#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <string>

// Race end probe (re/bindings/session/Sess_Result_ChangeVehicleStatus.json, Sess_Classification_CompareEntries.json).
//
// A diagnostics log for a race that ends with the wrong car first (the probe), and a guard on the progress a finishing
// car is given (the clamp).
//
// Sess_Result_ChangeVehicleStatus is where every finish path writes a car's new status and time: the car crossing the
// line, and the forced finish of the whole field (Sess_RaceRuleset_ForceFinishAll and the other rulesets' own), which
// gives the driver's car a time of 1.0 and every other car 2 + its vehicle number. The wrap logs the stack of each new
// caller once for a race (up to 6): the vehicle, the status asked for, and the return addresses as module+RVA, so a
// caller inside an add-on's DLL shows by the DLL's name.
//
// Sess_Classification_CompareEntries is the sort the classification, the victory radio and the results use. The wrap
// runs the game's comparison, then notes each finished or flagged car it was given (status, progress, race time,
// penalty, as the comparison reads them). The first time a sort has run for a quarter of a second since a car finished,
// it logs every car noted, once for the race. A new race starts after five minutes without either call.
//
// The wrap on Sess_Result_ChangeVehicleStatus also guards the result. The callee stores the progress it is given into the
// car's row (+8, masked) while the car is running, and the sort warns when a progress passes the game's own bound
// ([[g_Game_Manager+0x1a8]+0xdf0] ^ [+0xdf8], a u32 the sort converts to float; reports put it at the race's lap count:
// 18.000 passes in an 18-lap race, 19.000 does not). A car that finishes a lap after the field is written as laps + 1,
// which the sort ranks above the whole lead lap. A finish (status 3 requested, car running, request pending) that carries
// more than the bound is written with the bound, so the sort falls back on race time. The first 30 clamps of a race are
// logged, and a call over the bound is logged with its stack even when its caller was seen before.
//
// The same bound is filled in outside races (it is not the lap count there), so it is used only while the session type
// (the u32 at +4 of the same object) is a race: 15, 16 or 17. A sprint runs as 15 and that weekend's grand prix as 16.
//
// The clamp corrects the lap count only. A car the game gave a lap too many was seen with that lap in its race time as
// well, so it sorts behind the rest of the lead lap instead of in the place it was running.
//
// SWOFTY_RACE_END_CLAMP=0 leaves the progress alone, SWOFTY_RACE_END_PROBE=0 turns the probe's own lines off, and
// SWOFTY_RACE_END_HOOKS=0 installs neither.

namespace {

constexpr const char *MIXIN = "swofty_core.dll (race end probe)";
constexpr const char *CHANGE_STATUS = "Sess_Result_ChangeVehicleStatus";
constexpr const char *COMPARE = "Sess_Classification_CompareEntries";

namespace guards = swofty_core::guards;
namespace re = runtime::race_end_probe;

using ChangeStatus = void(uint8_t *row, double time, float laps, uint8_t flag, uint32_t extra_a, uint32_t extra_b);
using Compare = uint64_t(const uint8_t *mode, const uint8_t *a, const uint8_t *b);
ChangeStatus *orig_change = nullptr;
Compare *orig_compare = nullptr;

std::mutex mx;
re::Race race;
re::Callers callers;
re::Snapshot snapshot;
re::Budget writer_budget;
re::Budget clamp_budget;
std::atomic<uint64_t> due_at{0};
uintptr_t manager_slot = 0;
std::atomic<int> clamp_mode{-1};
std::atomic<int> probe_mode{-1};

void new_race_locked(uint64_t now)
{
    if (!race.begin(now))
        return;
    callers.reset();
    writer_budget.reset();
    clamp_budget.reset();
    snapshot.reset();
    due_at.store(0, std::memory_order_relaxed);
}

std::string where(void *address)
{
    HMODULE module = nullptr;
    char name[MAX_PATH] = {};
    if (address &&
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                           reinterpret_cast<LPCWSTR>(address), &module) &&
        module && GetModuleFileNameA(module, name, sizeof name)) {
        const char *base = std::strrchr(name, '\\');
        char out[MAX_PATH + 32];
        std::snprintf(out, sizeof out, "%s+0x%llx", base ? base + 1 : name,
                      (unsigned long long)(reinterpret_cast<uintptr_t>(address) - reinterpret_cast<uintptr_t>(module)));
        return out;
    }
    char out[40];
    std::snprintf(out, sizeof out, "0x%llx", (unsigned long long)reinterpret_cast<uintptr_t>(address));
    return out;
}

std::string stack_of(void *caller)
{
    void *frames[re::MAX_FRAMES + 1] = {};
    USHORT n = RtlCaptureStackBackTrace(1, re::MAX_FRAMES, frames, nullptr);
    std::string s = where(caller);
    for (USHORT i = 0; i < n; i++) {
        if (frames[i] == caller)
            continue;
        s += " <- ";
        s += where(frames[i]);
    }
    return s;
}

void maybe_dump();

float race_bound(uint32_t *session_type = nullptr)
{
    if (!manager_slot)
        return 0.0f;
    uint64_t manager = 0, settings = 0;
    uint32_t type = 0, a = 0, b = 0;
    if (!guards::read_if_readable(manager_slot, &manager, sizeof manager, nullptr) || !manager ||
        !guards::read_if_readable(manager + re::OFF_MANAGER_SETTINGS, &settings, sizeof settings, nullptr) || !settings ||
        !guards::read_if_readable(settings + re::OFF_SESSION_TYPE, &type, sizeof type, nullptr) ||
        !guards::read_if_readable(settings + re::OFF_BOUND, &a, sizeof a, nullptr) ||
        !guards::read_if_readable(settings + re::OFF_BOUND_MASK, &b, sizeof b, nullptr))
        return 0.0f;
    if (session_type)
        *session_type = type;
    return re::session_bound(type, a, b);
}

bool switched_on(const char *env, std::atomic<int> &mode)
{
    int m = mode.load(std::memory_order_relaxed);
    if (m < 0) {
        char v[16] = {};
        m = guards::env_off(env, v) ? 0 : 1;
        mode.store(m, std::memory_order_relaxed);
    }
    return m == 1;
}

bool clamp_enabled() { return switched_on("SWOFTY_RACE_END_CLAMP", clamp_mode); }

bool probe_enabled() { return switched_on("SWOFTY_RACE_END_PROBE", probe_mode); }

void note_change(uint8_t *row, double time, float laps, void *caller, bool over)
{
    {
        std::lock_guard lk(mx);
        new_race_locked(GetTickCount64());
        if (over ? !writer_budget.take() : !callers.note(reinterpret_cast<uintptr_t>(caller)))
            return;
    }
    uint8_t bytes[re::ENTRY_BYTES] = {};
    if (!guards::read_if_readable(reinterpret_cast<uintptr_t>(row), bytes, sizeof bytes, nullptr))
        return;
    std::string stack = stack_of(caller);
    swofty::log("[race-end] vehicle %u is given status %u (reason %u) from status %u, time %.3f s, progress %.2f, called from %s",
                (unsigned)bytes[re::OFF_ID], (unsigned)bytes[re::OFF_REQUEST_STATUS], (unsigned)bytes[re::OFF_REQUEST_REASON],
                (unsigned)bytes[re::OFF_STATUS], time, (double)laps, stack.c_str());
}

void clamp_finish(uint8_t *row, float &laps, float bound, void *caller)
{
    uint8_t bytes[re::ENTRY_BYTES] = {};
    if (!guards::read_if_readable(reinterpret_cast<uintptr_t>(row), bytes, sizeof bytes, nullptr) || !re::clampable(bytes) ||
        !clamp_enabled())
        return;
    float was = laps;
    laps = re::clamp_laps(laps, bound, bytes);
    {
        std::lock_guard lk(mx);
        new_race_locked(GetTickCount64());
        if (!clamp_budget.take())
            return;
    }
    swofty::log("[race-end] vehicle %u finish progress %.3f clamped to the race's %.0f laps (status 3, the row held "
                "%.3f, caller %s)",
                (unsigned)bytes[re::OFF_ID], (double)was, (double)bound, (double)re::decode(bytes, 1).progress,
                stack_of(caller).c_str());
}

void change_status(uint8_t *row, double time, float laps, uint8_t flag, uint32_t extra_a, uint32_t extra_b)
{
    void *caller = __builtin_return_address(0);
    float bound = race_bound();
    bool over = re::over_race(laps, bound);
    if (probe_enabled())
        note_change(row, time, laps, caller, over);
    if (due_at.load(std::memory_order_relaxed))
        maybe_dump();
    if (over)
        clamp_finish(row, laps, bound, caller);
    orig_change(row, time, laps, flag, extra_a, extra_b);
}

void dump(const re::Snapshot &rows)
{
    uint32_t type = 0;
    float bound = race_bound(&type);
    swofty::log("[race-end] the game's bound on progress is %.3f in session type %u (0 = not read, or not a race)", (double)bound,
                type);
    swofty::log("[race-end] the sort at the flag, %zu car(s) noted (status 3 = finished; finish flag = took the chequered "
                "flag; total = race time plus penalty when the sort counts it):",
                rows.size());
    for (size_t i = 0; i < rows.size(); i++) {
        const re::Row &r = rows.at(i);
        swofty::log("[race-end]   vehicle %u status %u finish flag %u progress %.3f race time %.3f s penalty %.3f s total %.3f s "
                    "(sort mode %u)",
                    (unsigned)r.id, (unsigned)r.status, (unsigned)r.finish_flag, (double)r.progress, r.race_time, r.penalty,
                    re::total(r), (unsigned)r.sort_mode);
    }
}

void maybe_dump()
{
    re::Snapshot out;
    {
        std::lock_guard lk(mx);
        if (!race.due(GetTickCount64()))
            return;
        race.dumped();
        due_at.store(0, std::memory_order_relaxed);
        out = snapshot;
    }
    out.sort_by_id();
    dump(out);
}

void observe(const uint8_t *mode, const uint8_t *a, const uint8_t *b)
{
    if (due_at.load(std::memory_order_relaxed))
        maybe_dump();
    uint8_t sort_mode = 1;
    guards::read_if_readable(reinterpret_cast<uintptr_t>(mode), &sort_mode, 1, nullptr);
    uint8_t bytes[2][re::ENTRY_BYTES];
    const uint8_t *entries[2] = {a, b};
    re::Row rows[2];
    bool noted[2] = {false, false};
    bool any = false;
    for (int i = 0; i < 2; i++) {
        if (!guards::read_if_readable(reinterpret_cast<uintptr_t>(entries[i]), bytes[i], sizeof bytes[i], nullptr))
            continue;
        rows[i] = re::decode(bytes[i], sort_mode);
        noted[i] = re::worth_noting(rows[i]);
        any = any || noted[i];
    }
    if (!any)
        return;
    std::lock_guard lk(mx);
    uint64_t now = GetTickCount64();
    new_race_locked(now);
    for (int i = 0; i < 2; i++)
        if (noted[i])
            snapshot.note(rows[i]);
    race.finished_seen(now);
    uint64_t none = 0;
    if (!race.dumped_already())
        due_at.compare_exchange_strong(none, now + re::DUMP_AFTER_MS, std::memory_order_relaxed);
}

uint64_t compare(const uint8_t *mode, const uint8_t *a, const uint8_t *b)
{
    uint64_t result = orig_compare(mode, a, b);
    if (probe_enabled())
        observe(mode, a, b);
    return result;
}

void armed()
{
    manager_slot = swofty::api->resolve("g_Game_Manager");
    const char *clamp = "ready: a finish over the game's lap bound is written with the bound in a race";
    if (!clamp_enabled())
        clamp = "off: SWOFTY_RACE_END_CLAMP is 0 or off";
    else if (!manager_slot)
        clamp = "off: g_Game_Manager does not resolve";
    swofty::log("[race-end] progress clamp %s", clamp);
    if (!probe_enabled())
        swofty::log("[race-end] probe lines off: SWOFTY_RACE_END_PROBE is 0 or off");
}

guards::SiteGuard guard{guards::CoreSetId::race_end_probe,
                        {
                            .set = MIXIN,
                            .name = "[race-end] probe",
                            .env = "SWOFTY_RACE_END_HOOKS",
                            .needs = {CHANGE_STATUS, COMPARE},
                            .mixins = {{CHANGE_STATUS, SWOFTY_MIXIN_WRAP, 100, (void *)&change_status, (void **)&orig_change},
                                       {COMPARE, SWOFTY_MIXIN_WRAP, 100, (void *)&compare, (void **)&orig_compare}},
                            .armed = "a car's finish is logged with its callers, and the sort at the flag with each car's "
                                     "status, progress, race time and penalty; a finish that carries more progress than the "
                                     "race has laps is written with the race's laps",
                            .on_armed = &armed,
                        }};

}
