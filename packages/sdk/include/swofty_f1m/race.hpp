// SPDX-License-Identifier: MIT
#pragma once
#include <swofty_f1m/career.hpp>
#include <swofty_f1m/host.hpp>

// The race. Reading it needs nothing; the first order takes race.control for the addon, and a puppet race.puppet.
// release() gives them back.

namespace swofty::f1m::race {

// The session as the last race.tick had it.
inline Result<json::Value> frame() { return detail::parsed(detail::text(&SwoftyF1mHost::race, &SwoftyF1mRace::frame)); }

// { "<car index>": "player" | "ai" | "remote" } or { "teams": { "<career team id>": mode } }.
inline Status set_controllers(const json::Value &modes)
{
    return detail::call(&SwoftyF1mHost::race, &SwoftyF1mRace::set_controllers, json::dump(modes).c_str());
}

// An order to a car, or to the session with car -1; fn(Status, std::string_view result) gets how it went.
template <class F> Status command(std::int32_t car, const char *name, const json::Value &args, F fn)
{
    const std::string text = json::dump(args);
    return detail::queued(&SwoftyF1mHost::race, &SwoftyF1mRace::command, std::move(fn), car, name, text.c_str());
}

// The modal screens that stop pausing the race: "pit_options", "strategy", "notifications", "car_modals".
inline Status no_pause_layers(const json::Value &layers)
{
    return detail::call(&SwoftyF1mHost::race, &SwoftyF1mRace::no_pause_layers, json::dump(layers).c_str());
}

// Shows another game's race in this one. A frame is that game's race.tick, with its "recording".
inline Status puppet_begin() { return detail::call(&SwoftyF1mHost::race, &SwoftyF1mRace::puppet_begin); }
inline Status puppet_end() { return detail::call(&SwoftyF1mHost::race, &SwoftyF1mRace::puppet_end); }
inline Status puppet_apply(const char *frame)
{
    return detail::call(&SwoftyF1mHost::race, &SwoftyF1mRace::puppet_apply, frame, static_cast<const char *>(nullptr));
}

}
