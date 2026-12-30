#pragma once

#include "core/diagnostics/crash/stall_order_logic.hpp"

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>

// The last lines of the engine's decal, vehicle spawn and car manager channels, kept in memory for the load-stall
// report (core's Team HQ section reads them through SwoftyGameLogRecent) and the crash report (the state changes alone,
// through SwoftyGameLogSteps). Nothing of them goes to loader.log. The same format in a row is one entry with its count,
// the first line and the latest one, and no more than PER_SECOND new entries are taken in a second. A state change line
// is kept apart, outside the rate limit, so the busier lines neither push it out nor crowd it out; the same line in a
// row is counted on one entry, so a change that repeats does not push the others out either.

namespace gamelog::recent {

inline constexpr const char *CHANNELS[] = {"CUSTOMISATION_DECALS", "VEHICLE_SPAWNING_SYSTEM", "FRONTEND_SCENE_CAR_MANAGER"};
constexpr size_t KEPT = 64, STEPS = 48, TEXT = 192;
constexpr uint32_t PER_SECOND = 100;
inline constexpr const char *TITLE = "\n== Game log, decal, vehicle spawn and car manager channels";
inline constexpr const char *STEPS_TITLE = "\n== Game log, decal and vehicle state changes";

inline int channel(const char *name)
{
    for (size_t i = 0; i < sizeof CHANNELS / sizeof *CHANNELS; i++)
        if (!std::strcmp(name, CHANNELS[i]))
            return int(i);
    return -1;
}

enum class BakeLine { none, skipped, error };

// The bake lines counted per vehicle for the load-stall report; each starts "vehicle %d: ", with either case.
inline BakeLine bake_line(int channel, const char *format)
{
    if (channel != 0 || (format[0] != 'v' && format[0] != 'V') || std::strncmp(format + 1, "ehicle %d: ", 11))
        return BakeLine::none;
    if (std::strstr(format, "Bake skipped"))
        return BakeLine::skipped;
    return std::strstr(format, "getLastError()") ? BakeLine::error : BakeLine::none;
}

// Counted before the ring's rate limit, so no line is missed.
class BakeCounts {
public:
    static constexpr uint32_t VEHICLES = 256;

    void note(BakeLine line, int vehicle)
    {
        if (line != BakeLine::none && uint32_t(vehicle) < VEHICLES)
            (line == BakeLine::skipped ? skipped : errors)[vehicle]++;
    }

    bool get(uint32_t vehicle, uint32_t &skips, uint32_t &failed) const
    {
        if (vehicle >= VEHICLES)
            return false;
        skips = skipped[vehicle].load();
        failed = errors[vehicle].load();
        return true;
    }

private:
    std::atomic<uint32_t> skipped[VEHICLES] = {}, errors[VEHICLES] = {};
};

class Ring {
public:
    // Where to write the line's TEXT bytes, the entry's first or its latest, or null when it is left out. settle() comes
    // after the writing.
    char *add(int channel, const char *format, uint64_t now_ms)
    {
        pending = false;
        if (std::strstr(format, "changing state from %s")) {
            incoming = Step{};
            incoming.channel = channel;
            incoming.ms = now_ms;
            incoming.times = 1;
            pending = true;
            return incoming.text;
        }
        if (total) {
            Entry &last = entry[(total - 1) % KEPT];
            if (last.format == format && last.channel == channel) {
                last.times++;
                last.ms = now_ms;
                return last.latest;
            }
        }
        if (now_ms / 1000 != second) {
            second = now_ms / 1000;
            taken = 0;
        }
        if (taken >= PER_SECOND) {
            left_out++;
            return nullptr;
        }
        taken++;
        Entry &e = entry[total++ % KEPT];
        e = Entry{};
        e.channel = channel;
        e.format = format;
        e.ms = now_ms;
        e.times = 1;
        return e.first;
    }

    // Takes the state change line add() handed out, its text now written: one the same as the last is counted on it.
    void settle()
    {
        if (!pending)
            return;
        pending = false;
        if (steps) {
            Step &last = step[(steps - 1) % STEPS];
            if (last.channel == incoming.channel && !std::strncmp(last.text, incoming.text, TEXT)) {
                last.times++;
                last.ms = incoming.ms;
                return;
            }
        }
        step[steps++ % STEPS] = incoming;
    }

    // The state changes alone under their own title, or nothing when there are none.
    size_t write_steps(char *out, size_t cap, uint64_t now_ms) const
    {
        if (!steps)
            return 0;
        runtime::stall_order::Out o(out, cap);
        o.put("%s\n", STEPS_TITLE);
        put_steps(o, now_ms);
        return o.size();
    }

    size_t write(char *out, size_t cap, uint64_t now_ms) const
    {
        runtime::stall_order::Out o(out, cap);
        const size_t shown = total < KEPT ? size_t(total) : KEPT;
        o.put("%s (last %zu of %llu entries, %llu over the rate limit)\n", TITLE, shown, (unsigned long long)total,
              (unsigned long long)left_out);
        for (size_t i = 0; i < shown; i++) {
            const Entry &e = entry[(total - shown + i) % KEPT];
            o.put("  %.1f s ago %s: %s\n", double(now_ms - e.ms) / 1000, CHANNELS[e.channel], e.first);
            if (e.times > 1)
                o.put("      x%u, latest: %s\n", e.times, e.latest);
        }
        put_steps(o, now_ms);
        return o.size();
    }

private:
    void put_steps(runtime::stall_order::Out &o, uint64_t now_ms) const
    {
        const size_t kept = steps < STEPS ? size_t(steps) : STEPS;
        o.put("  state changes (last %zu of %llu)\n", kept, (unsigned long long)steps);
        for (size_t i = 0; i < kept; i++) {
            const Step &s = step[(steps - kept + i) % STEPS];
            o.put("  %.1f s ago %s: %s\n", double(now_ms - s.ms) / 1000, CHANNELS[s.channel], s.text);
            if (s.times > 1)
                o.put("      x%u\n", s.times);
        }
    }

    struct Step {
        uint64_t ms;
        int channel;
        uint32_t times;
        char text[TEXT];
    };
    struct Entry {
        uint64_t ms;
        const char *format;
        int channel;
        uint32_t times;
        char first[TEXT], latest[TEXT];
    };
    Entry entry[KEPT] = {};
    Step step[STEPS] = {};
    Step incoming = {};
    bool pending = false;
    uint64_t total = 0, steps = 0, left_out = 0, second = 0;
    uint32_t taken = 0;
};

}
