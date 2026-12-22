#pragma once

#include <cstddef>
#include <cstdint>
#include <cstring>

namespace runtime::race_end_probe {

constexpr size_t ENTRY_BYTES = 0x130;
constexpr size_t MAX_CARS = 32;
constexpr size_t MAX_CALLERS = 6;
constexpr size_t MAX_FRAMES = 8;
constexpr uint64_t DUMP_AFTER_MS = 250;
constexpr uint64_t NEW_RACE_AFTER_MS = 300000;
constexpr uint8_t STATUS_FINISHED = 3;

constexpr size_t OFF_ID = 0x0, OFF_STATUS = 0x18, OFF_FINISH_FLAG = 0x125;
constexpr size_t OFF_PROGRESS = 0x8, OFF_PROGRESS_MASK = 0x10;
constexpr size_t OFF_TIME = 0x28, OFF_TIME_MASK = 0x30;
constexpr size_t OFF_PENALTY = 0x38, OFF_PENALTY_MASK = 0x40;
constexpr size_t OFF_REQUEST_STATUS = 0x11d, OFF_REQUEST_REASON = 0x11e, OFF_PENDING = 0x11f;
constexpr uint8_t STATUS_RUNNING = 2;
constexpr size_t OFF_MANAGER_SETTINGS = 0x1a8, OFF_BOUND = 0xdf0, OFF_BOUND_MASK = 0xdf8;
constexpr size_t OFF_SESSION_TYPE = 0x4;
constexpr uint32_t FIRST_RACE_SESSION = 15, LAST_RACE_SESSION = 17;
constexpr float MIN_RACE_LAPS = 1.0f, MAX_RACE_LAPS = 200.0f, OVER_SLACK = 0.001f;
constexpr unsigned MAX_OVER_LOGS = 30;

struct Row {
    uint8_t id = 0;
    uint8_t status = 0;
    uint8_t finish_flag = 0;
    float progress = 0;
    double race_time = 0;
    double penalty = 0;
    uint8_t sort_mode = 0;
};

inline uint32_t u32(const uint8_t *e, size_t at)
{
    uint32_t v;
    std::memcpy(&v, e + at, sizeof v);
    return v;
}

inline uint64_t u64(const uint8_t *e, size_t at)
{
    uint64_t v;
    std::memcpy(&v, e + at, sizeof v);
    return v;
}

inline Row decode(const uint8_t *e, uint8_t sort_mode)
{
    Row r;
    r.id = e[OFF_ID];
    r.status = e[OFF_STATUS];
    r.finish_flag = e[OFF_FINISH_FLAG];
    r.sort_mode = sort_mode;
    uint32_t p = u32(e, OFF_PROGRESS) ^ u32(e, OFF_PROGRESS_MASK);
    std::memcpy(&r.progress, &p, sizeof p);
    uint64_t t = u64(e, OFF_TIME) ^ u64(e, OFF_TIME_MASK);
    std::memcpy(&r.race_time, &t, sizeof t);
    uint64_t pen = u64(e, OFF_PENALTY) ^ u64(e, OFF_PENALTY_MASK);
    std::memcpy(&r.penalty, &pen, sizeof pen);
    return r;
}

inline double total(const Row &r) { return r.sort_mode == 0 ? r.race_time + r.penalty : r.race_time; }

inline bool bound_usable(float bound) { return bound >= MIN_RACE_LAPS && bound <= MAX_RACE_LAPS; }

inline bool over_race(float laps, float bound) { return bound_usable(bound) && laps > bound + OVER_SLACK; }

inline bool clampable(const uint8_t *e)
{
    return e[OFF_STATUS] == STATUS_RUNNING && e[OFF_REQUEST_STATUS] == STATUS_FINISHED && e[OFF_PENDING] != 0;
}

inline float clamp_laps(float laps, float bound, const uint8_t *e)
{
    return over_race(laps, bound) && clampable(e) ? bound : laps;
}

inline float bound_from(uint32_t a, uint32_t b)
{
    float v = float(a ^ b);
    return bound_usable(v) ? v : 0.0f;
}

inline bool race_session(uint32_t type) { return type >= FIRST_RACE_SESSION && type <= LAST_RACE_SESSION; }

inline float session_bound(uint32_t type, uint32_t a, uint32_t b) { return race_session(type) ? bound_from(a, b) : 0.0f; }

inline bool worth_noting(const Row &r) { return r.status == STATUS_FINISHED || r.finish_flag != 0; }

class Budget {
public:
    bool take()
    {
        if (n_ >= MAX_OVER_LOGS)
            return false;
        n_++;
        return true;
    }
    void reset() { n_ = 0; }

private:
    unsigned n_ = 0;
};

class Callers {
public:
    bool note(uint64_t caller)
    {
        for (size_t i = 0; i < n_; i++)
            if (seen_[i] == caller)
                return false;
        if (n_ == MAX_CALLERS)
            return false;
        seen_[n_++] = caller;
        return true;
    }
    void reset() { n_ = 0; }
    size_t size() const { return n_; }

private:
    uint64_t seen_[MAX_CALLERS] = {};
    size_t n_ = 0;
};

class Snapshot {
public:
    void note(const Row &r)
    {
        for (size_t i = 0; i < n_; i++) {
            if (rows_[i].id == r.id) {
                rows_[i] = r;
                return;
            }
        }
        if (n_ < MAX_CARS)
            rows_[n_++] = r;
    }
    size_t size() const { return n_; }
    const Row &at(size_t i) const { return rows_[i]; }
    void reset() { n_ = 0; }
    void sort_by_id()
    {
        for (size_t i = 1; i < n_; i++) {
            Row k = rows_[i];
            size_t j = i;
            while (j > 0 && rows_[j - 1].id > k.id) {
                rows_[j] = rows_[j - 1];
                j--;
            }
            rows_[j] = k;
        }
    }

private:
    Row rows_[MAX_CARS];
    size_t n_ = 0;
};

class Race {
public:
    bool begin(uint64_t now_ms)
    {
        bool fresh = last_ms_ == 0 || now_ms - last_ms_ >= NEW_RACE_AFTER_MS;
        last_ms_ = now_ms;
        if (fresh) {
            first_finished_ms_ = 0;
            dumped_ = false;
        }
        return fresh;
    }

    bool finished_seen(uint64_t now_ms)
    {
        if (!first_finished_ms_)
            first_finished_ms_ = now_ms;
        return due(now_ms);
    }

    bool due(uint64_t now_ms) const { return first_finished_ms_ && !dumped_ && now_ms - first_finished_ms_ >= DUMP_AFTER_MS; }

    void dumped() { dumped_ = true; }
    bool dumped_already() const { return dumped_; }

private:
    uint64_t last_ms_ = 0;
    uint64_t first_finished_ms_ = 0;
    bool dumped_ = false;
};

}
