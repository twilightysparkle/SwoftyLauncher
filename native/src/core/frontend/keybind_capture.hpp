#pragma once

#include "core/hud/hud_input.hpp"
#include <swofty/keybind.hpp>

#include <algorithm>
#include <atomic>
#include <mutex>
#include <string>
#include <utility>

namespace frontend::keybind {

inline std::atomic<bool> wanted{false};

// Render thread samples the normal input snapshot. Only the active view model
// consumes the single result. Neither thread retains a pointer to the other.
class Capture {
    std::atomic<uint64_t> deadline{0};
    std::atomic<uint64_t> hold_until{0};
    std::mutex lock;
    uint64_t serial = 0, ready = 0;
    std::string result;
    uint32_t previous = 0;
    bool first = true;

public:
    bool listening(uint64_t now) const { return deadline.load(std::memory_order_acquire) > now; }

    // Window messages are reserved only while the renderer is actually sampling.
    // If Present stalls, let the game receive Esc again without waiting ten seconds.
    bool holding(uint64_t now) const { return hold_until.load(std::memory_order_acquire) > now; }

    uint64_t begin(uint64_t now)
    {
        std::lock_guard guard(lock);
        result.clear();
        first = true;
        ready = now + 150;
        hold_until.store(0, std::memory_order_release);
        deadline.store(now + 10000, std::memory_order_release);
        return ++serial;
    }

    void cancel(uint64_t token)
    {
        std::lock_guard guard(lock);
        if (serial != token)
            return;
        hold_until.store(0, std::memory_order_release);
        deadline.store(0, std::memory_order_release);
        result.clear();
    }

    std::string poll(uint64_t token, uint64_t now)
    {
        std::lock_guard guard(lock);
        if (serial != token)
            return "cancel";
        if (!result.empty())
            return std::exchange(result, {});
        return listening(now) ? "" : "cancel";
    }

    void sample(const hud::input::Snapshot &in, bool foreground, uint64_t now)
    {
        if (!listening(now))
            return;
        std::lock_guard guard(lock);
        if (!listening(now))
            return;
        uint32_t buttons = in.pad_buttons | (in.pad_lt >= .5f ? 0x10000u : 0u) | (in.pad_rt >= .5f ? 0x20000u : 0u);
        auto fresh = buttons & ~std::exchange(previous, buttons);
        bool skip = std::exchange(first, false) || now < ready;
        auto take = [&](std::string value) {
            result = std::move(value);
            hold_until.store(0, std::memory_order_release);
            deadline.store(0, std::memory_order_release);
        };
        // F1 also sees the controller. Leave its Back and Pause controls to
        // the picker so backing out can never silently change the binding.
        if (!foreground || hud::input::bit(in.keys_pressed, 27) || (fresh & (SWOFTY_PAD_B | SWOFTY_PAD_START)))
            return take("cancel");
        hold_until.store(std::min(deadline.load(std::memory_order_relaxed), now + 250), std::memory_order_release);
        if (skip)
            return;
        if (hud::input::bit(in.keys_pressed, 8) || hud::input::bit(in.keys_pressed, 46))
            return take("none");
        if (in.wheel != 0)
            return take(in.wheel > 0 ? "wheel.up" : "wheel.down");
        for (auto &item : swofty::keybind::mouse)
            if (in.pressed & item.mask)
                return take(std::string(item.token));
        for (auto &item : swofty::keybind::pad)
            if (fresh & item.mask)
                return take(std::string(item.token));
        if (fresh & 0x30000u)
            return take(fresh & 0x10000u ? "pad.lt" : "pad.rt");
        for (unsigned vk = 9; vk < 256; ++vk)
            if (hud::input::bit(in.keys_pressed, vk))
                return take("key." + std::to_string(vk));
    }
};

inline Capture &capture()
{
    static Capture state;
    return state;
}

}
