#include "core/capacity/pit_lane_logic.hpp"
#include "core/capacity/plans_pit.hpp"
#include "core/capacity/relocate.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>

// The hooks the pit lane plans need besides their accessors (plans_pit.hpp; lanes/pit.md "Raise design" in the GT3
// repo). They go on before the plans apply, so a build where one cannot go on never applies the plans, and each one
// runs the stock code until its plan has applied.
//
// Game_PitLane_Ctor: with the system plan, the grown system's new bytes are zeroed before the constructor runs (its
// car state loop, moved by the plan, frees whatever pointer it finds there), and afterwards the stock car state pairs
// 0..26 are made a copy of the grown ones, for the .data1 bodies that read them there (all bounded at 26).
//
// Game_PitLaneSystem_Release: the stock destructor body frees the car states through the stock pairs, so 0..26 once
// through the copy; the hook frees the grown pairs 27 and up first (the car state holds no allocation of its own).
//
// Game_PitLane_SetPitCrewReady: the 'pitstop_crewready' handler is a jmp into a .data1 body that writes the garage
// state at the stock offset, which the system plan leaves dead. The hook does what the body does on the grown arrays:
// record +0x104 = 1 and the garage state of its slot = 2, the safety car's slot being the manager plan's when that
// plan applied. It leaves out the body's channel log lines and its protector store, writes nothing when the record
// is null (as the body does), and skips a vehicle past the records and a slot past the garage states (the stock body
// reads and writes past both). Without the plans a vehicle past the 27 stock records is skipped too, and every other
// one runs the stock body.
//
// SWOFTY_CAP_PIT_SYSTEM=0 turns the plans and the hooks' extra work off (relocate.cpp).

