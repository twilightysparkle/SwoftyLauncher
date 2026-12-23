#pragma once

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>

namespace hud::focus_hold {

// How long after focus ends a control that was held at that moment is still kept from the game.
constexpr uint64_t LIMIT_MS = 2500;

// A controller's state as bits: its buttons in the low bits, then what is away from rest.
constexpr uint64_t LEFT_TRIGGER = 1ull << 56, RIGHT_TRIGGER = 1ull << 57, LEFT_STICK = 1ull << 58, RIGHT_STICK = 1ull << 59;
constexpr int HAT_BIT = 60;
constexpr uint64_t ALL = ~0ull;

struct Device {
    uint32_t period = 0;
    uint64_t latched = 0;
    bool holding = false;
};

struct Verdict {
    // The bits to report to the game as released or at rest.
    uint64_t clear = 0;
    bool began = false, released = false, timed_out = false, driving = false;
};

// Whether the player may be driving: nothing is held back then. A session that is not paused counts as driving, and so
// does a game whose flow states have not been seen.
inline bool may_drive(bool flow_seen, bool in_session, uint32_t pause_reasons)
{
    return !flow_seen || (in_session && !pause_reasons);
}

// Whether focus is on, judged when it is read, so a game that stops presenting still lets go.
// Not thread safe.
class Gate {
public:
    void focus(bool held, uint64_t until, uint64_t now)
    {
        tick(now);
        if (held && until > now) {
            on_ = true;
            until_ = until;
        } else if (on_) {
            end(now);
        }
    }

    bool on(uint64_t now)
    {
        tick(now);
        return on_;
    }

    // Focus is on, or ended less than LIMIT_MS ago.
    bool watching(uint64_t now)
    {
        tick(now);
        return on_ || (periods_ && now < ended_ + LIMIT_MS);
    }

    uint32_t periods() const { return periods_; }
    uint64_t ended() const { return ended_; }

    Verdict read(Device &d, uint64_t active, uint64_t now, bool drive)
    {
        Verdict v;
        bool focused = on(now);
        if (drive) {
            v.released = v.driving = d.holding;
            d = {periods_, 0, false};
            return v;
        }
        if (focused) {
            v.began = !d.holding;
            d.holding = true;
            d.period = periods_;
            d.latched = active;
            v.clear = ALL;
            return v;
        }
        bool over = now >= ended_ + LIMIT_MS;
        if (d.period != periods_) {
            d.period = periods_;
            d.latched = over ? 0 : active;
        }
        d.latched &= active;
        if (over && d.latched) {
            d.latched = 0;
            v.timed_out = true;
        }
        v.clear = d.latched;
        if (d.holding && !d.latched) {
            d.holding = false;
            v.released = true;
            v.timed_out = v.timed_out || (over && active);
        }
        return v;
    }

private:
    void tick(uint64_t now)
    {
        if (on_ && now >= until_)
            end(until_);
    }

    void end(uint64_t at)
    {
        on_ = false;
        ended_ = at;
        periods_++;
    }

    bool on_ = false;
    uint64_t until_ = 0, ended_ = 0;
    uint32_t periods_ = 0;
};

struct Keys {
    uint64_t bits[4] = {};

    bool has(uint32_t vk) const { return vk < 256 && (bits[vk >> 6] >> (vk & 63) & 1); }
    void set(uint32_t vk, bool on)
    {
        if (vk >= 256)
            return;
        if (on)
            bits[vk >> 6] |= 1ull << (vk & 63);
        else
            bits[vk >> 6] &= ~(1ull << (vk & 63));
    }
    bool any() const { return bits[0] || bits[1] || bits[2] || bits[3]; }
};

// A key's release is kept from the game when its press was, unless the game has since had a press of that key (an
// auto-repeat after focus ended, say), so no key can stay down in the game. Window messages and raw input are two
// streams with their own state.
class KeyGate {
public:
    // A key-down message, repeats included. True when it is kept from the game; system keys never are.
    bool down(uint32_t vk, bool held, bool system) { return msg_.press(vk, held && !system); }
    bool up(uint32_t vk) { return msg_.release(vk); }
    bool raw(uint32_t vk, bool released, bool held) { return released ? raw_.release(vk) : raw_.press(vk, held); }

private:
    struct Stream {
        Keys withheld, down;

        bool press(uint32_t vk, bool block)
        {
            (block ? withheld : down).set(vk, true);
            return block;
        }

        bool release(uint32_t vk)
        {
            bool block = withheld.has(vk) && !down.has(vk);
            withheld.set(vk, false);
            down.set(vk, false);
            return block;
        }
    };

