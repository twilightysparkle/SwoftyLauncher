#pragma once

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string>
#include <string_view>
#include <vector>

// Pure logic of the race finish and race start stall lines (finish_stall.cpp); unit-tested on its own.

namespace runtime::finish_stall {

constexpr uint64_t WAIT_MS = 60000;
constexpr uint64_t HUB_WAIT_MS = 180000; // players sit in the garage and pre-race menus for over a minute
constexpr uint64_t STEP_MS = 5000;       // the most counted between two polls
constexpr uint32_t ENTERING = 1, UPDATING = 2;
constexpr size_t STATES = 32;

struct Flow {
    uint32_t hash = 0;
    uint64_t object = 0;
    std::string name;
};

// Counts only the time in which the game could have moved on.
struct Timer {
    uint64_t last = 0, quiet = 0;

    void restart() { last = quiet = 0; }

    bool ran(uint64_t now, bool counting, uint64_t wait)
    {
        if (last && counting)
            quiet += std::min(now - last, STEP_MS);
        last = now;
        return quiet >= wait;
    }
};

// After the flag: the last state to start Entering that is still there. One report per session.
class Finish {
public:
    void flag(bool out)
    {
        if (out && !out_) {
            armed_ = true;
            entering_.clear();
            timer_.restart();
        } else if (!out && out_) {
            armed_ = false;
        }
        out_ = out;
    }

    void flow(const Flow &f, uint32_t to)
    {
        if (to == ENTERING && f.name == "StateLoadSession") {
            *this = Finish{};
            return;
        }
        if (to == ENTERING && f.name == "StateUnloadSession")
            armed_ = false;
        if (!armed_)
            return;
        const uint32_t was = top();
        entering_.erase(std::remove_if(entering_.begin(), entering_.end(), [&](const Flow &e) { return e.hash == f.hash; }),
                        entering_.end());
        if (to == ENTERING && entering_.size() < STATES)
            entering_.push_back(f);
        if (top() != was)
            timer_.restart();
    }

    // True once, when stuck() has been Entering for WAIT_MS with no cutscene or replay.
    bool poll(uint64_t now, bool counting, bool scene)
    {
        if (!armed_ || said_ || entering_.empty())
            return false;
        if (scene) {
            timer_.restart();
            return false;
        }
        if (!timer_.ran(now, counting, WAIT_MS))
            return false;
        said_ = true;
        return true;
    }

    const Flow &stuck() const { return entering_.back(); }
    uint64_t waited() const { return timer_.quiet; }

    std::string chain() const
    {
        std::string out;
        for (const Flow &e : entering_)
            out += (out.empty() ? "" : " > ") + e.name;
        return out;
    }

private:
    uint32_t top() const { return entering_.empty() ? 0 : entering_.back().hash; }

    bool armed_ = false, out_ = false, said_ = false;
    std::vector<Flow> entering_;
    Timer timer_;
};

// After the career hub closed inside a race weekend: no cutscene, no driving camera, no loading screen and no hub.
class Hub {
public:
    void left()
    {
        armed_ = true;
        latest_ = {};
        timer_.restart();
    }

    void flow(const Flow &f, uint32_t to)
    {
        if (to == ENTERING && f.name == "StateLoadSession") {
            *this = Hub{};
            return;
        }
        const bool comes = to == ENTERING || to == UPDATING;
        if (comes &&
            (f.name == "SessionStateCareerHubUpdate" || f.name == "StateUnloadSession" || f.name == "StateFrontendWorld"))
            armed_ = false;
        if (armed_ && to == ENTERING)
            latest_ = f;
    }

    bool poll(uint64_t now, bool counting, bool started)
    {
        if (!armed_ || said_)
            return false;
        if (started) {
            armed_ = false;
            return false;
        }
        if (!timer_.ran(now, counting, HUB_WAIT_MS))
            return false;
        said_ = true;
        return true;
    }

    const Flow &latest() const { return latest_; }
    uint64_t waited() const { return timer_.quiet; }

private:
    bool armed_ = false, said_ = false;
    Flow latest_;
    Timer timer_;
};

// The session location load states, whose update function is their vtable's slot 9.
enum class Class { other, location, cutscene, on_track };
constexpr uint64_t UPDATE_SLOT = 9 * 8;

inline Class class_of(uint64_t update, uint64_t location, uint64_t cutscene, uint64_t on_track)
{
    if (!update)
        return Class::other;
    return update == location   ? Class::location
           : update == cutscene ? Class::cutscene
           : update == on_track ? Class::on_track
                                : Class::other;
}

// A value read from the game, "?" when it did not read. read(address, out, bytes) answers whether it did.
template <class T, class Read> std::string value(Read &&read, uint64_t at)
{
    T v{};
    if (!read(at, &v, sizeof v))
        return "?";
    return std::to_string(uint64_t(v));
}

// What the state waits on, by class; empty for any other.
template <class Read> std::string fields(Read &&read, Class c, uint64_t object)
{
    if (c == Class::other)
        return {};
    const char *name = c == Class::location   ? "SessionStateLocationLoad"
                       : c == Class::cutscene ? "SessionStateCutsceneLocationLoad"
                                              : "SessionStateOnTrackCutsceneLocationLoad";
    std::string out = std::string(name) + " 1020=" + value<uint8_t>(read, object + 0x1020) +
                      " 1021=" + value<uint8_t>(read, object + 0x1021) + " 1028=" + value<uint8_t>(read, object + 0x1028) +
                      " ee9=" + value<uint8_t>(read, object + 0xee9);
    if (c == Class::on_track)
        out += " 1040=" + value<uint8_t>(read, object + 0x1040);
    if (c == Class::cutscene) {
        uint64_t script = 0;
        if (!read(object + 0x1040, &script, sizeof script))
            script = 0;
        out += " 1040->130=" + (script ? value<uint32_t>(read, script + 0x130) : std::string("?")) +
               " 134=" + (script ? value<uint32_t>(read, script + 0x134) : std::string("?"));
    }
    return out;
}

inline std::string rva_text(uint64_t at, uint64_t image)
{
    if (!at || !image || at < image || at - image >= 0x20000000)
        return "?";
    char v[24];
    std::snprintf(v, sizeof v, "0x%llx", (unsigned long long)(at - image));
    return v;
}

}
