#pragma once

#include <cstdint>

// The vehicle capacity every raised engine table is sized from: 60 race cars and the safety car, rounded up to the 64
// the AI's u64 per-car masks can hold. A raised table holds VEHICLES entries, a raised index bound is VEHICLES - 1 and
// a raised count bound is VEHICLES; no guard or plan writes a car count of its own.
namespace swofty_core::capacity {

inline constexpr uint32_t VEHICLES = 64;

}
