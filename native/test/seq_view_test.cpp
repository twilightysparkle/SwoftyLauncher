// Host-native unit test for the views an overlay sequence may cover (native/src/core/hud/overlay/seq_view.hpp).
// Built and run by native/test/run_tests.sh seq_view.

#include "core/hud/overlay/seq_view.hpp"

#include <cstdint>
#include <cstdio>

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    using hud::seq::coverable;
    constexpr uint8_t MENU = SWOFTY_LIVE_HUD_MENU, CUTSCENE = SWOFTY_LIVE_HUD_CUTSCENE, REPLAY = SWOFTY_LIVE_HUD_REPLAY,
                      PHOTO = SWOFTY_LIVE_HUD_PHOTO, PAUSED = SWOFTY_LIVE_HUD_PAUSED;

    expect(coverable(true, MENU), "a menu is covered");
    expect(coverable(true, CUTSCENE), "a cutscene is covered");
    expect(coverable(true, REPLAY), "a replay is covered");
    expect(coverable(true, MENU | PAUSED), "a menu over a pause is covered");

    expect(!coverable(true, 0), "driving is never covered");
    expect(!coverable(false, MENU), "an unknown view is never covered");

    expect(!coverable(true, PHOTO), "photo mode is never covered");
    expect(!coverable(true, REPLAY | PHOTO), "photo mode opened from a replay is never covered");
    expect(!coverable(true, PAUSED | PHOTO), "photo mode opened from the pause menu is never covered");
    expect(!coverable(true, MENU | PHOTO), "photo mode reading as a menu is never covered");

    expect(!coverable(true, PAUSED), "a pause alone (a session's pause menu, which drives on online) is never covered");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
