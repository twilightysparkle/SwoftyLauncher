#include "core/guards/cars/tow_pass_logic.hpp"
#include "core/guards/env.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstring>

#if defined(__FMA__)
#error "the slipstream pass rounds every product on its own, as the game's mulps does: build it with -mno-fma"
#endif

// The physics pre-advance's slipstream pass for more than 26 cars (re/bindings/car/site_Car_PhysicsPreAdvance_TowStart.json
// and site_Car_PhysicsPreAdvance_CarsAdvance.json; F1_25.exe+0x46416cd and +0x46423f4 on the KB build).
//
// Car_Physics_PreAdvance runs once per physics step: it works out every car's slipstream (tow_pass_logic.hpp), then
// advances each car, through the job system when it has workers. Its slipstream pass holds 26 cars; with more it
// writes past its stack arrays and pair tables over its own frame, and cars n and n + 32 share one bit of its mask.
//
// site_Car_PhysicsPreAdvance_TowStart is the xor edi, edi after its lea rdx, g_Sess_VehicleTable, reached when there are
// two cars or more: r12 holds the vehicle count and rdx the table, as the function reads them (the core's block once the
// vehicle table plan applied), and xmm1 the step. Up to 26 cars the guard leaves the game's pass alone. Above that it
// reads every car, runs the pass in the core, writes each car's tow state and continues at
// site_Car_PhysicsPreAdvance_CarsAdvance, where the game's code that advances the cars starts: it reads the count again,
// and the step from xmm6 and the stack, which hold what they held on entry.
//
// SWOFTY_TOW_PASS_CHECK=1 (diagnostics) also runs the core's pass beside the game's up to 26 cars, writes nothing, and
// compares the two at site_Car_PhysicsPreAdvance_CarsAdvance. `[tow] check` lines, at 1, 4, 16, ... steps and every 30
// seconds, give the steps compared, the cars compared over them, the pairs that pulled (a car in another's tow), the
// cars towed and the cars whose fields differ, the first 8 in full.
//
// SWOFTY_TOW_PASS=0 turns it off.

