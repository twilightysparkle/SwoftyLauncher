#pragma once

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>

namespace runtime::pit_probe {

constexpr size_t MAX_PAIRS = 16;
constexpr size_t NAME_SIZE = 24;
constexpr size_t DEBUG_SLOTS = 4;
constexpr size_t PAIRS_ARMED = DEBUG_SLOTS / 2;
constexpr size_t SLOTS = 1024;

constexpr uint8_t KIND_THUNK = 0;
constexpr uint8_t KIND_THROUGH = 1;
constexpr uint8_t KIND_DIRECT = 2;

struct Pair {
    char name[NAME_SIZE] = {};
    uint64_t thunk = 0;
    uint64_t body = 0;
};

struct Spec {
    Pair pairs[MAX_PAIRS];
    size_t count = 0;
};

inline bool number(const char *&p, uint64_t &out)
{
    char *end = nullptr;
    unsigned long long v = std::strtoull(p, &end, 0);
    if (end == p)
        return false;
    out = v;
    p = end;
    return true;
}

inline bool parse(const char *text, Spec &out, char *error, size_t n)
{
    out = Spec{};
    const char *p = text ? text : "";
    while (*p) {
        if (out.count == MAX_PAIRS) {
            std::snprintf(error, n, "more than %zu pairs", MAX_PAIRS);
            return false;
        }
        Pair pair;
        size_t len = 0;
        while (*p && *p != ':' && *p != ',') {
            if (len + 1 == NAME_SIZE) {
                std::snprintf(error, n, "pair %zu: a name longer than %zu characters", out.count + 1, NAME_SIZE - 1);
                return false;
            }
            pair.name[len++] = *p++;
        }
        if (!len || *p != ':') {
            std::snprintf(error, n, "pair %zu: expected name:thunk:body", out.count + 1);
            return false;
        }
        p++;
        if (!number(p, pair.thunk) || *p != ':') {
            std::snprintf(error, n, "%s: the thunk is not a number", pair.name);
            return false;
        }
        p++;
        if (!number(p, pair.body) || (*p && *p != ',')) {
            std::snprintf(error, n, "%s: the body is not a number", pair.name);
            return false;
        }
        if (!pair.thunk || !pair.body || pair.thunk == pair.body) {
            std::snprintf(error, n, "%s: the thunk and the body must be two non-zero addresses", pair.name);
            return false;
        }
        for (size_t i = 0; i < out.count; i++)
            if (out.pairs[i].thunk == pair.thunk || out.pairs[i].body == pair.body || out.pairs[i].thunk == pair.body ||
                out.pairs[i].body == pair.thunk) {
                std::snprintf(error, n, "%s: an address of %s again", pair.name, out.pairs[i].name);
                return false;
            }
        out.pairs[out.count++] = pair;
        if (*p == ',')
            p++;
    }
    if (!out.count) {
        std::snprintf(error, n, "no pairs");
        return false;
    }
    return true;
}

// The pairs whose thunk and body hold the debug registers in period `period`: all of them when they fit, else two
// consecutive pairs, moving on by two each period so every pair comes round.
inline size_t armed(uint64_t period, size_t count, size_t (&out)[PAIRS_ARMED])
{
    if (!count)
        return 0;
    if (count <= PAIRS_ARMED) {
        for (size_t i = 0; i < count; i++)
            out[i] = i;
        return count;
    }
    size_t first = size_t((period * PAIRS_ARMED) % count);
    for (size_t i = 0; i < PAIRS_ARMED; i++)
        out[i] = (first + i) % count;
    return PAIRS_ARMED;
}

struct Hit {
    bool hit = false;
    size_t pair = 0;
    bool body = false;
};

inline Hit match(const Spec &s, uint64_t base, uint64_t rip)
{
    for (size_t i = 0; i < s.count; i++) {
        if (base + s.pairs[i].thunk == rip)
            return {true, i, false};
        if (base + s.pairs[i].body == rip)
            return {true, i, true};
    }
    return {};
}

// What a body entry was: through the thunk when this thread's flag for the pair is up (it went down the thunk's jmp
// just before), else direct.
inline uint8_t body_kind(uint32_t &flags, size_t pair)
{
    uint32_t bit = uint32_t(1) << pair;
    bool through = (flags & bit) != 0;
    flags &= ~bit;
    return through ? KIND_THROUGH : KIND_DIRECT;
}

inline void thunk_entered(uint32_t &flags, size_t pair) { flags |= uint32_t(1) << pair; }

struct Event {
    uint8_t pair = 0;
    uint8_t kind = 0;
    uint32_t tid = 0;
    uint64_t caller = 0;
};

// Each distinct (pair, kind, thread, caller) once, from any thread, without locks or allocation (a vectored handler
// writes it). A slot is claimed by a compare-exchange on its state, filled, then published; a duplicate raced in by two
// threads at once costs one more line.
class Table {
public:
    // True when the event is new and was kept.
    bool note(const Event &e)
    {
        size_t start = size_t(hash(e) % SLOTS);
        for (size_t k = 0; k < SLOTS; k++) {
            Slot &s = slots_[(start + k) % SLOTS];
            uint32_t state = s.state.load(std::memory_order_acquire);
            if (state == PUBLISHED) {
                if (same(s, e))
                    return false;
                continue;
            }
            if (state == CLAIMED)
                continue;
            uint32_t expected = FREE;
            if (!s.state.compare_exchange_strong(expected, CLAIMED, std::memory_order_acq_rel))
                continue;
            s.pair = e.pair;
            s.kind = e.kind;
            s.tid = e.tid;
            s.caller = e.caller;
            s.state.store(PUBLISHED, std::memory_order_release);
            size_.fetch_add(1, std::memory_order_relaxed);
            return true;
        }
        dropped_.fetch_add(1, std::memory_order_relaxed);
        return false;
    }