namespace {

namespace cap = swofty_core::capacity;
namespace pit = swofty_core::capacity::pit;
namespace pl = swofty_core::capacity::pit_lane;

constexpr const char *CTOR = "Game_PitLane_Ctor";
constexpr const char *CREW_READY = "Game_PitLane_SetPitCrewReady";
constexpr const char *RELEASE = "Game_PitLaneSystem_Release";
constexpr size_t FREE_SLOT = 7;

safetyhook::InlineHook h_ctor;
safetyhook::InlineHook h_crew;
safetyhook::InlineHook h_release;
pl::CrewReadyShape shape;
bool shaped = false;
std::atomic<bool> said_vehicle{false};
std::atomic<bool> said_slot{false};

uint8_t *bytes(void *p) { return static_cast<uint8_t *>(p); }

template <class T> T read(void *base, uint32_t offset)
{
    T v;
    std::memcpy(&v, bytes(base) + offset, sizeof v);
    return v;
}

template <class T> void write(void *base, uint32_t offset, T v) { std::memcpy(bytes(base) + offset, &v, sizeof v); }

const pl::CrewReadyShape &crew_shape()
{
    if (shaped)
        return shape;
    if (cap::applied(pit::manager_plan)) {
        shape.records = cap::VEHICLES;
        shape.record_offset = cap::offset_of(pit::manager_plan, pit::MANAGER_PAIRS_OLD + 8);
        shape.safety_car_slot = pit::SAFETY_CAR_BOX;
    }
    shape.garage_offset = cap::offset_of(pit::system_plan, pit::SYSTEM_GARAGE_OLD);
    shape.garage_words = pit::BOXES + 1;
    shaped = true;
    return shape;
}

void *ctor_entry(void *self, void *alloc)
{
    if (!self || !cap::applied(pit::system_plan))
        return h_ctor.call<void *>(self, alloc);
    uint32_t grown = cap::layout(pit::system_plan).size;
    std::memset(bytes(self) + pit::SYSTEM_SIZE, 0, grown - pit::SYSTEM_SIZE);
    void *made = h_ctor.call<void *>(self, alloc);
    std::memcpy(bytes(self) + pit::SYSTEM_PAIRS_OLD, bytes(self) + cap::offset_of(pit::system_plan, pit::SYSTEM_PAIRS_OLD),
                pl::STOCK_RECORDS * pit::PAIR);
    return made;
}

void free_with(void *alloc, void *p)
{
    using FreeFn = void (*)(void *, void *);
    FreeFn fn = (*reinterpret_cast<FreeFn **>(alloc))[FREE_SLOT];
    fn(alloc, p);
}

void release_entry(void *sys)
{
    if (sys && cap::applied(pit::system_plan)) {
        uint32_t pairs = cap::offset_of(pit::system_plan, pit::SYSTEM_PAIRS_OLD);
        for (uint32_t v = pl::STOCK_RECORDS; v < cap::VEHICLES; v++) {
            uint32_t at = pairs + v * pit::PAIR;
            void *alloc = read<void *>(sys, at);
            void *state = read<void *>(sys, at + 8);
            if (alloc && state)
                free_with(alloc, state);
            write<void *>(sys, at, nullptr);
            write<void *>(sys, at + 8, nullptr);
        }
    }
    h_release.call<void>(sys);
}

uint64_t crew_ready_entry(void *mgr, const void *msg)
{
    if (!mgr || !msg)
        return h_crew.call<uint64_t>(mgr, msg);
    bool grown = cap::applied(pit::system_plan);
    const pl::CrewReadyShape stock{};
    const pl::CrewReadyShape &s = grown ? crew_shape() : stock;
    uint8_t vehicle = static_cast<const uint8_t *>(msg)[0x10];
    pl::CrewReadyStep step = pl::crew_ready_record(s, vehicle);
    if (!step.record) {
        if (!said_vehicle.exchange(true))
            swofty::log("[pit] capacity: crew ready for vehicle %u, past the %u pit lane records; left as it is", vehicle,
                        s.records);
        return 0;
    }
    if (!grown)
        return h_crew.call<uint64_t>(mgr, msg);
    void *record = read<void *>(mgr, step.record_at);
    if (!record)
        return 0;
    write<uint8_t>(record, 0x104, 1);
    step = pl::crew_ready_slot(s, step, read<uint32_t>(record, 0xe0));
    void *sys = read<void *>(mgr, pit::MANAGER_SYSTEM);
    if (!step.garage || !sys) {
        if (!step.garage && !said_slot.exchange(true))
            swofty::log("[pit] capacity: crew ready for vehicle %u, whose garage slot %u is past the %u garage states; its "
                        "garage state is left as it is",
                        vehicle, step.slot, s.garage_words);
        return 0;
    }
    write<uint32_t>(sys, s.garage_offset + step.slot * 4, 2);
    return 0;
}

void plans_off(const char *why)
{
    SetEnvironmentVariableA("SWOFTY_CAP_PIT_SYSTEM", "off");
    SetEnvironmentVariableA("SWOFTY_CAP_PIT_MANAGER", "off");
    swofty::log("[pit] capacity hooks: %s; the pit lane plans stay off", why);
}

bool place(safetyhook::InlineHook &h, const char *what, void *detour)
{
    uintptr_t at = swofty::api->resolve(what);
    if (!at)
        return false;
    runtime::loader::Installed r = runtime::loader::install(h, at, what, detour);
    if (!r)
        swofty::log("[pit] capacity hooks: %s", r.why.c_str());
    return bool(r);
}

}

namespace runtime {

void pit_lane_capacity_setup()
{
    char v[16] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_CAP_PIT_SYSTEM", v, sizeof v);
    if (n && n < sizeof v && (!std::strcmp(v, "0") || !std::strcmp(v, "off"))) {
        swofty::log("[pit] capacity hooks off (SWOFTY_CAP_PIT_SYSTEM=%s)", v);
        return;
    }
    if (!swofty::api->resolve(CTOR) || !swofty::api->resolve(CREW_READY) || !swofty::api->resolve(RELEASE))
        return plans_off("this build does not resolve Game_PitLane_Ctor, Game_PitLane_SetPitCrewReady and "
                         "Game_PitLaneSystem_Release");
    if (!place(h_ctor, CTOR, reinterpret_cast<void *>(&ctor_entry)))
        return plans_off("the constructor hook did not go on");
    if (!place(h_crew, CREW_READY, reinterpret_cast<void *>(&crew_ready_entry))) {
        h_ctor = {};
        return plans_off("the crew ready hook did not go on");
    }
    if (!place(h_release, RELEASE, reinterpret_cast<void *>(&release_entry))) {
        h_ctor = {};
        h_crew = {};
        return plans_off("the release hook did not go on");
    }
    swofty::log("[pit] capacity hooks placed on Game_PitLane_Ctor, Game_PitLane_SetPitCrewReady and "
                "Game_PitLaneSystem_Release; they run the stock code until the pit lane plans apply");
}

}
