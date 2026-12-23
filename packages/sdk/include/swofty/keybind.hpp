// SPDX-License-Identifier: MIT
#pragma once

#include <swofty_api.h>

#include <charconv>
#include <string_view>

namespace swofty::keybind {

struct Button {
    std::string_view token;
    uint32_t mask;
};

inline constexpr Button mouse[] = {
    {"mouse.left", SWOFTY_MOUSE_LEFT}, {"mouse.right", SWOFTY_MOUSE_RIGHT}, {"mouse.middle", SWOFTY_MOUSE_MIDDLE},
    {"mouse.x1", SWOFTY_MOUSE_X1},     {"mouse.x2", SWOFTY_MOUSE_X2},
};

inline constexpr Button pad[] = {
    {"pad.a", SWOFTY_PAD_A},         {"pad.b", SWOFTY_PAD_B},       {"pad.x", SWOFTY_PAD_X},
    {"pad.y", SWOFTY_PAD_Y},         {"pad.lb", SWOFTY_PAD_LB},     {"pad.rb", SWOFTY_PAD_RB},
    {"pad.up", SWOFTY_PAD_UP},       {"pad.down", SWOFTY_PAD_DOWN}, {"pad.left", SWOFTY_PAD_LEFT},
    {"pad.right", SWOFTY_PAD_RIGHT}, {"pad.ls", SWOFTY_PAD_LTHUMB}, {"pad.rs", SWOFTY_PAD_RTHUMB},
    {"pad.start", SWOFTY_PAD_START}, {"pad.back", SWOFTY_PAD_BACK},
};

// Parse once per settings change. A keybind setting uses the choice API. A
// wheel direction is a pulse, available to the overlay's input focus owner.
struct Binding {
    enum Kind { None, Key, Mouse, Pad, LT, RT, WheelUp, WheelDown } kind = None;
    uint32_t code = 0;

    static Binding parse(std::string_view token)
    {
        if (token.starts_with("key.") && token.size() > 4 && token[4] != '0') {
            uint32_t vk = 0;
            auto end = token.data() + token.size();
            auto r = std::from_chars(token.data() + 4, end, vk);
            if (r.ec == std::errc{} && r.ptr == end && vk < 256)
                return {Key, vk};
        }
        for (auto &item : mouse)
            if (item.token == token)
                return {Mouse, item.mask};
        for (auto &item : pad)
            if (item.token == token)
                return {Pad, item.mask};
        if (token == "pad.lt")
            return {LT};
        if (token == "pad.rt")
            return {RT};
        if (token == "wheel.up")
            return {WheelUp};
        if (token == "wheel.down")
            return {WheelDown};
        return {};
    }

    bool down(const SwoftyInput &in) const
    {
        switch (kind) {
        case Key:
            return code < 256 && (in.keys_down[code / 8] & (1u << (code % 8)));
        case Mouse:
            return (in.buttons & code) != 0;
        case Pad:
            return (in.pad_buttons & code) != 0;
        case LT:
            return in.pad_lt >= 0.5f;
        case RT:
            return in.pad_rt >= 0.5f;
        default:
            return false;
        }
    }

    bool pressed(const SwoftyInput &in, bool was_down = false) const
    {
        switch (kind) {
        case Key:
            return code < 256 && (in.keys_pressed[code / 8] & (1u << (code % 8)));
        case Mouse:
            return (in.pressed & code) != 0;
        case Pad:
            return !was_down && (in.pad_pressed & code) != 0;
        case WheelUp:
            return in.wheel > 0;
        case WheelDown:
            return in.wheel < 0;
        default:
            return !was_down && down(in);
        }
    }
};

}
