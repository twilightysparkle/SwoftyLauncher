#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include "core/guards/cars/tyre_slots_logic.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <vector>

// Tyre slot guard for fitted-set visibility, wear, and the pit-box compound change.
//
// A tyre component keeps a slot table (+0x9bd0, at most 5 slots: option, physical compound, visual compound; count
// +0x9c48) built from the car's own compound class (+0x9bc0, from the car entity's 'compound class') and the
// session's TrackDataSet. A slot exists for each option whose physical mask is set; a dry option holding several
// compounds is narrowed to the track's compound, and drops out when the class has none of the track's compounds.
// The fitted set (+0x9c98) comes from the session's allocation, whose class can be another one. When neither the
// set's option nor its fallback (option >= 3 ? 4 : 1) has a slot, Sess_Tyre_ShowFittedSet's fallback scan runs past
// the table (ACCESS_VIOLATION in Game_CompoundModelSet_SetTyreVisibility) and Car_Tyre_SetWearFactor formats the
// wheel compound through a null slot (ACCESS_VIOLATION reading 0x18 at F1_25.exe+0x2ea27c1). Supercars (F1 23
// port) hit it in Time Trial: its cars use the F2 car template's F2-layout class (Medium, Harder, Wet), the
// session's F1 track compounds narrow both dry options away, and a dry set finds only the Wet slot.
//
// The sites sit right after the game's own table rebuild. A table whose pick is usable runs the game's code
// unchanged. A pick with a null compound takes a donor slot's compounds; a missing pick gets a slot for the option
// with a donor slot's compounds (a slot of the same side, dry or wet, first), so the car runs on a compound of its
// own class. With no usable slot, ShowFittedSet continues at its tail call and SetWearFactor returns, leaving the
// wheels as they are. The pit-box change has the same unbounded fallback scan. Its visual byte also indexes a model
// table, so check that index against the live model count before the engine uses it. The compound change leaves
// the table alone when its cached class is current. Repair only that table, and keep the game's normal rebuild for
// a new class. When no model can be chosen, run the compound change's final wear update through the guarded path.
// The change first applies the car's pending set (+0x9c70, an option and a set index) as the fitted set, then does
// that lookup with the new fitted option, so the pending option is checked and repaired the same way as the fitted
// one before the game runs: a car whose class has no slot for its pending option (Vector Karts, pending option 0 on a
// table holding only option 4) otherwise indexes a model far past the car's models and faults in the heap.
//
// SWOFTY_TYRE_SLOT_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace ts = runtime::tyre_slots;

constexpr const char *MIXIN = "swofty_core.dll (tyre slot guard)";
constexpr const char *VIS_SITE = "site_Sess_TyreVisSlotLookup";
constexpr const char *VIS_TAIL = "site_Sess_TyreVisTailCall";
constexpr const char *WEAR_SITE = "site_Sess_TyreWearSlotLookup";
constexpr const char *WEAR_RETURN = "site_Sess_TyreWearReturn";
constexpr const char *PIT_MIXIN = "swofty_core.dll (pit tyre slot guard)";
constexpr const char *PIT_CHANGE = "Car_Tyre_ChangeToNextCompound";
constexpr const char *PIT_WEAR = "Car_Tyre_SetWearFactor";
constexpr size_t TC_CAR = 0x20;
constexpr size_t CAR_LIVE = 0x58;
constexpr size_t LIVE_VEHICLE_ID = 0xe8;
constexpr size_t TC_SLOTS = 0x9bd0;
constexpr size_t TC_COUNT = 0x9c48;
constexpr size_t TC_CACHED_CLASS = 0x9c50;
constexpr size_t TC_SLOT_CACHE = 0x9c58;
constexpr size_t TC_FITTED = 0x9c98;
constexpr size_t TC_PENDING_OPTION = 0x9c70;
constexpr size_t TC_CLASS = 0x9bc0;
constexpr size_t TC_MODELS = 0x30;
constexpr size_t TC_MODEL_COUNT = 0x98d0;
constexpr size_t MODEL_STRIDE = 0xde0;
constexpr size_t MAX_MODELS = (TC_MODEL_COUNT - TC_MODELS) / MODEL_STRIDE;
constexpr size_t CLASS_VISUAL_MODEL_MAP = 0x1d8;
constexpr ptrdiff_t FITTED_OPTION = -0x6c;
constexpr size_t SLOT_STRIDE = 0x18;
constexpr size_t SLOT_PHYSICAL = 0x8;
constexpr size_t SLOT_VISUAL = 0x10;
constexpr int LOG_FIRST = 8;

