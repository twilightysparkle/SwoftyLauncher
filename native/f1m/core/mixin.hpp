#pragma once
#include <swofty_f1m_api.h>

namespace f1m {

struct Plugin;

// The host's `mixin` table: hooks on the game's native functions (swofty_f1m_api.h).
const SwoftyF1mMixin *mixin_table();
// Takes a plugin's handlers out of every chain, as the core unloads it. True when it had put one in, now or before: a
// thread of the game's may still be in it, so its image has to stay.
bool mixin_drop(const Plugin *plugin);

} // namespace f1m
