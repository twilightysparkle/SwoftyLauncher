// SPDX-License-Identifier: MIT
#pragma once
#include <cstddef>
#include <span>
#include <string_view>
#include <vector>
#include <swofty_f1m/host.hpp>

// The career: its database, the player's saves in the addon's slots, days, and which teams are people's. The first call
// that changes the game takes career.live, career.flow or career.humans for the addon; release() gives it back.

namespace swofty::f1m {

namespace detail {

// What a queued call ran into: its function gets (Status, std::string_view result) once, on the game thread. When the call
// is not queued, the status says so and the function is not called.
template <class F> void answered(SwoftyF1mStatus s, const void *data, std::size_t size, void *user)
{
    auto *fn = static_cast<F *>(user);
    (*fn)(Status{static_cast<Code>(s.code), s.reason ? s.reason : ""},
          std::string_view(data ? static_cast<const char *>(data) : "", data ? size : 0));
    delete fn;
}

template <class T, class E, class F, class... A> Status queued(const T *SwoftyF1mHost::*which, E T::*entry, F fn, A... a)
{
    const SwoftyF1mDoneFn done = answered<F>;
    return call(which, entry, a..., done, static_cast<void *>(keep(std::move(fn))));
}

}

namespace career {

// fn(Status, std::string_view): the live database's bytes.
template <class F> Status export_live(F fn)
{
    return detail::queued(&SwoftyF1mHost::career, &SwoftyF1mCareer::export_live, std::move(fn));
}

// Replaces the live career. reload: through the game's own load, for a change the game only takes there. The career is
// backed up for the player first; when that fails nothing is replaced and fn gets the reason.
template <class F> Status import_live(std::string_view bytes, bool reload, F fn)
{
    return detail::queued(&SwoftyF1mHost::career, &SwoftyF1mCareer::import_live, std::move(fn),
                          static_cast<const void *>(bytes.data()), bytes.size(),
                          reload ? SWOFTY_F1M_IMPORT_RELOAD : SWOFTY_F1M_IMPORT_LIVE);
}

template <class F> Status save_slot(const char *name, F fn)
{
    return detail::queued(&SwoftyF1mHost::career, &SwoftyF1mCareer::save_slot, std::move(fn), name);
}
template <class F> Status load_slot(const char *name, F fn)
{
    return detail::queued(&SwoftyF1mHost::career, &SwoftyF1mCareer::load_slot, std::move(fn), name);
}

// Holds the player's Continue; each press comes as SWOFTY_F1M_EVENT_CONTINUE_PRESSED.
inline Status hold(const char *reason) { return detail::call(&SwoftyF1mHost::career, &SwoftyF1mCareer::flow_hold, reason); }
inline Status let_go() { return detail::call(&SwoftyF1mHost::career, &SwoftyF1mCareer::flow_release); }

// Runs days, as Continue does, until the game stops by itself, or until `day`.
template <class F> Status advance(F fn)
{
    return detail::queued(&SwoftyF1mHost::career, &SwoftyF1mCareer::flow_advance, std::move(fn));
}
template <class F> Status advance_to(std::int64_t day, F fn)
{
    return detail::queued(&SwoftyF1mHost::career, &SwoftyF1mCareer::flow_advance_to, std::move(fn), day);
}

// The teams the game's AI does not manage.
inline Status set_human_teams(const std::vector<int> &teams)
{
    json::Array list;
    for (int id : teams)
        list.push_back(id);
    return detail::call(&SwoftyF1mHost::career, &SwoftyF1mCareer::set_human_teams,
                        json::dump(json::Value(std::move(list))).c_str());
}
inline Result<json::Value> human_teams()
{
    return detail::parsed(detail::text(&SwoftyF1mHost::career, &SwoftyF1mCareer::human_teams));
}

}

}
