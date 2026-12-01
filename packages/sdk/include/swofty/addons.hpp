// SPDX-License-Identifier: MIT
#pragma once
#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif
#include <atomic>
#include <string>
#include <string_view>

#include <swofty_api.h>

// Addon queries (standard library): check whether another addon is enabled in the current launch
// profile (native or data-only). Reaches the core through the SwoftyCoreAddons export, so an addon
// built against this header also loads on an older core (where available() and on() return false).

namespace swofty::addons {

namespace detail {

inline std::atomic<const SwoftyAddons *> &override_table()
{
    static std::atomic<const SwoftyAddons *> t{nullptr};
    return t;
}

inline void set_table(const SwoftyAddons *t) { override_table().store(t, std::memory_order_release); }

inline const SwoftyAddons *table()
{
    if (auto *t = override_table().load(std::memory_order_acquire))
        return t->version >= 1 && t->size >= sizeof(SwoftyAddons) ? t : nullptr;
#if defined(_WIN32)
    static std::atomic<const SwoftyAddons *> found{nullptr};
    static std::atomic<bool> looked{false};
    if (looked.load(std::memory_order_acquire))
        return found.load(std::memory_order_acquire);
    HMODULE core = GetModuleHandleW(L"swofty_core.dll");
    if (!core)
        return nullptr;
    auto get = reinterpret_cast<SwoftyCoreAddonsFn>(
        reinterpret_cast<void *>(GetProcAddress(core, "SwoftyCoreAddons")));
    const SwoftyAddons *t = get ? get() : nullptr;
    if (t && (t->version < 1 || t->size < sizeof(SwoftyAddons)))
        t = nullptr;
    found.store(t, std::memory_order_release);
    looked.store(true, std::memory_order_release);
    return t;
#else
    return nullptr;
#endif
}

}

// True when this core exports the addons query table.
inline bool available() { return detail::table() != nullptr; }

// True when the addon with that id is enabled in the current launch profile (native or data-only).
// Returns false for an empty id, a disabled or unknown addon, or on a core without SwoftyCoreAddons.
inline bool on(std::string_view id)
{
    if (id.empty())
        return false;
    auto *t = detail::table();
    if (!t || !t->on)
        return false;
    std::string z(id);
    return t->on(z.c_str()) != 0;
}

}
