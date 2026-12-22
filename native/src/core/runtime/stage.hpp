#pragma once

#include <string>

namespace runtime {

enum Stage { STAGE_WINDOW = 1 };

// Runs fn at every loader stage; a handler registered after the window stage gets it once its setup is done.
void on_stage(void (*fn)(int stage));
void when_code_ready(const char *what, void (*fn)());
// As when_code_ready, but on a packed build it runs in the pass where the code reads decrypted ahead of the deferred
// hooks and every other setup, so its code writes land before a hook copies the bytes they change.
void when_code_ready_first(const char *what, void (*fn)());
bool code_ready();

// Gives the window stage to the handlers registered after it (a setup deferred on a packed build).
void stage_catch_up();

// Whether a runtime asset feature is on: stable ones always, experimental ones when assets.json lists them.
bool enabled(const char *feature, const char *what);
std::string load_stage();
// The commit that follows the last addon's load has started: the only commit of a window-stage boot, the second of an
// early-stage boot.
bool addons_loaded();
// The loader has given the window stage.
bool window_reached();

}
