#pragma once

// The per-scope setup screen layout's game hooks (setup_layout_hooks.cpp).

namespace swofty_core::setup_layout_hooks {

// Finds the three game sites and places the hooks; with nothing to show (no layout file, no probe) it does nothing.
void arm();
// Enters or leaves the layout for the current facts. Called at every populate, before every ApplyTuning and before the
// session start loads the cars' fuel (Game_CarSetup_SessionFuelLoad).
void refresh();
// The setup screen's cells of a slider (car_setup.sliders min, max and steps, as the screen reads them now); false
// before arm() resolved them.
bool slider_cells(int slider, float &min, float &max, int &steps);

}
