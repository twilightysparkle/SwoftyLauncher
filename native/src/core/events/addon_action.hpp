#pragma once

#include <string>

namespace runtime {
// A settings button posts an event to the owning addon on the next flow tick.
bool events_addon_action(const std::string &addon, const std::string &id, bool in_session);
}
