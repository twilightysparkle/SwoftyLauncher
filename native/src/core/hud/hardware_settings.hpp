#pragma once
#include "core/hud/arm_policy/game_settings.hpp"

#include <cstdint>
#include <string>

namespace hud::hardware_settings {

std::wstring path();
hud::arm_policy::FgSetting frame_gen(const std::wstring &path);

// What the core follows in the game's hardware settings file. found is false while there is no such file.
struct Read {
    std::wstring path;
    bool found = false;
    uint64_t at = 0;
    hud::arm_policy::FgSetting fg;
    int hdr = -1;
};

// Reads the file on the calling thread, once a process: a setup calls it before its hooks draw.
void read_at_load();

// One reader's view of the file, which a thread of its own reads again every two seconds while a reader asks: a drive
// that hangs never holds up the thread that draws. refresh() never waits and is true when value was set.
class Watch {
public:
    bool refresh();
    Read value;

private:
    uint64_t seen = 0;
};

}
