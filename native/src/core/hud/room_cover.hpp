#pragma once
#include <string>

#include "core/hud/hud_drawlist.hpp"

namespace hud::room_cover {

bool setup();
bool active();
void reveal_dialog();
// A UI screen opened, and a game message was raised: what the cover's stall watch goes by.
void screen(const char *name);
void message(const char *id);
// The game could not load the profile: it asks about the save next.
void profile_failed();
// The start holds the front end before the main menu because no profile has loaded, and the profile that did load.
void profile_waited();
void profile_loaded();
void step(const char *what, float fraction, float ceiling = -1.0f);
void set_subtitle(const char *text);
void paint(hud::drawlist::Frame &frame, uint64_t now);

struct Snapshot {
    bool active = false;
    std::string label;
    int percent = 0;
};
Snapshot snapshot();

}