using CompoundChange = uint64_t(void *component, char pit_stop);
using WearFactor = void(void *component, bool apply_set, uint16_t force);
CompoundChange *original_change = nullptr;
uintptr_t vis_tail = 0, wear_return = 0, pit_wear = 0;
guards::LogFirst<LOG_FIRST> logged{"repairs"};

uint8_t vehicle_of(uintptr_t tc)
{
    uintptr_t car = 0, live = 0;
    uint8_t id = 0xff;
    if (mem::read(tc + TC_CAR, car) && car && mem::read(car + CAR_LIVE, live) && live)
        mem::read(live + LIVE_VEHICLE_ID, id);
    return id;
}

const char *name_of(ts::Kind k)
{
    switch (k) {
    case ts::Kind::fill:
        return "filled";
    case ts::Kind::add:
        return "added";
    case ts::Kind::skip:
        return "skipped";
    default:
        return "kept";
    }
}

void report(const char *where, uintptr_t tc, uint32_t option, const ts::Slot *slots, uint64_t count, const ts::Plan &p)
{
    auto line = logged.note();
    if (!line)
        return;
    char list[64] = {};
    size_t at = 0;
    for (uint64_t i = 0; i < count && i < ts::CAPACITY && at + 8 < sizeof list; i++)
        at += size_t(std::snprintf(list + at, sizeof list - at, "%s%u", i ? "," : "", slots[i].option));
    if (p.kind == ts::Kind::skip)
        swofty::log("[tyres] slot guard (%s): vehicle %u's fitted option %u has no usable slot in its class's table "
                    "(count %llu, options %s); refit skipped%s",
                    where, unsigned(vehicle_of(tc)), option, (unsigned long long)count, at ? list : "none", line.tail);
    else
        swofty::log("[tyres] slot guard (%s): vehicle %u's fitted option %u has no usable slot in its class's table "
                    "(count %llu, options %s); slot %d %s with the compounds of option %u's slot%s",
                    where, unsigned(vehicle_of(tc)), option, (unsigned long long)count, at ? list : "none", p.index,
                    name_of(p.kind), slots[p.donor].option, line.tail);
}

bool valid_model(uintptr_t tc, uintptr_t visual)
{
    uintptr_t compound_class = 0, model_map = 0;
    uint64_t count = 0;
    uint8_t compound = 0, model = 0;
    return mem::read(tc + TC_MODEL_COUNT, count) && count <= MAX_MODELS && mem::read(tc + TC_CLASS, compound_class) &&
           compound_class && mem::read(compound_class + CLASS_VISUAL_MODEL_MAP, model_map) && model_map &&
           mem::read(visual, compound) && mem::read(model_map + compound, model) && model < count;
}

enum class Refit { ready, no_slot, no_model };

bool fitted_option(uintptr_t tc, uint32_t &option)
{
    uintptr_t fitted = 0;
    return mem::read(tc + TC_FITTED, fitted) && fitted && mem::read(fitted + FITTED_OPTION, option);
}

Refit repair_option(uintptr_t tc, uint32_t option, const char *where, bool check_model)
{
    uint64_t count = 0;
    if (!mem::object_like(tc) || !mem::read(tc + TC_COUNT, count))
        return check_model ? Refit::no_slot : Refit::ready;
    ts::Slot slots[ts::CAPACITY] = {};
    uint64_t n = count <= ts::CAPACITY ? count : 0;
    for (uint64_t i = 0; i < n; i++) {
        uintptr_t s = tc + TC_SLOTS + i * SLOT_STRIDE;
        if (!mem::read(s, slots[i].option) || !mem::read(s + SLOT_PHYSICAL, slots[i].physical) ||
            !mem::read(s + SLOT_VISUAL, slots[i].visual))
            return check_model ? Refit::no_slot : Refit::ready;
    }
    auto p = ts::plan(slots, count, option);
    if (p.kind == ts::Kind::skip) {
        report(where, tc, option, slots, count, p);
        return Refit::no_slot;
    }
    int visual_slot = p.kind == ts::Kind::keep ? p.index : p.donor;
    if (check_model && !valid_model(tc, slots[visual_slot].visual)) {
        if (auto line = logged.note())
            swofty::log("[tyres] slot guard (pit compound change): vehicle %u's fitted option %u has no usable model; "
                        "visibility update skipped%s",
                        unsigned(vehicle_of(tc)), option, line.tail);
        return Refit::no_model;
    }
    if (p.kind == ts::Kind::keep)
        return Refit::ready;
    const ts::Slot &d = slots[p.donor];
    uintptr_t s = tc + TC_SLOTS + size_t(p.index) * SLOT_STRIDE;
    if (p.kind == ts::Kind::add)
        std::memcpy(reinterpret_cast<void *>(s), &option, sizeof option);
    std::memcpy(reinterpret_cast<void *>(s + SLOT_PHYSICAL), &d.physical, sizeof d.physical);
    std::memcpy(reinterpret_cast<void *>(s + SLOT_VISUAL), &d.visual, sizeof d.visual);
    if (p.kind == ts::Kind::add) {
        uint64_t grown = count + 1;
        std::memcpy(reinterpret_cast<void *>(tc + TC_COUNT), &grown, sizeof grown);
    }
    report(where, tc, option, slots, count, p);
    return Refit::ready;
}

