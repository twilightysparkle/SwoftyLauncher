#pragma once

#include <cstddef>
#include <cstdint>

namespace swofty_core::live {
struct Snapshot;
}

namespace runtime {

void race_watch_setup();
void race_watch_flow(uint32_t hash, uint32_t to, const char *name);
void race_watch_screen(const char *name);
void race_watch_game_line(const char *line);
// A car completed a lap; race_watch_laps_read once the site that sees them is hooked.
void race_watch_lap();
void race_watch_laps_read();
// From the live state's tick, on the frame thread, with what it just published.
void race_watch_cars(const swofty_core::live::Snapshot &published);
// Once a frame.
void race_watch_tick();
// "loading screen switched on N s ago, no off seen" and the like, or nothing when none has been on. Takes no lock.
size_t loading_view_report(char *out, size_t cap);

}