    Stream msg_, raw_;
};

// A key that can spell text is only ever counted in the log, never named.
inline bool text_key(uint32_t vk)
{
    return vk == 0x20 || (vk >= 0x30 && vk <= 0x5a) || (vk >= 0x60 && vk <= 0x6f) || (vk >= 0xba && vk <= 0xf5) || vk == 0xe5 ||
           vk == 0xe7;
}

enum Source { XINPUT, PLAYSTATION, DIRECTINPUT, SOURCES };
constexpr const char *SOURCE_NAMES[SOURCES] = {"XInput", "PlayStation", "DirectInput"};

// XINPUT_GAMEPAD as the game's XInput read holds it.
struct XPad {
    uint16_t buttons;
    uint8_t lt, rt;
    int16_t lx, ly, rx, ry;
};

// The head of the pad data scePadReadData fills.
struct ScePad {
    uint32_t buttons;
    uint8_t lx, ly, rx, ry, l2, r2;
};

constexpr uint32_t SCE_INTERCEPTED = 0x80000000u;
constexpr uint8_t TRIGGER_REST = 30;

inline bool past(int x, int y, int zone) { return int64_t(x) * x + int64_t(y) * y > int64_t(zone) * zone; }

inline uint64_t active(const XPad &p)
{
    return p.buttons | (p.lt > TRIGGER_REST ? LEFT_TRIGGER : 0) | (p.rt > TRIGGER_REST ? RIGHT_TRIGGER : 0) |
           (past(p.lx, p.ly, 7849) ? LEFT_STICK : 0) | (past(p.rx, p.ry, 8689) ? RIGHT_STICK : 0);
}

inline void clear(XPad &p, uint64_t bits)
{
    p.buttons &= uint16_t(~bits);
    if (bits & LEFT_TRIGGER)
        p.lt = 0;
    if (bits & RIGHT_TRIGGER)
        p.rt = 0;
    if (bits & LEFT_STICK)
        p.lx = p.ly = 0;
    if (bits & RIGHT_STICK)
        p.rx = p.ry = 0;
}

inline uint64_t active(const ScePad &p)
{
    return (p.buttons & ~SCE_INTERCEPTED) | (p.l2 > TRIGGER_REST ? LEFT_TRIGGER : 0) | (p.r2 > TRIGGER_REST ? RIGHT_TRIGGER : 0) |
           (past(p.lx - 128, p.ly - 128, 32) ? LEFT_STICK : 0) | (past(p.rx - 128, p.ry - 128, 32) ? RIGHT_STICK : 0);
}

inline void clear(ScePad &p, uint64_t bits)
{
    p.buttons &= ~(uint32_t(bits) & ~SCE_INTERCEPTED);
    if (bits & LEFT_TRIGGER)
        p.l2 = 0;
    if (bits & RIGHT_TRIGGER)
        p.r2 = 0;
    if (bits & LEFT_STICK)
        p.lx = p.ly = 128;
    if (bits & RIGHT_STICK)
        p.rx = p.ry = 128;
}

// DIJOYSTATE and DIJOYSTATE2: four POV hats at 32 (all ones at rest), the buttons from 48. The axes of a DirectInput
// gamepad have a range of the game's choosing and are left alone.
constexpr uint32_t DI_SMALL = 80, DI_LARGE = 272, DI_HATS_AT = 32, DI_BUTTONS_AT = 48;

inline bool directinput_size(uint32_t size) { return size == DI_SMALL || size == DI_LARGE; }

inline uint64_t active_directinput(const uint8_t *state, uint32_t size)
{
    uint64_t out = 0;
    for (uint32_t i = 0; i < 56 && DI_BUTTONS_AT + i < size; i++)
        if (state[DI_BUTTONS_AT + i] & 0x80)
            out |= 1ull << i;
    for (int h = 0; h < 4; h++) {
        uint32_t pov;
        std::memcpy(&pov, state + DI_HATS_AT + h * 4, sizeof pov);
        if ((pov & 0xffff) != 0xffff)
            out |= 1ull << (HAT_BIT + h);
    }
    return out;
}

inline void clear_directinput(uint8_t *state, uint32_t size, uint64_t bits)
{
    for (uint32_t i = 0; DI_BUTTONS_AT + i < size; i++)
        if (bits == ALL || (i < 56 && (bits >> i & 1)))
            state[DI_BUTTONS_AT + i] = 0;
    for (int h = 0; h < 4; h++)
        if (bits >> (HAT_BIT + h) & 1)
            std::memset(state + DI_HATS_AT + h * 4, 0xff, 4);
}

// What one focus period and the LIMIT_MS after it withheld and let through.
struct Period {
    Keys kept, passed, kept_up, passed_up;
    unsigned text_kept = 0, text_passed = 0;
    uint64_t buttons_kept[SOURCES] = {}, buttons_passed[SOURCES] = {};

    void key(uint32_t vk, bool release, bool withheld)
    {
        if (text_key(vk))
            (withheld ? text_kept : text_passed)++;
        else
            (release ? (withheld ? kept_up : passed_up) : (withheld ? kept : passed)).set(vk, true);
    }

    void buttons(Source s, uint64_t active, uint64_t clear)
    {
        buttons_kept[s] |= active & clear;
        buttons_passed[s] |= active & ~clear;
    }

    static std::string keys(const Keys &k)
    {
        std::string out;
        char one[16];
        for (uint32_t vk = 0; vk < 256; vk++)
            if (k.has(vk)) {
                snprintf(one, sizeof one, " 0x%02x", vk);
                out += one;
            }
        return out.empty() ? " none" : out;
    }

    static std::string buttons(const uint64_t (&b)[SOURCES])
    {
        std::string out;
        char one[48];
        for (int s = 0; s < SOURCES; s++)
            if (b[s]) {
                snprintf(one, sizeof one, " %s 0x%llx", SOURCE_NAMES[s], static_cast<unsigned long long>(b[s]));
                out += one;
            }
        return out.empty() ? " none" : out;
    }
};

}