    template <class F> void each_new(F &&f)
    {
        for (size_t i = 0; i < SLOTS; i++) {
            Slot &s = slots_[i];
            if (s.state.load(std::memory_order_acquire) != PUBLISHED || s.logged)
                continue;
            s.logged = true;
            f(Event{s.pair, s.kind, s.tid, s.caller});
        }
    }

    size_t size() const { return size_.load(std::memory_order_relaxed); }
    uint64_t dropped() const { return dropped_.load(std::memory_order_relaxed); }

private:
    static constexpr uint32_t FREE = 0;
    static constexpr uint32_t CLAIMED = 1;
    static constexpr uint32_t PUBLISHED = 2;

    struct Slot {
        std::atomic<uint32_t> state{FREE};
        uint8_t pair = 0;
        uint8_t kind = 0;
        uint32_t tid = 0;
        uint64_t caller = 0;
        bool logged = false;
    };

    static uint64_t hash(const Event &e)
    {
        uint64_t h = e.caller * 0x9e3779b97f4a7c15ull;
        h ^= (uint64_t(e.tid) << 16) ^ (uint64_t(e.pair) << 8) ^ e.kind;
        return h ^ (h >> 29);
    }

    static bool same(const Slot &s, const Event &e)
    {
        return s.pair == e.pair && s.kind == e.kind && s.tid == e.tid && s.caller == e.caller;
    }

    Slot slots_[SLOTS];
    std::atomic<size_t> size_{0};
    std::atomic<uint64_t> dropped_{0};
};

inline const char *kind_text(uint8_t kind)
{
    switch (kind) {
    case KIND_THUNK:
        return "thunk";
    case KIND_THROUGH:
        return "body through its thunk";
    default:
        return "body NOT through its thunk";
    }
}

// DR7 for execute breakpoints on the first `count` debug registers: local enable bits, condition 00 (execute), length
// 00 (one byte).
inline uint64_t dr7_for(size_t count)
{
    uint64_t v = 0;
    for (size_t i = 0; i < count && i < DEBUG_SLOTS; i++)
        v |= uint64_t(1) << (i * 2);
    return v;
}

}
