#pragma once

#include "core/diagnostics/load_stall_logic.hpp"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>

// The boot watchdog grace (re/db/globals.tsv site_Ne_WatchdogKillPath). The game's watchdog thread
// (Ne_Watchdog_ThreadLoop) wakes every second, reads the time since the frame tick last fed it (Ne_Watchdog_Tick)
// and kills the process when that exceeds WatchDog.delay (30000 ms). A front-end flow that sits in Entering for
// longer than that on a big modded profile stalls the frame tick for the whole load, and the game dies mid-load.
//
// Flows tracks the flows now in Entering or Updating. judge: the kill is held while a flow entered Entering no more
// than kEnteringMaxMs ago, or entered Updating no more than kUpdatingMaxMs ago (a session or front-end load keeps
// its heavy work in Updating after the flow leaves Entering), or a career load was started (career.starting, a
// resume row's PressSlot taking the career) no more than kLoadMaxMs ago (a career load started from the menu enters
// no new flow), and the frame tick has been silent for at most kCapMs;
// past the cap the game's own kill runs.
//
// Without StateSession in Updating (a menu or a lobby, whose flows sit in Updating for as long as the player stays), a
// newest flow or career load older than its limit still holds the kill until the frame tick has been silent for
// kMenuCapMs.
//
// A running session gets no grace past kRunningCapMs: StateSession in Updating, StateLoadSession and
// StateUnloadSession in None, no loading screen up, the frame tick fed for kRunningFramesMs or more after the newest
// flow change, loading screen or career load, and no screen opened since the tick stopped (a game that still opens
// screens is slow, not dead). A deadlock in a race would otherwise lock the player out until a young enough flow ran
// out. kRunningCapMs leaves the load-stall watchdog, asked at the first held kill, time to write its report. Every
// refusal has a Verdict so the log can name it. bucket: which kBucketMs-wide slice of the stall the silence is in, so
// the log speaks once per slice.

namespace runtime::watchdog_grace {

constexpr uint32_t kCapMs = 180000;
constexpr uint32_t kRunningCapMs = 35000;
constexpr uint32_t kMenuCapMs = 90000;
constexpr uint64_t kRunningFramesMs = 30000;
constexpr uint64_t kScreenAfterTickMs = 1000;
constexpr uint64_t kEnteringMaxMs = 600000;
constexpr uint64_t kUpdatingMaxMs = 300000;
constexpr uint64_t kLoadMaxMs = 300000;
constexpr uint32_t kBucketMs = 30000;
constexpr size_t kSlots = 16;
constexpr size_t kName = 48;

enum class Verdict { Hold, CapReached, NoFlow, TooOld, LockBusy, Shutdown, Running };

inline const char *verdict_name(Verdict v)
{
    switch (v) {
    case Verdict::Hold:
        return "held";
    case Verdict::CapReached:
        return "cap reached";
    case Verdict::NoFlow:
        return "no flow in Entering or Updating";
    case Verdict::TooOld:
        return "newest flow too old";
    case Verdict::LockBusy:
        return "flow table busy";
    case Verdict::Shutdown:
        return "shutdown flag set";
    case Verdict::Running:
        return "session running";
    }
    return "?";
}

struct Entering {
    uint32_t hash = 0;
    uint64_t since = 0;
    char name[kName] = {};
    bool used = false;
    uint32_t state = 0;
};

struct Latest {
    uint64_t entering = 0;
    uint64_t updating = 0;
    uint64_t load = 0;
    uint64_t running = 0;
    uint64_t screen = 0;
    bool session = false;
};

struct Judgement {
    Verdict verdict = Verdict::NoFlow;
    uint64_t age = 0;
    uint32_t state = 0;
    uint32_t cap = kCapMs;
};

inline Judgement judge(uint32_t elapsed_ms, uint64_t now, const Latest &l)
{
    Judgement j;
    if (elapsed_ms > kCapMs) {
        j.verdict = Verdict::CapReached;
        return j;
    }
    if (l.running && now >= elapsed_ms) {
        const uint64_t last_frame = now - elapsed_ms, changed = std::max(l.running, l.load);
        if (last_frame >= changed + kRunningFramesMs && l.screen <= last_frame + kScreenAfterTickMs) {
            j.cap = kRunningCapMs;
            if (elapsed_ms > kRunningCapMs) {
                j.verdict = Verdict::Running;
                j.age = last_frame - changed;
                return j;
            }
        }
    }
    bool seen = false;
    uint64_t best_age = 0;
    uint32_t best_state = 0;
    const uint64_t since[3] = {l.entering, l.updating, l.load};
    const uint64_t max[3] = {kEnteringMaxMs, kUpdatingMaxMs, kLoadMaxMs};
    for (int i = 0; i < 3; i++) {
        if (!since[i])
            continue;
        uint64_t age = now >= since[i] ? now - since[i] : 0;
        if (age <= max[i]) {
            if (j.verdict != Verdict::Hold || age < j.age) {
                j.verdict = Verdict::Hold;
                j.age = age;
                j.state = uint32_t(i + 1);
            }
        } else if (!seen || age < best_age) {
            seen = true;
            best_age = age;
            best_state = uint32_t(i + 1);
        }
    }
    if (j.verdict == Verdict::Hold)
        return j;
    if (seen) {
        const bool menu = !l.session && elapsed_ms <= kMenuCapMs;
        j.verdict = menu ? Verdict::Hold : Verdict::TooOld;
        j.age = best_age;
        j.state = best_state;
        if (menu)
            j.cap = kMenuCapMs;
    } else {
        j.verdict = Verdict::NoFlow;
    }
    return j;
}

class Flows {
public:
    void flow(uint32_t hash, uint32_t to, uint64_t now, const char *name)
    {
        changed_ = now;
        if (name && !std::strcmp(name, "StateSession"))
            session_ = to == 2;
        else if (load_stall::unload_flow(name))
            unloading_ = to != 0;
        else if (load_stall::session_load_flow(name))
            loading_ = to != 0;
        for (auto &e : slots_)
            if (e.used && e.hash == hash) {
                e.used = false;
                break;
            }
        if (to != 1 && to != 2)
            return;
        Entering *put = nullptr;
        for (auto &e : slots_)
            if (!e.used) {
                put = &e;
                break;
            }
        if (!put) {
            put = &slots_[0];
            for (auto &e : slots_)
                if (e.since < put->since)
                    put = &e;
        }
        put->used = true;
        put->hash = hash;
        put->since = now;
        put->state = to;
        std::strncpy(put->name, name ? name : "", kName - 1);
        put->name[kName - 1] = 0;
    }

