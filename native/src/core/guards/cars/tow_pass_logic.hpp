#pragma once

#include "core/capacity/capacity.hpp"
#include "core/runtime/build_proof.hpp"

#include <cmath>
#include <cstdint>
#include <cstring>

#include <smmintrin.h>

// The slipstream pass of the physics pre-advance (Car_Physics_PreAdvance, KB 0x144641610; tow_pass.cpp), for grids
// larger than the game's pass holds. No Windows or game code, so the host unit test includes it.
//
// Every physics step the game's pass resets each car's tow state (core aero +0x30 drag factor 1, +0x34 time in a tow 0,
// +0x3c gap 0) and then, for each car b that tows (`racing` and `may_tow` below) and each other racing car j:
//   ahead = (P_j - P_b - (0.01, 0, 0)) . V_j            how far b is behind j, along j's velocity
//   reach = max(0.1, 2 |V_j . F_j|)                       how far behind j its wake reaches
//   a pair counts when 0.1 <= ahead <= reach; then, with gain from b's aero key (80 below 0.1, 8 / key up to 8, 1 above)
//   side  = |(P_j - P_b) . A_j|                           (4 lanes, chassis +0x190)
//   u     = side * (gain * rcp(ahead)),  cone = u < 0 ? 1 : 1 - u, 0 when u > 1
//   fall  = min(1, (1 - ahead * rcp(reach))^2),  pull = cone * fall
// and a pull above 0 (clamped to 1) scales b's drag factor by (1 - pull) and sets its time in a tow to the time before
// the step plus the step; the strongest pull also sets b's gap (|P_j - P_b|) and leader (+0x40, j's vehicle id).
// P is chassis +0x1c0, V chassis +0x1b0 (z at +0x1b8), F chassis +0x170, rcp the processor's reciprocal estimate.
//
// The game's pass keeps its per-car values in stack arrays of 32 and 28 floats, the cars that tow in a 32-bit mask
// (bit n and n + 32 are one bit) and its pair tables in three 0xd00-byte blocks of its frame, a row of 32 floats per
// car that tows: past STOCK_CARS vehicles it writes over its own frame. solve() is that pass with no table: the same
// operations in the same order, the same estimates (rcpss, dpps), so on one processor it gives the same bits, which
// SWOFTY_TOW_PASS_CHECK compares in game, as long as no product is fused into an FMA (tools/build_graph.py
// EXACT_FLOAT_SOURCES builds tow_pass.cpp with -ffp-contract=off -mno-fma). The game's tables only skip work: a car
// whose row holds no pair, or a pair with a car that does not race (its row holds 0, below 0.1), changes nothing.
namespace runtime::tow_pass {

namespace bp = build_proof;

// The most vehicles the game's pass holds: 26 rows of 32 floats fill each 0xd00-byte pair block.
inline constexpr uint32_t STOCK_CARS = 26;
inline constexpr uint32_t CARS = swofty_core::capacity::VEHICLES;

// The game's constants (KB .rdata, and 0x146ce8010, which Game_StaticInit_VehicleSystemTypeNames sets to 0.1).
inline constexpr float X_BIAS = 0.01f;
inline constexpr float MIN_AHEAD = 0.1f;
inline constexpr float MIN_REACH = 0.1f;
inline constexpr float NARROW_KEY = 0.1f;
inline constexpr float NARROW_GAIN = 80.0f;
inline constexpr float WIDE_KEY = 8.0f;

// CarLive, its chassis (+0x558), core aero (+0x568) and F1 aero (+0x570), as the pass reads them.
namespace at {
inline constexpr uintptr_t vehicle_id = 0xe8, state = 0x120, flags = 0x132, tow_speed = 0x1bc, tow_min_speed = 0x1c4,
                           physics_mode = 0x9f10, chassis = 0x558, core_aero = 0x568, f1_aero = 0x570;
inline constexpr uintptr_t forward = 0x170, axis = 0x190, velocity = 0x1b0, position = 0x1c0;
inline constexpr uintptr_t tows = 0x28, tows_always = 0x29, factor = 0x30, time = 0x34, gap = 0x3c, leader = 0x40;
inline constexpr uintptr_t key = 0x128, key_mask = 0x130;
inline constexpr uint32_t retired_state = 1, parked_mode = 3, flag_racing = 8;
}

// The builds whose Car_Physics_PreAdvance reads every offset in `at` at the same instructions as the KB build's: its
// body is the KB's instruction for instruction (771 of 771) on Steam 1.0.145 (0x4643e80), the EA KB build (0x46378a0)
// and EA 1.0.145 (0x463a110), with each offset used as often and at the same index (re/tools/sigport.py --witness
// 0x4641610 on the Steam exe and the two EA dumps).
inline constexpr bp::Proof FIELDS{"the slipstream pass's car, chassis and aero fields (CarLive +0xe8, +0x120, +0x132, "
                                  "+0x1bc, +0x1c4, +0x9f10; chassis +0x170..+0x1c0; core aero +0x28..+0x40; F1 aero "
                                  "+0x128, +0x130)",
                                  bp::bit(bp::Build::kb) | bp::bit(bp::Build::ea) | bp::bit(bp::Build::steam_1_0_145) |
                                      bp::bit(bp::Build::ea_1_0_145)};

// One car as the pass reads it.
struct Car {
    bool racing = false;
    bool may_tow = false;
    alignas(16) float position[4] = {};
    alignas(16) float velocity[4] = {};
    alignas(16) float forward[4] = {};
    alignas(16) float axis[4] = {};
    float key = 0;
    float time = 0;
    uint8_t id = 0;
    uint8_t leader = 0;
};

// What the pass leaves in a car's core aero.
struct Tow {
    float factor = 1;
    float time = 0;
    float gap = 0;
    uint8_t leader = 0;
    bool led = false;
};

// A car races (the game's first loop) when its state is not 1, its physics mode not 3, its flags +0x132 hold bit 3 and
// its core aero +0x28 is set, read in that order; may_tow is the second loop's test.
inline bool may_tow(uint8_t tows_always, float speed, float min_speed) { return tows_always || speed >= min_speed; }

inline float bits_float(uint32_t v)
{
    float f;
    std::memcpy(&f, &v, sizeof f);
    return f;
}

inline uint32_t float_bits(float f)
{
    uint32_t v;
    std::memcpy(&v, &f, sizeof v);
    return v;
}

inline float rcp(float x) { return _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(x))); }

