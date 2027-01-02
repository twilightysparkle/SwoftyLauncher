#pragma once

#include <cstdarg>
#include <cstddef>
#include <cstdint>
#include <cstdio>

// The pure parts of the GPU fence trace (d3d12/fence_trace.cpp): when it records, which fence each event, queue Signal
// and queue Wait named, and the section of a load-stall report. No heap: the report is written while the game is frozen.

namespace render::fence_trace {

inline constexpr const char *ENV = "SWOFTY_FENCE_TRACE";
inline constexpr const char *TAG = "[fence-trace] ";

// Records with frame generation on, unless another module hooks the same D3D12 entry points. SWOFTY_FENCE_TRACE=0 or 1
// decides over both.
inline bool wanted(const char *env, bool frame_gen, bool rival)
{
    if (env && (env[0] == '0' || env[0] == '1') && !env[1])
        return env[0] == '1';
    return frame_gen && !rival;
}

// Fixed room; the caller locks. A full table of events or queue calls loses its oldest; a full table of fences takes no
// new one until one is destroyed.
class Table {
public:
    static constexpr int kFences = 128, kEvents = 64, kCalls = 128;
    // Queue 0 is a Signal from the CPU.
    static constexpr int kCpu = -1;

    struct Fence {
        int slot = -1;
        bool fresh = false;
    };

    Fence fence(uintptr_t at)
    {
        int free = -1;
        for (int i = 0; i < kFences; i++) {
            if (fences_[i] == at)
                return {i, false};
            if (!fences_[i] && free < 0)
                free = i;
        }
        if (free >= 0)
            fences_[free] = at;
        return {free, free >= 0};
    }

    void forget(uintptr_t at)
    {
        for (int i = 0; i < kFences; i++) {
            if (fences_[i] != at)
                continue;
            fences_[i] = 0;
            for (Event &e : events_)
                if (e.slot == i)
                    e = {};
            for (Call &c : calls_)
                if (c.slot == i)
                    c = {};
        }
    }

    void event(int slot, uintptr_t event, uint64_t value, uint32_t thread, uint64_t now)
    {
        if (slot < 0)
            return;
        Event &e = entry(events_, [&](const Event &o) { return o.slot == slot && o.event == event; });
        e = {slot, event, value, thread, now};
    }

    void signal(int slot, uintptr_t queue, int type, uint64_t value, uint64_t now) { call(slot, queue, type, value, now, false); }
    void queue_waits(int slot, uintptr_t queue, int type, uint64_t value, uint64_t now)
    {
        call(slot, queue, type, value, now, true);
    }

    uintptr_t first_fence() const
    {
        for (uintptr_t f : fences_)
            if (f)
                return f;
        return 0;
    }

