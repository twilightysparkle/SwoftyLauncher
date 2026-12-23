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

#include <optional>
#include <span>
#include <swofty_api.h>

namespace swofty::setting_graphs {

namespace detail {
inline bool usable(const SwoftySettingGraphs *ops)
{
    return ops && ops->size >= sizeof(*ops) && ops->version == SWOFTY_SETTING_GRAPHS_VERSION && ops->request && ops->publish;
}

inline const SwoftySettingGraphs *table()
{
#if defined(_WIN32)
    static const SwoftySettingGraphs *t = []() -> const SwoftySettingGraphs * {
        HMODULE core = GetModuleHandleW(L"swofty_core.dll");
        if (!core)
            return nullptr;
        auto get = reinterpret_cast<SwoftyCoreSettingGraphsFn>(
            reinterpret_cast<void *>(GetProcAddress(core, "SwoftyCoreSettingGraphs")));
        auto *ops = get ? get(SWOFTY_SETTING_GRAPHS_VERSION) : nullptr;
        return usable(ops) ? ops : nullptr;
    }();
    return t;
#else
    return nullptr;
#endif
}
}

inline bool available() { return detail::table() != nullptr; }

// Poll from the addon's normal tick. No request on an older core, a different page or during the rate limit.
inline std::optional<SwoftySettingGraphRequest> request()
{
    auto *ops = detail::table();
    SwoftySettingGraphRequest out{};
    out.size = sizeof(out);
    if (ops && ops->request(&out) && out.id[0] && out.id[sizeof(out.id) - 1] == '\0')
        return out;
    return std::nullopt;
}

// Samples are uniformly spaced on the X axis, inclusive of both ends. Each Y value is a fraction in [0,1].
inline bool publish(const SwoftySettingGraphRequest &request, uint32_t span, std::span<const float> samples)
{
    auto *ops = detail::table();
    return ops && samples.size() >= 2 && samples.size() <= SWOFTY_SETTING_GRAPH_POINTS &&
           ops->publish(request.ticket, span, samples.data(), static_cast<uint32_t>(samples.size())) != 0;
}

}
