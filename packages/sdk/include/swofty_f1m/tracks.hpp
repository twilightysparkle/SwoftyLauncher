// SPDX-License-Identifier: MIT
#pragma once
#include <vector>
#include <swofty_f1m/host.hpp>

// The tracks addons added to this game. A track's id may differ in another player's game; its key does not, and its hash
// is equal in two games that race the same track. Pointers stay good. Any thread.

namespace swofty::f1m::tracks {

inline std::vector<const SwoftyF1mTrack *> all()
{
    std::vector<const SwoftyF1mTrack *> out;
    const auto *t = detail::table(&SwoftyF1mHost::tracks);
    if (!detail::has(t, &SwoftyF1mTracks::count) || !detail::has(t, &SwoftyF1mTracks::at))
        return out;
    for (std::uint32_t i = 0, n = t->count(); i < n; i++)
        if (const auto *track = t->at(i))
            out.push_back(track);
    return out;
}

// nullptr when no addon added it: a track of the game's own, or one this game does not have.
inline const SwoftyF1mTrack *by_id(std::int32_t id)
{
    const auto *t = detail::table(&SwoftyF1mHost::tracks);
    return detail::has(t, &SwoftyF1mTracks::by_id) ? t->by_id(id) : nullptr;
}

inline const SwoftyF1mTrack *by_key(const char *key)
{
    const auto *t = detail::table(&SwoftyF1mHost::tracks);
    return detail::has(t, &SwoftyF1mTracks::by_key) ? t->by_key(key) : nullptr;
}

}
