#include "core/guards/guard.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include "core/guards/session/empty_stints_logic.hpp"

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstring>

// Empty stint list guard (re/bindings/session/Sess_RaceStrategy_UpdateVehicle.json,
// Sess_RaceStrategy_BuildRedFlagStints.json; Sess_RaceStrategy_PredictNextPitStop_FromTyreWear has no signature in
// re/ and is found by byte scan).
//
// A car's strategy holds its working stint list, a vector of 0x38 byte stints, at +0xd0. A car whose tyre
// allocation holds no sets gets no stints, and the race strategy plan guard leaves that list empty. Three of the
// race strategy processor's functions take "the current stint, else the last one" without testing for an empty
// list and read through the null vector: Sess_RaceStrategy_UpdateVehicle (reading 0xffffffffffffffdc at
// F1_25.exe+0x36a078a and 0xffffffffffffffe4 at F1_25.exe+0x36a1526 on Steam build 26566308, at lights out and
// seconds after), Sess_RaceStrategy_PredictNextPitStop_FromTyreWear and Sess_RaceStrategy_BuildRedFlagStints.
//
// Each returns at once while the car's list is empty, so the car gets no pit calls from them. The list is tested on
// every call, so a car given stints later runs the game's code again. Each car is logged once. The functions run on the strategy job threads at once.
//
// UpdateVehicle also handles pit requests, so while the list of the player's car is empty, a stop the player asks
// for may not be processed.
//
// PredictNextPitStop's first bytes recur elsewhere in the exe, so its signature starts 16 bytes before it, at the ret
// of the empty function in front of it and the padding between. The hook is on the function's entry, and a skip
// continues at that ret, which returns to the caller.
//
// Eight more readers take "the current stint, else the last one" from a car's strategy outside the processor: the wheel
// display (Ui_WheelLcdVm_Update, reading 0xffffffffffffffe4 at F1_25.exe+0x1d61cfc on Steam 26566308 as a race
// starts), the HUD tyre performance row, the racing line, the final lap test, a sound's pit lap value, and three
// values read from the stint: whether this is the pit lap (F1_25.exe+0x8ea64f0 on Steam 26566308), the laps to the
// stop (+0x8f32f00) and the laps left in the stint (+0x8f6f0c0). Each is a mid hook on its load of the list's begin,
// the first of two 7 byte loads nothing jumps into, found by a byte scan, and an empty list is sent to the reader's
// own "no stint" path; the laps left value gets 0 in xmm0 first. A list with stints runs the load as it is. The other
// readers of the list found so far test for an empty one themselves.
//
// SWOFTY_EMPTY_STINTS_GUARD=0 turns it off.

