// SPDX-License-Identifier: MIT
#pragma once
#include <string>
#include <swofty_f1m/host.hpp>

// The addon's options from swofty.json, as the player set them. One changed in the launcher applies at the next start of
// the game. Any thread.

namespace swofty::f1m::settings {

inline Result<bool> toggle(const char *id)
{
    int v = 0;
    const Status s = detail::call(&SwoftyF1mHost::settings, &SwoftyF1mSettings::toggle, id, &v);
    return s ? Result<bool>(v != 0) : Result<bool>(s);
}

inline Result<double> number(const char *id)
{
    double v = 0;
    const Status s = detail::call(&SwoftyF1mHost::settings, &SwoftyF1mSettings::number, id, &v);
    return s ? Result<double>(v) : Result<double>(s);
}

inline Result<std::string> text(const char *id) { return detail::text(&SwoftyF1mHost::settings, &SwoftyF1mSettings::text, id); }

// Every option: { "<id>": value }.
inline Result<json::Value> all() { return detail::parsed(detail::text(&SwoftyF1mHost::settings, &SwoftyF1mSettings::json)); }

}
