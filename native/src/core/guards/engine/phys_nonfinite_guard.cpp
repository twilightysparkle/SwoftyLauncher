#include "core/apply/moments.hpp"
#include "core/capacity/vehicle_table.hpp"
#include "core/diagnostics/session_freeze.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include "core/guards/engine/phys_nonfinite_logic.hpp"
#include "core/guards/engine/phys_nonfinite_repair_logic.hpp"
#include "core/live/live_car_logic.hpp"
#include "core/weather/chain.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <mutex>

// Physics non-finite log (re/bindings/core/Ne_PhysUpdateStage_FinishStepNotifyBodies.json).
//
// A physics update ends in Ne_PhysUpdateStage_FinishStepNotifyBodies: it pumps the world's step state machine (world
// = stage +0x8, state +0xcf0) until the last step the update started is done, then hands the constraints that have a
// step callback their impulse lengths. The game never checks a body for a value that is not a number. Crash reports put
// the first one in a car's body within 8-37 ms of a wheel coming off; from there it spreads to other cars, survives a
// session restart and later faults the tyre curve lookup and the steering clip sampler (the tyre curve and anim clip
// time guards).
//
// The log wraps the function. When a step was pending before the game's code ran, it reads the world's rigid body list
// afterwards (world +0x48, next body +0x330) in one pass that ORs a non-finite test over each body's position (+0x1c0),
// angular velocity (+0x210) and linear velocity (+0x220), and tests the result once at the end. Only a step that found
// one reads the list again, to log each such body once: its fields, its inverse mass and handle, the vehicle whose
// chassis it is and that car's wheels. It writes nothing to the game. A line every 60 s gives the time its reads took.
//
// A second wrap, on Ne_PhysUpdateStage_RunSubsteps, reads only the cars' chassis before the update's first step, so a
// car's velocity can be told apart as written between steps or gone wrong inside one.
//
// The second wrap also repairs, before the game's steps, a car whose velocity is not finite and whose position is
// (phys_nonfinite_repair_logic.hpp): the only write here. Not in a room or an online game mode, until two clients
// have been checked together.
//
// The second wrap is added only when the log is admitted on this build.
//
// SWOFTY_PHYS_NONFINITE_LOG=0 turns all of it off, SWOFTY_PHYS_PRESTEP_LOG=0 the step start check,
// SWOFTY_PHYS_NONFINITE_REPAIR=0 the repair.

