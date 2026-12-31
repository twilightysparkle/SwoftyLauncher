#pragma once
#include <swofty_f1m_api.h>

namespace f1m {

struct Plugin;

// The host's `ue` table: the game's Unreal objects by name (swofty_f1m_api.h).
const SwoftyF1mUe *ue_table();
// Takes out every function hook of a plugin, as the core unloads it. Waits for one that runs on the game thread.
void ue_drop(const Plugin *plugin);

} // namespace f1m
