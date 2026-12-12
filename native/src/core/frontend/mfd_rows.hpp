#pragma once

// The addon rows of the race MFD (mfd_rows.cpp): the rows swofty/settings.json lists, stepped by the player's MFD left
// and right.
namespace frontend::mfd_rows {

void setup();
void tick();
bool set_classic_wing_text(const char *text);

}