namespace {

constexpr const char *MIXIN = "swofty_core.dll (physics non-finite log)";
constexpr const char *FINISH_STEP = "Ne_PhysUpdateStage_FinishStepNotifyBodies";
constexpr const char *RUN_SUBSTEPS = "Ne_PhysUpdateStage_RunSubsteps";
constexpr const char *START_ENV = "SWOFTY_PHYS_PRESTEP_LOG";
constexpr const char *REPAIR_ENV = "SWOFTY_PHYS_NONFINITE_REPAIR";

constexpr size_t CAR_VEHICLE_ID = 0xe8, CAR_IS_AI = 0x124, CAR_CHASSIS = 0x558, CAR_SUSPENSION = 0x580;
constexpr size_t CHASSIS_BODY = 0x340, SUSPENSION_WHEELS = 0x70;

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace pn = runtime::phys_nonfinite;
namespace pr = runtime::phys_nonfinite::repair;

using FinishStep = void(void *);
FinishStep *orig_finish_step = nullptr;
using RunSubsteps = void(void *, float);
RunSubsteps *orig_run_substeps = nullptr;

constexpr const char *GATE_BINDINGS[] = {FINISH_STEP};
const runtime::build_proof::Gate GATE{"the physics non-finite log", &pn::BODY_LIST, GATE_BINDINGS};

uintptr_t vehicle_table = 0, vehicle_count = 0;
bool car_table = false, wheel_fields = false, start_check = false, repair_on = false;

uintptr_t ptr(uintptr_t base, size_t off)
{
    uintptr_t p = 0;
    return base && mem::read(base + off, p) ? p : 0;
}

uintptr_t chassis_body(uintptr_t car) { return ptr(ptr(ptr(car, CAR_CHASSIS), CHASSIS_BODY), pn::HANDLE_BODY); }

uint32_t cars_in_table()
{
    uint32_t n = 0;
    if (!car_table || !vehicle_table || !vehicle_count || !mem::read(vehicle_count, n))
        return 0;
    return n < pn::MAX_CARS ? n : pn::MAX_CARS;
}

pn::Chassis read_chassis()
{
    pn::Chassis out;
    for (uint32_t i = 0, n = cars_in_table(); i < n; i++) {
        uintptr_t body = chassis_body(ptr(vehicle_table, 8 * size_t(i)));
        if (body && !(body & 15) && mem::readable(body + pn::BODY_POSITION, pn::BODY_HANDLE + 8 - pn::BODY_POSITION))
            out.body[i] = body;
    }
    return out;
}

pn::Owner owner_of(uintptr_t body)
{
    pn::Owner o;
    o.table = car_table && vehicle_table && vehicle_count;
    uint32_t n = 0;
    if (!o.table || !mem::read(vehicle_count, n))
        return o;
    for (uint32_t i = 0; i < n && i < pn::MAX_CARS; i++) {
        uintptr_t car = ptr(vehicle_table, 8 * size_t(i));
        if (!car || chassis_body(car) != body)
            continue;
        o.slot = int(i);
        uint8_t id = 0xff, ai = 0;
        mem::read(car + CAR_VEHICLE_ID, id);
        mem::read(car + CAR_IS_AI, ai);
        o.vehicle_id = id;
        o.ai = ai != 0;
        uintptr_t susp = wheel_fields ? ptr(car, CAR_SUSPENSION) : 0;
        if (!susp)
            return o;
        o.wheels = true;
        for (int w = 0; w < 4; w++) {
            uintptr_t wheel = ptr(susp, SUSPENSION_WHEELS + 8 * size_t(w));
            pn::Corner &c = o.corners[w];
            c.read = wheel && mem::read(wheel + pr::WHEEL_SPIN, c.spin) &&
                     mem::read(wheel + pr::WHEEL_SLIP_ANGLE, c.slip_angle) &&
                     mem::read(wheel + pr::WHEEL_SLIP_RATIO, c.slip_ratio);
        }
        return o;
    }
    return o;
}

void log_line(const std::string &line) { swofty::log("%s", line.c_str()); }

constinit pn::Checker checker{&log_line, &owner_of};
constinit pn::StepStart step_start{&log_line, &owner_of};
constinit pr::Tally tally{&log_line};

uintptr_t world_of(void *stage)
{
    return *reinterpret_cast<const uintptr_t *>(reinterpret_cast<uintptr_t>(stage) + pn::STAGE_WORLD);
}

std::mutex report_lock;
LARGE_INTEGER qpf{}, window_qpc{};
uint64_t window_tsc = 0;
bool window_open = false;

void report()
{
    std::unique_lock<std::mutex> hold(report_lock, std::try_to_lock);
    if (!hold.owns_lock())
        return;
    LARGE_INTEGER q;
    QueryPerformanceCounter(&q);
    uint64_t now = __builtin_ia32_rdtsc();
    if (!window_open) {
        QueryPerformanceFrequency(&qpf);
        window_qpc = q;
        window_tsc = now;
        window_open = true;
        checker.take();
        return;
    }
    double seconds = double(q.QuadPart - window_qpc.QuadPart) / double(qpf.QuadPart);
    if (seconds < pn::REPORT_SECONDS || now <= window_tsc)
        return;
    double ns_per_tick = seconds * 1e9 / double(now - window_tsc);
    pn::Window w = checker.take();
    window_qpc = q;
    window_tsc = now;
    swofty::log("%s", pn::perf_line(w, seconds, ns_per_tick).c_str());
}

void finish_step(void *stage)
{
    uintptr_t world = world_of(stage);
    bool pending = world && *reinterpret_cast<const uint32_t *>(world + pn::WORLD_STATE) != 0;
    runtime::session_freeze::step(orig_finish_step, stage);
    if (!pending)
        return;
    checker.session(runtime::session_serial());
    uint64_t ticks = 0;
    if (checker.step(world, ticks).nonfinite)
        step_start.finished(world, checker.steps(), read_chassis());
    if (checker.steps() % pn::REPORT_CHECK_STEPS == 1)
        report();
}

// Whether this session may be repaired, asked only when a car needs it and kept for the session once the game mode is
// known. Physics thread only.
bool repair_here(uint64_t session)
{
    static uint64_t known = ~uint64_t(0), said = ~uint64_t(0);
    static bool allowed = false;
    if (session == known)
        return allowed;
    const bool room = swofty_core::apply::moments::room_boot() || runtime::online_career_in_room();
    const std::string mode = swofty_core::apply::moments::current_mode("the physics non-finite repair");
    const char *shared = swofty_core::weather::shared_session(mode, room);
    if (room || mode != "unknown") {
        known = session;
        allowed = !*shared;
    }
    if (*shared && said != session) {
        said = session;
        swofty::log("[phys] non-finite repair off in this session: %s", shared);
    }
    return !*shared;
}

void repair_cars(uint64_t step, const pn::Chassis &cars)
{
    const auto read = [](uintptr_t at, uintptr_t &out) { return mem::read(at, out); };
    for (uint32_t slot = 0; slot < pn::MAX_CARS; slot++) {
        const uintptr_t body = cars.body[slot];
        if (!body)
            continue;
        const uint8_t bad = pn::fields(body);
        const pr::Action what = pr::action(bad);
        if (what == pr::Action::none)
            continue;
        const uint64_t session = runtime::session_serial();
        const auto name = [body] { return pn::owner_text(owner_of(body)); };
        if (what == pr::Action::position_bad) {
            tally.position_bad(session, int(slot), step, name);
            continue;
        }
        if (!repair_here(session))
            continue;
        const uintptr_t car = ptr(vehicle_table, 8 * size_t(slot));
        if (!pr::leads_back(body, car, read)) {
            tally.not_the_car(session, int(slot), step, name);
            continue;
        }
        tally.repaired(session, int(slot), step, bad, name, [body, bad, car] {
            pr::zero_velocities(body, bad);
            int wheels = 0;
            const uintptr_t susp = wheel_fields ? ptr(car, CAR_SUSPENSION) : 0;
            for (int w = 0; susp && w < 4; w++) {
                uintptr_t wheel = ptr(susp, SUSPENSION_WHEELS + 8 * size_t(w));
                if (wheel && mem::readable(wheel + pr::WHEEL_SPIN, pr::WHEEL_SLIP_RATIO + 4 - pr::WHEEL_SPIN))
                    wheels += pr::zero_wheel(wheel);
            }
            return wheels;
        });
    }
}

void run_substeps(void *stage, float dt)
{
    if (uintptr_t world = world_of(stage)) {
        const pn::Chassis cars = read_chassis();
        const uint64_t step = checker.steps() + 1;
        // The check reads first, so its line shows the values as they arrived.
        if (start_check)
            step_start.began(world, step, cars);
        if (repair_on)
            repair_cars(step, cars);
    }
    orig_run_substeps(stage, dt);
}

void armed()
{
    car_table = runtime::build_proof::proven_on(live_car::CAR_TABLE, runtime::running_build());
    wheel_fields = runtime::build_proof::proven_on(live_car::WHEEL_FIELDS, runtime::running_build());
    if (car_table && swofty::api) {
        swofty_core::capacity::VehicleTable t = swofty_core::capacity::live_vehicle_table();
        vehicle_table = t.table;
        vehicle_count = t.count;
    }
    if (car_table && (!vehicle_table || !vehicle_count))
        swofty::log("[phys] non-finite log: g_Sess_VehicleTable or g_Sess_VehicleCount does not resolve on this build, so "
                    "its lines do not name the car a body belongs to");
    if (repair_on && car_table)
        swofty::log("[phys] non-finite repair armed: a car whose velocity is not finite and whose position is gets its "
                    "velocity set to zero before the step (not in rooms or online game modes)");
    if (repair_on && !car_table)
        swofty::log("[phys] non-finite repair off: the car table is not proven on this build");
    if (start_check)
        swofty::log("[phys] non-finite step start check armed: each car whose velocity is not finite is logged once, "
                    "saying whether it already was when the step began");
}

class PhysNonfiniteLog final : public guards::SiteGuard {
public:
    PhysNonfiniteLog()
        : SiteGuard(guards::CoreSetId::phys_nonfinite,
                    {
                        .set = MIXIN,
                        .name = "[phys] non-finite log",
                        .env = "SWOFTY_PHYS_NONFINITE_LOG",
                        .needs = {FINISH_STEP},
                        .mixins = {{FINISH_STEP, SWOFTY_MIXIN_WRAP, 100, (void *)&finish_step, (void **)&orig_finish_step}},
                        .armed = "each physics body that holds a value that is not finite after a step is logged once",
                        .on_armed = &armed,
                    })
    {
    }

private:
    bool admit() override { return runtime::holds(GATE); }

    void extend(runtime::CoreMixins &set) override
    {
        char v[16] = {};
        const bool start = !guards::env_off(START_ENV, v);
        if (!start)
            swofty::log("[phys] non-finite step start check off (SWOFTY_PHYS_PRESTEP_LOG=%s)", v);
        const bool repair = !guards::env_off(REPAIR_ENV, v);
        if (!repair)
            swofty::log("[phys] non-finite repair off (SWOFTY_PHYS_NONFINITE_REPAIR=%s)", v);
        if (!start && !repair)
            return;
        if (!swofty::api->resolve(RUN_SUBSTEPS)) {
            swofty::log("[phys] non-finite step start check and repair off: Ne_PhysUpdateStage_RunSubsteps is not "
                        "resolved on this build");
            return;
        }
        start_check = start;
        repair_on = repair;
        set.mixins.push_back({RUN_SUBSTEPS, SWOFTY_MIXIN_WRAP, 100, (void *)&run_substeps, (void **)&orig_run_substeps});
    }
};

PhysNonfiniteLog guard;

}

namespace runtime {

void phys_nonfinite_session_end() { tally.end_session(); }

}
