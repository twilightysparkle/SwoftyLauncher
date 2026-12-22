#pragma once
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <string>

namespace runtime::replay_angle {

inline constexpr float LIMIT = 1.0e4f;
inline constexpr uint32_t LINES = 8;

inline bool broken(float angle) { return !(angle >= -LIMIT && angle <= LIMIT); }

inline bool repair(float &angle)
{
    if (!broken(angle))
        return false;
    angle = 0.0f;
    return true;
}

struct Tally {
    std::atomic<uint32_t> repaired{0};

    bool note() { return repaired.fetch_add(1, std::memory_order_relaxed) < LINES; }
};

inline std::string line(uint32_t car, uint32_t wheel, const char *which, float value)
{
    char out[192];
    std::snprintf(out, sizeof out, "[replay] wheel angle: car %u wheel %u: the %s spin angle was %g; set to 0", car, wheel, which,
                  static_cast<double>(value));
    return out;
}

}
