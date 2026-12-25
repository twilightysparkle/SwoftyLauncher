#pragma once

#include "core/apply/content/setup_wire.hpp"

#include <vector>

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
// The steps a car setup message may have been written with, this game's own cells first, then the cells without a layout
// and with each layout of the registry; false before arm() resolved the cells.
bool wire_read_tables(std::vector<apply::content::WireTable> &tables);
// The steps to write a car setup message with: a launcher that reads a layout only when the setup screen opens has none
// on before that, so until then they are the cells without the layout.
bool wire_write_steps(apply::content::SetupSteps &steps);

}
