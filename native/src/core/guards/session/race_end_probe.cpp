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
// A diagnostics log for a race that ends with the wrong car first. Nothing it does reaches the game.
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
// SWOFTY_RACE_END_PROBE=0 turns it off.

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
std::atomic<uint64_t> due_at{0};

void new_race_locked(uint64_t now)
{
    if (!race.begin(now))
        return;
    callers.reset();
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

void note_change(uint8_t *row, double time, float laps, void *caller)
{
    {
        std::lock_guard lk(mx);
        new_race_locked(GetTickCount64());
        if (!callers.note(reinterpret_cast<uintptr_t>(caller)))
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

void change_status(uint8_t *row, double time, float laps, uint8_t flag, uint32_t extra_a, uint32_t extra_b)
{
    note_change(row, time, laps, __builtin_return_address(0));
    if (due_at.load(std::memory_order_relaxed))
        maybe_dump();
    orig_change(row, time, laps, flag, extra_a, extra_b);
}

void dump(const re::Snapshot &rows)
{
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
    observe(mode, a, b);
    return result;
}

guards::SiteGuard guard{guards::CoreSetId::race_end_probe,
                        {
                            .set = MIXIN,
                            .name = "[race-end] probe",
                            .env = "SWOFTY_RACE_END_PROBE",
                            .needs = {CHANGE_STATUS, COMPARE},
                            .mixins = {{CHANGE_STATUS, SWOFTY_MIXIN_WRAP, 100, (void *)&change_status, (void **)&orig_change},
                                       {COMPARE, SWOFTY_MIXIN_WRAP, 100, (void *)&compare, (void **)&orig_compare}},
                            .armed = "a car's finish is logged with its callers, and the sort at the flag with each car's "
                                     "status, progress, race time and penalty",
                        }};

}
