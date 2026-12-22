#include "core/guards/guard.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include "core/guards/session/empty_stints_logic.hpp"

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>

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
// every call, so a car given stints later runs the game's code again. The other readers found in the game test for
// an empty list themselves. Each car is logged once. The functions run on the strategy job threads at once.
//
// UpdateVehicle also handles pit requests, so while the list of the player's car is empty, a stop the player asks
// for may not be processed.
//
// PredictNextPitStop's first bytes recur elsewhere in the exe, so its signature starts 16 bytes before it, at the ret
// of the empty function in front of it and the padding between. The hook is on the function's entry, and a skip
// continues at that ret, which returns to the caller.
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
                             0x10,
                             0,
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

guards::SiteGuard guard{guards::CoreSetId::empty_stints,
                        {
                            .set = MIXIN,
                            .name = "[session] empty stint list guard",
                            .env = "SWOFTY_EMPTY_STINTS_GUARD",
                            .needs = {UPDATE, RED_FLAG},
                            .mixins = {{UPDATE, SWOFTY_MIXIN_WRAP, 100, (void *)&update, (void **)&orig_update},
                                       {RED_FLAG, SWOFTY_MIXIN_WRAP, 100, (void *)&red_flag, (void **)&orig_red_flag}},
                            .armed = "a car without a race strategy stint gets no pit calls instead of faulting",
                            .on_armed = hook_predict,
                        }};

}