    // `waiting` is the handle the game window's thread waits on, 0 when none is known. `completed` reads a fence's value.
    template <class Completed> size_t report(char *out, size_t cap, uintptr_t waiting, uint64_t now, Completed completed) const
    {
        Out o{out, cap};
        o.put("\n== GPU fences\n");
        if (!waiting)
            o.put("  the main thread's wait handle is not known\n");
        bool matched = false;
        for (const Event &e : events_) {
            if (!waiting || e.slot < 0 || e.event != waiting)
                continue;
            matched = true;
            uint64_t done = completed(fences_[e.slot]);
            o.put("  the main thread waits on handle 0x%llx: fence 0x%llx value %llu, completed %llu (%s), set %.1f s ago "
                  "by thread %u\n",
                  ull(waiting), ull(fences_[e.slot]), ull(e.value), ull(done), done < e.value ? "not reached" : "reached",
                  ago(now, e.at), unsigned(e.thread));
            last_signal(o, e.slot, now);
        }
        if (waiting && !matched)
            o.put("  the main thread waits on handle 0x%llx, which no recorded SetEventOnCompletion names\n", ull(waiting));
        bool unmet = false;
        for (const Call &c : calls_) {
            if (c.slot < 0 || !c.wait)
                continue;
            uint64_t done = completed(fences_[c.slot]);
            if (done >= c.value)
                continue;
            unmet = true;
            o.put("  queue wait not met: %s queue 0x%llx waits for fence 0x%llx value %llu, completed %llu, %.1f s ago\n",
                  kind(c.type), ull(c.queue), ull(fences_[c.slot]), ull(c.value), ull(done), ago(now, c.at));
            last_signal(o, c.slot, now);
        }
        if (!unmet)
            o.put("  no recorded queue wait is unmet\n");
        for (const Call &c : calls_) {
            if (c.slot < 0 || c.type == kCpu || !newest_of_queue(c))
                continue;
            o.put("  %s queue 0x%llx last %s: fence 0x%llx value %llu, completed %llu, %.1f s ago\n", kind(c.type), ull(c.queue),
                  c.wait ? "Wait" : "Signal", ull(fences_[c.slot]), ull(c.value), ull(completed(fences_[c.slot])),
                  ago(now, c.at));
        }
        return o.n;
    }

private:
    struct Event {
        int slot = -1;
        uintptr_t event = 0;
        uint64_t value = 0;
        uint32_t thread = 0;
        uint64_t at = 0;
    };
    struct Call {
        int slot = -1;
        uintptr_t queue = 0;
        int type = 0;
        uint64_t value = 0, at = 0;
        bool wait = false;
    };
    struct Out {
        char *b;
        size_t cap, n = 0;
        __attribute__((format(printf, 2, 3))) void put(const char *fmt, ...)
        {
            if (n + 1 >= cap)
                return;
            va_list args;
            va_start(args, fmt);
            int wrote = std::vsnprintf(b + n, cap - n, fmt, args);
            va_end(args);
            if (wrote > 0)
                n = size_t(wrote) < cap - n ? n + size_t(wrote) : cap - 1;
        }
    };

    static unsigned long long ull(uint64_t v) { return v; }
    static double ago(uint64_t now, uint64_t at) { return now > at ? double(now - at) / 1000 : 0; }
    // D3D12_COMMAND_LIST_TYPE.
    static const char *kind(int type) { return type == 0 ? "direct" : type == 2 ? "compute" : type == 3 ? "copy" : "other"; }

    // The entry that matches, else a free one, else the oldest.
    template <class Entry, size_t N, class Match> static Entry &entry(Entry (&all)[N], Match match)
    {
        Entry *take = &all[0];
        for (Entry &e : all) {
            if (match(e))
                return e;
            if (take->slot >= 0 && (e.slot < 0 || e.at < take->at))
                take = &e;
        }
        return *take;
    }

    void call(int slot, uintptr_t queue, int type, uint64_t value, uint64_t now, bool wait)
    {
        if (slot < 0)
            return;
        Call &c = entry(calls_, [&](const Call &o) { return o.slot == slot && o.queue == queue && o.wait == wait; });
        c = {slot, queue, type, value, now, wait};
    }

    bool newest_of_queue(const Call &c) const
    {
        for (const Call &o : calls_)
            if (&o != &c && o.slot >= 0 && o.queue == c.queue && o.wait == c.wait && (o.at > c.at || (o.at == c.at && &o > &c)))
                return false;
        return true;
    }

    void last_signal(Out &o, int slot, uint64_t now) const
    {
        const Call *last = nullptr;
        for (const Call &c : calls_)
            if (c.slot == slot && !c.wait && (!last || c.at > last->at))
                last = &c;
        if (!last)
            o.put("    no Signal of that fence recorded\n");
        else if (last->type == kCpu)
            o.put("    last signalled from the CPU with %llu, %.1f s ago\n", ull(last->value), ago(now, last->at));
        else
            o.put("    last signalled by %s queue 0x%llx with %llu, %.1f s ago\n", kind(last->type), ull(last->queue),
                  ull(last->value), ago(now, last->at));
    }

    uintptr_t fences_[kFences] = {};
    Event events_[kEvents] = {};
    Call calls_[kCalls] = {};
};

}