Refit repair(uintptr_t tc, const char *where, bool check_model = false)
{
    uint32_t option = 0;
    if (!mem::object_like(tc) || !fitted_option(tc, option))
        return check_model ? Refit::no_slot : Refit::ready;
    return repair_option(tc, option, where, check_model);
}

Refit repair_pit_change(uintptr_t tc)
{
    const auto fitted = repair(tc, "pit compound change", true);
    uint32_t current = 0, pending = ts::NO_OPTION;
    if (fitted != Refit::ready || !fitted_option(tc, current) || !mem::read(tc + TC_PENDING_OPTION, pending) ||
        !ts::pending_set_applies(current, pending))
        return fitted;
    return repair_option(tc, pending, "pit compound change, pending set", true);
}

void vis_lookup(SwoftyContext *c)
{
    if (repair(c->r14, "set visibility") != Refit::ready)
        c->rip = vis_tail;
}

void wear_lookup(SwoftyContext *c)
{
    if (repair(c->rsi, "wear factor") != Refit::ready)
        c->rip = wear_return;
}

bool current_class_table(uintptr_t tc)
{
    uintptr_t compound_class = 0, cached_class = 0, cache = 0;
    return mem::object_like(tc) && mem::read(tc + TC_CLASS, compound_class) && compound_class &&
           mem::read(tc + TC_CACHED_CLASS, cached_class) && cached_class == compound_class &&
           mem::read(tc + TC_SLOT_CACHE, cache) && cache;
}

uint64_t pit_change(void *component, char pit_stop)
{
    const auto tc = reinterpret_cast<uintptr_t>(component);
    if (pit_stop || !current_class_table(tc))
        return original_change(component, pit_stop);
    const auto refit = repair_pit_change(tc);
    if (refit == Refit::ready)
        return original_change(component, pit_stop);
    if (refit == Refit::no_model && runtime::core_mixins_active(MIXIN))
        reinterpret_cast<WearFactor *>(pit_wear)(component, true, 0x101);
    return 0;
}

guards::SiteGuard guard{
    guards::CoreSetId::tyre_slots,
    {
        .set = MIXIN,
        .name = "[tyres] slot guard",
        .env = "SWOFTY_TYRE_SLOT_GUARD",
        .keeps = {{VIS_TAIL, &vis_tail}, {WEAR_RETURN, &wear_return}},
        .needs = {VIS_SITE, VIS_TAIL, WEAR_SITE, WEAR_RETURN},
        .mixins = {{VIS_SITE, SWOFTY_MIXIN_SITE, 100, (void *)&vis_lookup, nullptr},
                   {WEAR_SITE, SWOFTY_MIXIN_SITE, 100, (void *)&wear_lookup, nullptr}},
        .armed = "a fitted tyre set whose option has no slot in the car's class takes a slot of the class instead of faulting",
        .parts = {{.set = PIT_MIXIN,
                   .name = "[tyres] pit tyre slot guard",
                   .keeps = {{PIT_WEAR, &pit_wear}},
                   .needs = {PIT_CHANGE, PIT_WEAR},
                   .mixins = {{PIT_CHANGE, SWOFTY_MIXIN_WRAP, 100, (void *)&pit_change, (void **)&original_change}},
                   .armed = "validates the fitted compound and its model before the pit-box visibility update"}},
    }};

}