__attribute__((target("sse4.1"))) inline float dot4(__m128 a, __m128 b) { return _mm_cvtss_f32(_mm_dp_ps(a, b, 0xff)); }

// The pass over cars[0, n) after a step of dt seconds: out[i] is what the game's pass leaves in car i's core aero. It
// returns how many pairs pulled (a car in another's tow, pull above 0).
__attribute__((target("sse4.1"))) inline uint32_t solve(const Car *cars, uint32_t n, float dt, Tow *out)
{
    float reach[CARS], reach_rcp[CARS];
    uint32_t pairs = 0;
    n = n < CARS ? n : CARS;
    for (uint32_t i = 0; i < n; i++) {
        out[i] = Tow{};
        out[i].leader = cars[i].leader;
        float r = std::fabs(dot4(_mm_load_ps(cars[i].velocity), _mm_load_ps(cars[i].forward)));
        r = r + r;
        reach[i] = MIN_REACH > r ? MIN_REACH : r;
        reach_rcp[i] = rcp(reach[i]);
    }
    if (n < 2)
        return 0;
    for (uint32_t b = 0; b < n; b++) {
        const Car &f = cars[b];
        if (!f.racing || !f.may_tow)
            continue;
        float gain = NARROW_KEY > f.key ? NARROW_GAIN : WIDE_KEY / f.key;
        gain = WIDE_KEY < f.key ? 1.0f : gain;
        const float time = dt + f.time;
        const float x = X_BIAS + f.position[0];
        const __m128 from = _mm_load_ps(f.position);
        float best = -1.0f;
        for (uint32_t j = 0; j < n; j++) {
            const Car &l = cars[j];
            if (j == b || !l.racing)
                continue;
            const float ahead = ((l.position[0] - x) * l.velocity[0] + (l.position[1] - f.position[1]) * l.velocity[1]) +
                                (l.position[2] - f.position[2]) * l.velocity[2];
            if (!(MIN_AHEAD <= ahead && ahead <= reach[j]))
                continue;
            const __m128 d = _mm_sub_ps(_mm_load_ps(l.position), from);
            const float u = std::fabs(dot4(d, _mm_load_ps(l.axis))) * (gain * rcp(ahead));
            float cone = u < 0.0f ? 1.0f : 1.0f - u;
            if (1.0f < u)
                cone = 0.0f;
            float fall = 1.0f - ahead * reach_rcp[j];
            fall = fall * fall;
            fall = 1.0f < fall ? 1.0f : fall;
            const float pull = cone * fall;
            const float clamped = 1.0f < pull ? 1.0f : pull;
            if (!(clamped > 0.0f))
                continue;
            pairs++;
            out[b].factor = (1.0f - clamped) * out[b].factor;
            out[b].time = time;
            if (!(pull > best))
                continue;
            best = pull;
            out[b].gap = std::sqrt(dot4(d, d));
            out[b].leader = l.id;
            out[b].led = true;
        }
    }
    return pairs;
}

// The same bits, a NaN matching any NaN.
inline bool same(float a, float b) { return float_bits(a) == float_bits(b) || (a != a && b != b); }

// Which of a car's four fields differ between two passes: bit 0 factor, 1 time, 2 gap, 3 leader.
inline uint32_t differs(const Tow &a, const Tow &b)
{
    return (same(a.factor, b.factor) ? 0u : 1u) | (same(a.time, b.time) ? 0u : 2u) | (same(a.gap, b.gap) ? 0u : 4u) |
           (a.leader == b.leader ? 0u : 8u);
}

}