namespace {

namespace tp = runtime::tow_pass;
namespace at = runtime::tow_pass::at;
namespace guards = swofty_core::guards;

constexpr const char *MIXIN = "swofty_core.dll (slipstream pass)";
constexpr const char *START = "site_Car_PhysicsPreAdvance_TowStart";
constexpr const char *ADVANCE = "site_Car_PhysicsPreAdvance_CarsAdvance";
constexpr const char *CHECK_ENV = "SWOFTY_TOW_PASS_CHECK";
constexpr uint32_t SHOWN = 8;
constexpr uint64_t SUMMARY_MS = 30000;

constexpr const char *GATE_BINDINGS[] = {START, ADVANCE};
const runtime::build_proof::Gate GATE{"the slipstream pass", &tp::FIELDS, GATE_BINDINGS};

uintptr_t advance = 0;
bool checking = false;
std::atomic<uint32_t> last_cars{0};

// The core's pass of a step the game's pass runs, from START to ADVANCE on the step's thread.
struct Check {
    bool armed = false;
    uint32_t n = 0;
    uint32_t pairs = 0;
    uintptr_t cars[tp::CARS] = {};
    tp::Tow want[tp::CARS] = {};
};
thread_local Check *pending = nullptr;
std::atomic<uint64_t> steps{0}, compared_cars{0}, pulled{0}, towed{0}, differing{0}, summary_at{0};

template <class T> T load(uintptr_t address)
{
    T v;
    std::memcpy(&v, reinterpret_cast<const void *>(address), sizeof v);
    return v;
}

template <class T> void store(uintptr_t address, T v) { std::memcpy(reinterpret_cast<void *>(address), &v, sizeof v); }

void read(uintptr_t car, tp::Car &c)
{
    uintptr_t aero = load<uintptr_t>(car + at::core_aero), chassis = load<uintptr_t>(car + at::chassis);
    c.racing = load<uint32_t>(car + at::state) != at::retired_state &&
               load<uint32_t>(car + at::physics_mode) != at::parked_mode && (load<uint8_t>(car + at::flags) & at::flag_racing) &&
               load<uint8_t>(aero + at::tows);
    c.may_tow = tp::may_tow(load<uint8_t>(aero + at::tows_always), load<float>(car + at::tow_speed),
                            load<float>(car + at::tow_min_speed));
    std::memcpy(c.position, reinterpret_cast<const void *>(chassis + at::position), sizeof c.position);
    std::memcpy(c.velocity, reinterpret_cast<const void *>(chassis + at::velocity), sizeof c.velocity);
    std::memcpy(c.forward, reinterpret_cast<const void *>(chassis + at::forward), sizeof c.forward);
    std::memcpy(c.axis, reinterpret_cast<const void *>(chassis + at::axis), sizeof c.axis);
    uintptr_t f1_aero = c.racing && c.may_tow ? load<uintptr_t>(car + at::f1_aero) : 0;
    c.key = f1_aero ? tp::bits_float(load<uint32_t>(f1_aero + at::key) ^ load<uint32_t>(f1_aero + at::key_mask)) : 0.0f;
    c.time = load<float>(aero + at::time);
    c.id = load<uint8_t>(car + at::vehicle_id);
    c.leader = load<uint8_t>(aero + at::leader);
}

tp::Tow written(uintptr_t car)
{
    uintptr_t aero = load<uintptr_t>(car + at::core_aero);
    tp::Tow t;
    t.factor = load<float>(aero + at::factor);
    t.time = load<float>(aero + at::time);
    t.gap = load<float>(aero + at::gap);
    t.leader = load<uint8_t>(aero + at::leader);
    return t;
}

void write(uintptr_t car, const tp::Tow &t)
{
    uintptr_t aero = load<uintptr_t>(car + at::core_aero);
    store(aero + at::factor, t.factor);
    store(aero + at::time, t.time);
    store(aero + at::gap, t.gap);
    if (t.led)
        store(aero + at::leader, t.leader);
}

uint32_t solve(const uintptr_t *table, uint32_t n, float dt, uintptr_t *cars, tp::Tow *out)
{
    tp::Car in[tp::CARS];
    n = n < tp::CARS ? n : tp::CARS;
    for (uint32_t i = 0; i < n; i++) {
        cars[i] = table[i];
        read(cars[i], in[i]);
    }
    return tp::solve(in, n, dt, out);
}

bool summary_due(uint64_t step)
{
    uint64_t now = GetTickCount64(), last = summary_at.load();
    bool power = (step & (step - 1)) == 0 && (__builtin_ctzll(step) % 2) == 0;
    if (!power && now - last < SUMMARY_MS)
        return false;
    return summary_at.compare_exchange_strong(last, now) || power;
}

void start(SwoftyContext *c)
{
    uint32_t n = uint32_t(c->r12 & 0xff);
    const uintptr_t *table = reinterpret_cast<const uintptr_t *>(c->rdx);
    float dt = c->xmm1.f32[0];
    if (n > tp::STOCK_CARS) {
        uintptr_t cars[tp::CARS];
        tp::Tow out[tp::CARS];
        solve(table, n, dt, cars, out);
        n = n < tp::CARS ? n : tp::CARS;
        for (uint32_t i = 0; i < n; i++)
            write(cars[i], out[i]);
        if (last_cars.exchange(n) != n)
            swofty::log("[tow] slipstream pass: %u cars, more than the game's pass holds (%u): the core runs it", n,
                        tp::STOCK_CARS);
        c->rip = advance;
        return;
    }
    if (!checking)
        return;
    if (!pending)
        pending = new Check;
    pending->pairs = solve(table, n, dt, pending->cars, pending->want);
    pending->n = n;
    pending->armed = true;
}

void compared(SwoftyContext *)
{
    if (!pending || !pending->armed)
        return;
    pending->armed = false;
    uint64_t step = steps.fetch_add(1) + 1, led = 0;
    for (uint32_t i = 0; i < pending->n; i++) {
        tp::Tow got = written(pending->cars[i]);
        const tp::Tow &want = pending->want[i];
        led += want.led ? 1 : 0;
        uint32_t fields = tp::differs(got, want);
        if (!fields)
            continue;
        if (differing.fetch_add(1) < SHOWN)
            swofty::log("[tow] check: step %llu, car %u of %u differs (fields 0x%x): game factor %08x time %08x gap %08x "
                        "leader %u, core %08x %08x %08x %u",
                        (unsigned long long)step, i, pending->n, fields, tp::float_bits(got.factor), tp::float_bits(got.time),
                        tp::float_bits(got.gap), got.leader, tp::float_bits(want.factor), tp::float_bits(want.time),
                        tp::float_bits(want.gap), want.leader);
    }
    uint64_t cars_now = compared_cars.fetch_add(pending->n) + pending->n;
    uint64_t pulled_now = pulled.fetch_add(pending->pairs) + pending->pairs;
    uint64_t towed_now = towed.fetch_add(led) + led;
    if (summary_due(step))
        swofty::log("[tow] check: %llu steps compared (%llu cars, %llu pairs pulled, %llu cars towed), %llu cars differ",
                    (unsigned long long)step, (unsigned long long)cars_now, (unsigned long long)pulled_now,
                    (unsigned long long)towed_now, (unsigned long long)differing.load());
}

class TowPass final : public guards::SiteGuard {
public:
    TowPass()
        : SiteGuard(guards::CoreSetId::tow_pass,
                    {
                        .set = MIXIN,
                        .name = "[tow] slipstream pass",
                        .env = "SWOFTY_TOW_PASS",
                        .keeps = {{ADVANCE, &advance}},
                        .needs = {START, ADVANCE},
                        .mixins = {{START, SWOFTY_MIXIN_SITE, 100, (void *)&start, nullptr}},
                        .armed = "the slipstream pass of a step with more than 26 cars runs in the core, up to 26 the game's",
                    })
    {
    }

private:
    bool admit() override { return runtime::holds(GATE); }

    void extend(runtime::CoreMixins &set) override
    {
        char v[16] = {};
        DWORD k = GetEnvironmentVariableA(CHECK_ENV, v, sizeof v);
        if (!k || k >= sizeof v || guards::switch_off(v))
            return;
        checking = true;
        set.mixins.push_back({ADVANCE, SWOFTY_MIXIN_SITE, 100, (void *)&compared, nullptr});
        swofty::log("[tow] check on (%s): the core's pass runs beside the game's up to %u cars and the two are compared",
                    CHECK_ENV, tp::STOCK_CARS);
    }
};

TowPass guard;

}
