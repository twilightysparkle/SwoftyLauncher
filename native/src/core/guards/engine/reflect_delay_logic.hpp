#pragma once
#include <atomic>
#include <cstdint>

namespace runtime::reflect_delay {

constexpr float LIMIT_SECONDS = 21.0f;
constexpr uint64_t NEW_RECORD_STRIDE_LEVEL = 0x24;
constexpr int64_t UPDATE_LEVEL_FROM_RBX = -0x74 + 0x24;

inline float limit_frames(uint32_t sample_rate) { return LIMIT_SECONDS * float(sample_rate); }

inline bool too_far(float frames, uint32_t sample_rate) { return frames > limit_frames(sample_rate); }

inline uint32_t extra_metres(float frames, uint32_t sample_rate, float speed_of_sound)
{
    if (!sample_rate || !(frames > 0) || !(speed_of_sound > 0))
        return 0;
    float metres = frames / float(sample_rate) * speed_of_sound;
    return metres < 1e9f ? uint32_t(metres) : 1000000000u;
}

struct Dropped {
    std::atomic<uint64_t> count{0};
    std::atomic<uint32_t> longest{0};

    void note(uint32_t metres)
    {
        count.fetch_add(1, std::memory_order_relaxed);
        uint32_t seen = longest.load(std::memory_order_relaxed);
        while (metres > seen && !longest.compare_exchange_weak(seen, metres, std::memory_order_relaxed)) {
        }
    }

    bool take(uint64_t &times, uint32_t &metres)
    {
        times = count.exchange(0, std::memory_order_relaxed);
        metres = longest.exchange(0, std::memory_order_relaxed);
        return times != 0;
    }
};

}