namespace {

constexpr const char *MIXIN = "swofty_core.dll (empty stint list guard)";
constexpr const char *UPDATE = "Sess_RaceStrategy_UpdateVehicle";
constexpr const char *RED_FLAG = "Sess_RaceStrategy_BuildRedFlagStints";

const runtime::Sig S_PREDICT{"Sess_RaceStrategy_PredictNextPitStop_FromTyreWear",
                             "C3 CC CC CC CC CC CC CC CC CC CC CC CC CC CC CC 41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC "
                             "C8 02 00 00 C5 78 29 BC 24 B0 02 00 00 C5 78 29 B4",
                             0x369f920,
                             runtime::Sig::addr,
                             0,
                             0x10,
                             0};

namespace guards = swofty_core::guards;
namespace es = runtime::empty_stints;

using Update = void(void *, void *, void *, void *);
using RedFlag = void(void *, void *, void *, void *);
Update *orig_update = nullptr;
RedFlag *orig_red_flag = nullptr;
uintptr_t predict_return = 0;
safetyhook::MidHook h_predict;
std::atomic<bool> noted[256];

bool skips(const void *strategy)
{
    if (!es::no_stints(strategy))
        return false;
    uint8_t car = es::car_of(strategy);
    if (!noted[car].exchange(true))
        swofty::log("[session] race strategy: car %u has no stints, so its strategy updates are skipped and it gets no "
                    "pit calls",
                    unsigned(car));
    return true;
}

void update(void *processor, void *strategy, void *a3, void *a4)
{
    if (!skips(strategy))
        orig_update(processor, strategy, a3, a4);
}

void red_flag(void *processor, void *strategy, void *a3, void *a4)
{
    if (!skips(strategy))
        orig_red_flag(processor, strategy, a3, a4);
}

void predict(safetyhook::Context &c)
{
    if (skips(reinterpret_cast<const void *>(c.rdx)))
        c.rip = predict_return;
}

using es::FINAL_LAP;
using es::LAPS_TO_STOP;
using es::PIT_LAP_FLAG_LOOP;
using es::PIT_LAP_VALUE;
using es::RACING_LINE;
using es::STINT_LAPS_LEFT;
using es::TYRE_ROW;
using es::WHEEL_DISPLAY;

const runtime::Sig S_WHEEL{"site_Ui_WheelLcdVm_Update_StintListLoad", WHEEL_DISPLAY, 0x1d600ce, runtime::Sig::addr, 0, 0, 0};
const runtime::Sig S_TYRE_ROW{
    "site_Game_HudTyrePerformance_PopulateRow_StintListLoad", TYRE_ROW, 0x152c384, runtime::Sig::addr, 0, 0, 0};
const runtime::Sig S_RACING_LINE{"site_Game_DRLSystem_Update_StintListLoad", RACING_LINE, 0x243ca80, runtime::Sig::addr, 0, 0, 0};
const runtime::Sig S_FINAL_LAP{
    "site_Sess_VehicleProgress_IsOnFinalLap_StintListLoad", FINAL_LAP, 0xa9a1e2, runtime::Sig::addr, 0, 0, 0};
const runtime::Sig S_PIT_LAP{
    "site_Snd_GetIndexedEntryValue_140aa0740_StintListLoad", PIT_LAP_VALUE, 0xaa0793, runtime::Sig::addr, 0, 0, 0};
const runtime::Sig S_PIT_LAP_FLAG{
    "site_StintPitLapFlagValue_StintListLoop", PIT_LAP_FLAG_LOOP, 0x90a9d14, runtime::Sig::addr, 0, 0, 0};
const runtime::Sig S_LAPS_TO_STOP{
    "site_StintLapsToStopValue_StintListLoad", LAPS_TO_STOP, 0x91679ce, runtime::Sig::addr, 0, 0, 0};
const runtime::Sig S_LAPS_LEFT{"site_StintLapsLeftValue_StintListLoad", STINT_LAPS_LEFT, 0x91c6da2, runtime::Sig::addr, 0, 0, 0};

struct Reader {
    safetyhook::MidHook hook;
    uintptr_t load = 0;
    std::atomic<bool> told{false};
};

enum class Site { wheel, tyre_row, racing_line, final_lap, pit_lap, pit_lap_flag, laps_to_stop, laps_left, count };

Reader &reader_of(Site site)
{
    static Reader readers[static_cast<int>(Site::count)];
    return readers[static_cast<int>(site)];
}

uintptr_t pit_lap_flag_none = 0;

void skip_empty(safetyhook::Context &c, Reader &reader, uint64_t strategy, uintptr_t none, const char *what)
{
    const auto *at = reinterpret_cast<const void *>(strategy);
    uintptr_t to = es::skip_to(at, reader.load, none);
    if (!to)
        return;
    c.rip = to;
    if (!reader.told.exchange(true))
        swofty::log("[session] empty stint list guard: car %u has no stints, so %s takes its no stint path",
                    unsigned(es::car_of(at)), what);
}

void wheel(safetyhook::Context &c) { skip_empty(c, reader_of(Site::wheel), c.rcx, es::WHEEL_DISPLAY_NONE, "the wheel display"); }

void tyre_row(safetyhook::Context &c)
{
    skip_empty(c, reader_of(Site::tyre_row), c.rcx, es::TYRE_ROW_NONE, "the HUD tyre performance row");
}

void racing_line(safetyhook::Context &c)
{
    skip_empty(c, reader_of(Site::racing_line), c.r13, es::RACING_LINE_NONE, "the racing line");
}

void final_lap(safetyhook::Context &c)
{
    skip_empty(c, reader_of(Site::final_lap), c.rdi, es::FINAL_LAP_NONE, "the final lap test");
}

void pit_lap(safetyhook::Context &c)
{
    skip_empty(c, reader_of(Site::pit_lap), c.rax, es::PIT_LAP_VALUE_NONE, "the pit lap sound value");
}

void pit_lap_flag(safetyhook::Context &c)
{
    skip_empty(c, reader_of(Site::pit_lap_flag), c.rdi, pit_lap_flag_none, "the pit lap flag value");
}

void laps_to_stop(safetyhook::Context &c)
{
    skip_empty(c, reader_of(Site::laps_to_stop), c.rdi, es::LAPS_TO_STOP_NONE, "the laps to the stop value");
}

void laps_left(safetyhook::Context &c)
{
    if (es::no_stints(reinterpret_cast<const void *>(c.rdi)))
        std::memset(&c.xmm0, 0, sizeof c.xmm0);
    skip_empty(c, reader_of(Site::laps_left), c.rdi, es::STINT_LAPS_LEFT_NONE, "the stint laps left value");
}

void hook_pit_lap_flag()
{
    uintptr_t loop = runtime::find(S_PIT_LAP_FLAG, "empty stint list guard", "session");
    if (!loop)
        return;
    auto load = reinterpret_cast<uintptr_t>(es::pit_lap_flag_load(reinterpret_cast<const uint8_t *>(loop)));
    if (!load) {
        swofty::log("[session] empty stint list guard: %s: the code before the loop is not the one read, left unhooked",
                    S_PIT_LAP_FLAG.what);
        return;
    }
    Reader &reader = reader_of(Site::pit_lap_flag);
    pit_lap_flag_none = loop + es::PIT_LAP_FLAG_LOOP_NONE - load;
    reader.load = load;
    runtime::loader::Installed r = runtime::loader::install(reader.hook, load, S_PIT_LAP_FLAG.what, pit_lap_flag);
    if (!r)
        swofty::log("[session] empty stint list guard: %s: the hook failed: %s", S_PIT_LAP_FLAG.what, r.error.c_str());
}

void hook_reader(Reader &reader, const runtime::Sig &sig, safetyhook::MidHookFn fn)
{
    reader.load = runtime::find(sig, "empty stint list guard", "session");
    if (!reader.load)
        return;
    runtime::loader::Installed r = runtime::loader::install(reader.hook, reader.load, sig.what, fn);
    if (!r)
        swofty::log("[session] empty stint list guard: %s: the hook failed: %s", sig.what, r.error.c_str());
}

void hook_predict()
{
    uintptr_t entry = runtime::find(S_PREDICT, "empty stint list guard", "session");
    if (!entry) {
        swofty::log("[session] empty stint list guard: the pit stop prediction is not found on this build, so it is not "
                    "guarded");
        return;
    }
    predict_return = entry - S_PREDICT.anchor;
    runtime::loader::Installed r = runtime::loader::install(h_predict, entry, S_PREDICT.what, predict);
    if (!r)
        swofty::log("[session] empty stint list guard: %s: the hook failed: %s", S_PREDICT.what, r.error.c_str());
}

void hook_sites()
{
    hook_predict();
    hook_reader(reader_of(Site::wheel), S_WHEEL, wheel);
    hook_reader(reader_of(Site::tyre_row), S_TYRE_ROW, tyre_row);
    hook_reader(reader_of(Site::racing_line), S_RACING_LINE, racing_line);
    hook_reader(reader_of(Site::final_lap), S_FINAL_LAP, final_lap);
    hook_reader(reader_of(Site::pit_lap), S_PIT_LAP, pit_lap);
    hook_pit_lap_flag();
    hook_reader(reader_of(Site::laps_to_stop), S_LAPS_TO_STOP, laps_to_stop);
    hook_reader(reader_of(Site::laps_left), S_LAPS_LEFT, laps_left);
}

guards::SiteGuard guard{guards::CoreSetId::empty_stints,
                        {
                            .set = MIXIN,
                            .name = "[session] empty stint list guard",
                            .env = "SWOFTY_EMPTY_STINTS_GUARD",
                            .needs = {UPDATE, RED_FLAG},
                            .mixins = {{UPDATE, SWOFTY_MIXIN_WRAP, 100, (void *)&update, (void **)&orig_update},
                                       {RED_FLAG, SWOFTY_MIXIN_WRAP, 100, (void *)&red_flag, (void **)&orig_red_flag}},
                            .armed = "a car without a race strategy stint gets no pit calls instead of faulting",
                            .on_armed = hook_sites,
                        }};

}
