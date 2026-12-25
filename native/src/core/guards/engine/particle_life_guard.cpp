#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include "core/guards/engine/particle_life_logic.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>

// Particle lifetime guard (re/bindings/render/Render_VfxJob_RunParallelForEach.json and
// re/bindings/game/g_Game_Vfx_FloatParams.json).
//
// Each frame the game copies every car's vfx values into one float vector, then runs the particle emitters as jobs
// through Render_VfxJob_RunParallelForEach. A tyre emitter takes the lifetime of its new particles from one of those
// values, and a particle dies when its age passes its lifetime. Once a car's physics state is not a number (the physics
// non-finite log) so is the value, and so is the lifetime: no age ever passes it, the emitter adds up to 500 particles
// a second and frees none, and the PARAMETER_STUDIO heap fills until the game stops with Ne heap error 0xc. The dumps of
// five such crashes hold emitters at a normal rate with a lifetime that is not a number and 1,200 to 3,500 chunks of 16
// particles each.
//
// Before the jobs run the guard reads the vector once and writes 0 over each value that is not a number, so the lifetime
// is one of the game's own again. It changes nothing in the physics: the car stays broken.
//
// SWOFTY_PARTICLE_LIFE_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace pl = runtime::particle_life;

constexpr const char *MIXIN = "swofty_core.dll (particle lifetime guard)";
constexpr const char *RUN = "Render_VfxJob_RunParallelForEach";
constexpr const char *VALUES = "g_Game_Vfx_FloatParams";

using RunJobs = void(void *, void *, const uint32_t *, uint32_t, float, float);
RunJobs *orig_run = nullptr;
uintptr_t vector = 0;
guards::LogFirst<pl::LOG_FIRST> cleared{"frames"};
std::atomic<uint64_t> runs{0}, scan_ticks{0}, first_tick{0};

uint64_t ticks()
{
    LARGE_INTEGER t;
    QueryPerformanceCounter(&t);
    return uint64_t(t.QuadPart);
}

// Logs once what the scan costs, after MEASURE_RUNS runs over a filled vector.
void measure(uint64_t values, uint64_t from, uint64_t to)
{
    uint64_t n = runs.fetch_add(1, std::memory_order_relaxed) + 1;
    if (n > pl::MEASURE_RUNS)
        return;
    if (n == 1)
        first_tick.store(from, std::memory_order_relaxed);
    uint64_t sum = scan_ticks.fetch_add(to - from, std::memory_order_relaxed) + (to - from);
    if (n != pl::MEASURE_RUNS)
        return;
    LARGE_INTEGER hz;
    QueryPerformanceFrequency(&hz);
    double f = double(hz.QuadPart);
    swofty::log("[vfx] particle lifetime guard: %llu values, %llu runs in %.1f s, %.2f us each", (unsigned long long)values,
                (unsigned long long)n, double(to - first_tick.load(std::memory_order_relaxed)) / f,
                double(sum) * 1e6 / f / double(n));
}

void run(void *context, void *jobs, const uint32_t *groups, uint32_t count, float a, float b)
{
    uint64_t begin = 0, end = 0;
    if (swofty::mem::read(vector, begin) && swofty::mem::read(vector + 8, end)) {
        uint64_t values = pl::values_in(begin, end);
        uint64_t from = values && runs.load(std::memory_order_relaxed) < pl::MEASURE_RUNS ? ticks() : 0;
        pl::Cleared c = pl::clear(reinterpret_cast<uint32_t *>(begin), values);
        if (from)
            measure(values, from, ticks());
        if (c.count)
            if (auto line = cleared.note())
                swofty::log("[vfx] %llu car value(s) for the particle effects are not a number (first at index %llu); they "
                            "are read as 0, so their particles still expire%s",
                            (unsigned long long)c.count, (unsigned long long)c.first, line.tail);
    }
    orig_run(context, jobs, groups, count, a, b);
}

guards::SiteGuard guard{guards::CoreSetId::particle_life,
                        {
                            .set = MIXIN,
                            .name = "[vfx] particle lifetime guard",
                            .env = "SWOFTY_PARTICLE_LIFE_GUARD",
                            .keeps = {{VALUES, &vector}},
                            .needs = {RUN, VALUES},
                            .mixins = {{RUN, SWOFTY_MIXIN_WRAP, 100, (void *)&run, (void **)&orig_run}},
                            .armed = "a car value that is not a number is read as 0 by the particle effects, so their "
                                     "particles expire instead of filling the PARAMETER_STUDIO heap",
                        }};

}
