#pragma once

#include <string>

// Reads of the game assets library (game_assets.cpp) for the core's own use, beside the SwoftyCoreGameAssets table.
namespace swofty_core::assets {

// The whole resource, looked for in the one game archive known to carry it (2025_asset_groups/...) and its overlays, and
// through the package's index, which opens every archive of the package, only when that read cannot give the same bytes.
// Answers a SWOFTY_ASSET_* code; it reads the disk, so not on a game thread.
int read_known(const char *archive, const char *uri, std::string &out);

}