    void load(uint64_t now) { load_ = now; }

    void screen(const char *name, uint64_t now)
    {
        const bool loading = load_stall::loading_screen(name);
        if (loading || loading_screen_)
            changed_ = now;
        loading_screen_ = loading;
        screen_ = now;
    }

    Latest latest() const
    {
        Latest l;
        l.load = load_;
        l.session = session_;
        if (session_ && !loading_ && !unloading_ && !loading_screen_)
            l.running = changed_;
        l.screen = screen_;
        for (auto &e : slots_) {
            if (!e.used)
                continue;
            uint64_t &t = e.state == 1 ? l.entering : l.updating;
            if (e.since > t)
                t = e.since;
        }
        return l;
    }

    const Entering *newest(uint64_t now) const
    {
        const Entering *best = nullptr;
        for (auto &e : slots_) {
            uint64_t max = e.state == 1 ? kEnteringMaxMs : kUpdatingMaxMs;
            if (!e.used || now < e.since || now - e.since > max)
                continue;
            if (!best || e.since > best->since)
                best = &e;
        }
        return best;
    }

    const Entering *named(const Judgement &j) const
    {
        const Entering *best = nullptr;
        for (auto &e : slots_)
            if (e.used && e.state == j.state && (!best || e.since > best->since))
                best = &e;
        return best;
    }

    const Entering *allows(uint32_t elapsed_ms, uint64_t now) const { return elapsed_ms <= kCapMs ? newest(now) : nullptr; }

    Judgement judge(uint32_t elapsed_ms, uint64_t now) const { return runtime::watchdog_grace::judge(elapsed_ms, now, latest()); }

    size_t open(uint64_t now) const
    {
        size_t n = 0;
        for (auto &e : slots_) {
            uint64_t max = e.state == 1 ? kEnteringMaxMs : kUpdatingMaxMs;
            if (e.used && now >= e.since && now - e.since <= max)
                n++;
        }
        return n;
    }

private:
    Entering slots_[kSlots];
    uint64_t load_ = 0;
    uint64_t changed_ = 0;
    uint64_t screen_ = 0;
    bool session_ = false, loading_ = false, unloading_ = false, loading_screen_ = false;
};

inline uint64_t state_max(uint32_t s) { return s == 1 ? kEnteringMaxMs : s == 2 ? kUpdatingMaxMs : kLoadMaxMs; }

inline uint32_t bucket(uint32_t elapsed_ms) { return elapsed_ms / kBucketMs; }

}
