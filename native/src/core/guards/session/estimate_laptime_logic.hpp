#pragma once

#include <cstdint>

namespace runtime::estimate_laptime {

constexpr int LOG_FIRST = 4;

// Laps of history the virtual session keeps per vehicle.
constexpr int32_t HISTORY_LAPS = 200;
constexpr int32_t NO_RECORDED_LAP = -1;

inline bool tyre_ctx_missing(uint64_t ctx) { return ctx == 0; }

inline int32_t unlap_count(int32_t laps) { return laps < 0 ? 0 : laps > HISTORY_LAPS ? HISTORY_LAPS : laps; }

inline int32_t history_lap(int32_t lap) { return lap >= HISTORY_LAPS ? NO_RECORDED_LAP : lap; }

}
