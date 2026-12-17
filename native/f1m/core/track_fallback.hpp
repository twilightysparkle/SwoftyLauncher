#pragma once
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <string>

namespace f1m {

enum class TrackGetter { data, autogen };

constexpr uint8_t TRACK_FALLBACK_ID = 28;
constexpr uintptr_t TRACK_MISS = 8;
constexpr uintptr_t TRACK_FOUND_MIN = 0x10;
constexpr size_t SIM_TRACK_ID = 0x5d5df;
constexpr size_t SIM_OWNER = 0x5d610;
constexpr size_t OWNER_TRACK_DATA = 0x430;
constexpr size_t TRACK_DATA_AUTOGEN = 0x120;
constexpr size_t TRACK_STRIDE = 0x1d0;
constexpr size_t AUTOGEN_STRIDE = 0x2c8;

namespace tset {

constexpr size_t ELEMENTS = 0x30, COUNT = 0x38, FREE = 0x64, INLINE_HASH = 0x68, HASH = 0x70, HASH_SIZE = 0x78;

template <class T> inline T load(const uint8_t *p, size_t off)
{
    T v;
    std::memcpy(&v, p + off, sizeof v);
    return v;
}

inline uintptr_t find(const uint8_t *set, uint8_t key, size_t stride)
{
    if (!set || load<int32_t>(set, COUNT) == load<int32_t>(set, FREE))
        return 0;
    auto *buckets = reinterpret_cast<const uint8_t *>(load<uintptr_t>(set, HASH));
    if (!buckets)
        buckets = set + INLINE_HASH;
    int64_t mask = static_cast<int64_t>(load<int32_t>(set, HASH_SIZE)) - 1;
    int32_t at = load<int32_t>(buckets, static_cast<size_t>(mask & key) * 4);
    auto *elements = reinterpret_cast<const uint8_t *>(load<uintptr_t>(set, ELEMENTS));
    while (at != -1) {
        const uint8_t *e = elements + static_cast<size_t>(static_cast<int64_t>(at)) * stride;
        if (e[0] == key)
            return reinterpret_cast<uintptr_t>(e) + 8;
        at = load<int32_t>(e, stride - 8);
    }
    return 0;
}

} // namespace tset

// track.fallback: the sim's two track data getters (RaceSim_GetTrackData, RaceSim_GetAutogenData) take no key: they
// look the sim's own track byte up in a TSet and answer the address 8 for a miss. A miss answers the Hungaroring's
// entry instead, looked up by the same walk with key 28; the sim's byte is never written, so another thread reading it
// meanwhile is not disturbed. May run on any thread: no locks, one log line the first time an id misses.
class TrackFallback {
public:
    using Log = std::function<void(const std::string &)>;

    void set_log(Log log) { log_ = std::move(log); }

    uintptr_t on_miss(TrackGetter getter, uintptr_t sim, uintptr_t miss)
    {
        if (!sim)
            return miss;
        auto *s = reinterpret_cast<const uint8_t *>(sim);
        uint8_t id = s[SIM_TRACK_ID];
        misses_.fetch_add(1, std::memory_order_relaxed);
        auto *owner = reinterpret_cast<const uint8_t *>(tset::load<uintptr_t>(s, SIM_OWNER));
        auto *data = owner ? reinterpret_cast<const uint8_t *>(tset::load<uintptr_t>(owner, OWNER_TRACK_DATA)) : nullptr;
        if (data && getter == TrackGetter::autogen)
            data = reinterpret_cast<const uint8_t *>(tset::load<uintptr_t>(data, TRACK_DATA_AUTOGEN));
        size_t stride = getter == TrackGetter::data ? TRACK_STRIDE : AUTOGEN_STRIDE;
        uintptr_t entry = id == TRACK_FALLBACK_ID ? 0 : tset::find(data, TRACK_FALLBACK_ID, stride);
        if (!entry) {
            if (!bare_[static_cast<int>(getter)].exchange(true))
                say("track.getter: id " + std::to_string(id) +
                    " has no data and the Hungaroring has none either; an empty entry stands in");
            return miss;
        }
        fallbacks_.fetch_add(1, std::memory_order_relaxed);
        uint64_t bit = uint64_t{1} << (id & 63);
        if (!(seen_[id >> 6].fetch_or(bit, std::memory_order_relaxed) & bit))
            say("track.getter: id " + std::to_string(id) + " has no data, using Hungaroring");
        return entry;
    }

    uint32_t misses() const { return misses_.load(); }
    uint32_t fallbacks() const { return fallbacks_.load(); }

private:
    void say(const std::string &line)
    {
        if (log_)
            log_(line);
    }

    Log log_;
    std::atomic<uint64_t> seen_[4]{};
    std::atomic<bool> bare_[2]{};
    std::atomic<uint32_t> misses_{0}, fallbacks_{0};
};

} // namespace f1m
