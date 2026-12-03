// SPDX-License-Identifier: MIT
#pragma once
#include <atomic>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <swofty_api.h>
#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif

// Career R&D (swofty_api.h SwoftyCareerRnd, the core export SwoftyCoreCareerRnd): every team's upgrades in both
// career modes, and the game's own R&D transitions. Call on the game's flow thread with a career loaded. Every call
// answers nullopt (or SWOFTY_ASSET_UNAVAILABLE) on a core without SwoftyCoreCareerRnd and on a build the game calls
// are not proven on.

namespace swofty::career::rnd {

constexpr uint32_t version = SWOFTY_CAREER_RND_VERSION;
constexpr int64_t player = -1;

namespace detail {

inline std::atomic<const SwoftyCareerRnd *> &override_table()
{
    static std::atomic<const SwoftyCareerRnd *> t{nullptr};
    return t;
}

inline void set_table(const SwoftyCareerRnd *t) { override_table() = t; }

inline const SwoftyCareerRnd *table()
{
    if (auto t = override_table().load())
        return t->version >= 1 ? t : nullptr;
#if defined(_WIN32)
    static std::atomic<const SwoftyCareerRnd *> found{nullptr};
    if (auto t = found.load())
        return t;
    HMODULE core = GetModuleHandleW(L"swofty_core.dll");
    auto get = core ? reinterpret_cast<SwoftyCoreCareerRndFn>(GetProcAddress(core, "SwoftyCoreCareerRnd")) : nullptr;
    const SwoftyCareerRnd *t = get ? get() : nullptr;
    if (t && t->version < 1)
        t = nullptr;
    found = t;
    return t;
#else
    return nullptr;
#endif
}

template <class Fn> inline std::optional<std::string> json(Fn &&fn)
{
    std::string out(16384, '\0');
    size_t len = 0;
    int r = fn(out.data(), out.size(), &len);
    if (r == SWOFTY_TOO_SMALL) {
        out.assign(len + 1, '\0');
        r = fn(out.data(), out.size(), &len);
    }
    if (r != SWOFTY_ASSET_OK || len > out.size())
        return std::nullopt;
    out.resize(len);
    return out;
}

inline int text(int (*fn)(SwoftyText), std::string_view request)
{
    return fn ? fn({request.data(), request.size()}) : SWOFTY_ASSET_UNAVAILABLE;
}

inline std::string request(int64_t team, uint32_t upgrade, int days, int car = -1)
{
    std::string r = "{\"team\":";
    r += team < 0 ? std::string("\"player\"") : std::to_string(team);
    r += ",\"upgrade\":" + std::to_string(upgrade);
    if (car == 0 || car == 1)
        r += ",\"car\":" + std::to_string(car);
    if (days > 0)
        r += ",\"days\":" + std::to_string(days);
    return r + "}";
}

}

// Every team with R&D in the loaded career and its upgrades counted by state: {"day", "lifecycle", "player_team",
// "teams": [{"team", "team_stat", "player", "mode", "owner", "counts"}]}.
inline std::optional<std::string> teams()
{
    auto t = detail::table();
    if (!t || !t->teams)
        return std::nullopt;
    return detail::json([&](char *out, size_t cap, size_t *len) { return t->teams(out, cap, len); });
}

// One team's upgrades (player, or a packed team key from teams()): {"team", ..., "upgrades": [{"upgrade", "car",
// "name", "department", "state", "fitted", "cost", "days", ...}]}. Each of the team's two cars has its own tree, so an
// upgrade is listed once per car.
inline std::optional<std::string> upgrades(int64_t team = player)
{
    auto t = detail::table();
    if (!t || !t->upgrades)
        return std::nullopt;
    return detail::json([&](char *out, size_t cap, size_t *len) { return t->upgrades(team, out, cap, len); });
}

// The upgrades the latest write on this thread touched, each with the reason it stopped.
inline std::optional<std::string> last()
{
    auto t = detail::table();
    if (!t || !t->last)
        return std::nullopt;
    return detail::json([&](char *out, size_t cap, size_t *len) { return t->last(out, cap, len); });
}

// The writes take the request JSON: {"team": "player" | key, "upgrade": hash | "name": upgrade name | "all": true with
// an optional "department", "car": 0 | 1 (both cars when missing), "days": 0..365}.
inline int research(std::string_view request)
{
    auto t = detail::table();
    return t ? detail::text(t->research, request) : SWOFTY_ASSET_UNAVAILABLE;
}

// Researches one upgrade, instantly when days is 0.
inline int research(int64_t team, uint32_t upgrade, int days = 0) { return research(detail::request(team, upgrade, days)); }

inline int develop(std::string_view request)
{
    auto t = detail::table();
    return t ? detail::text(t->develop, request) : SWOFTY_ASSET_UNAVAILABLE;
}

inline int develop(int64_t team, uint32_t upgrade, int days = 0) { return develop(detail::request(team, upgrade, days)); }

inline int fit(std::string_view request)
{
    auto t = detail::table();
    return t ? detail::text(t->fit, request) : SWOFTY_ASSET_UNAVAILABLE;
}

// Fits a developed upgrade onto one car (0 or 1).
inline int fit(int64_t team, uint32_t upgrade, int car) { return fit(detail::request(team, upgrade, 0, car)); }

inline int unfit(std::string_view request)
{
    auto t = detail::table();
    return t ? detail::text(t->unfit, request) : SWOFTY_ASSET_UNAVAILABLE;
}

inline int unfit(int64_t team, uint32_t upgrade, int car) { return unfit(detail::request(team, upgrade, 0, car)); }

// Cancels research or development in progress, with the game's refund.
inline int cancel(std::string_view request)
{
    auto t = detail::table();
    return t ? detail::text(t->cancel, request) : SWOFTY_ASSET_UNAVAILABLE;
}

inline int cancel(int64_t team, uint32_t upgrade, int car = -1) { return cancel(detail::request(team, upgrade, 0, car)); }

// Puts upgrades back to their unresearched state.
inline int reset(std::string_view request)
{
    auto t = detail::table();
    return t ? detail::text(t->reset, request) : SWOFTY_ASSET_UNAVAILABLE;
}

inline int reset(int64_t team, uint32_t upgrade) { return reset(detail::request(team, upgrade, 0)); }

}
