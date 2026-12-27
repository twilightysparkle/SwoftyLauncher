#pragma once

#include "core/runtime/json.hpp"

#include <string>

namespace runtime::lap_host {

// The wrapper supplies this line before starting the game. It is advisory only:
// the core must never label a recording session as practice.
inline std::string unranked_notice(const std::string &text)
{
    json::Value doc;
    if (!json::parse(text, doc) || doc.type != json::Value::Obj || doc["tt_boards"].b)
        return {};
    return doc["tt_unranked"].str();
}

}
