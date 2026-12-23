#pragma once
#include "core/render/postfx/view_logic.hpp"

#include <cstdint>

// A menu screen can draw some of its frames with the picture and the HUD in one list, which leaves no place for the
// passes, and the others split in two, which does. Running the passes on the second kind alone makes the picture jump,
// so on such a screen they are held off altogether.
namespace render::postfx {

// How long the view has to read as a menu before a hold can start: the game passes through flow nodes without a name
// for a few frames at lights out, which read as a menu.
inline constexpr uint64_t MENU_SETTLE_MS = 1000;
// How long a hold lasts past the last list without a place. Time, not frames: it is what the player sees, and it does
// not change with the frame rate.
inline constexpr uint64_t MENU_HOLD_MS = 1000;

// Menu and nothing else: the game's flow has been seen, and the view is not a replay, a cutscene, paused or photo mode.
inline bool menu_screen(bool flow_seen, uint32_t flags) { return flow_seen && flags == MENU; }

// What a submitted list did, as far as a hold asks.
struct PictureList {
    bool picture = false, passes = false, closes = false, back = false, ui = false, fresh = false;
};

// Whether a list draws the picture and the HUD into a back buffer that still waits for the passes, with no HUD-less
// step of its own to run them at.
inline bool without_place(const PictureList &l) { return l.picture && !l.passes && !l.closes && l.back && l.fresh && l.ui; }

struct MenuHold {
    enum End : uint8_t { NOT_ENDED, QUIET, LEFT_MENU };
    uint64_t menu_since = 0, until = 0;
    unsigned began = 0;
    bool on = false;
    // A hold ran out since the menus were opened. When the screen then draws such a list again, the next hold lasts
    // until the menus are left: passes that come back between two holds show as a flick every few seconds.
    bool ran_out = false;

    void see(bool menu, uint64_t now)
    {
        if (!menu) {
            menu_since = 0;
            ran_out = false;
        } else if (!menu_since) {
            menu_since = now;
        }
    }

    bool holds(bool menu, uint64_t now) const { return on && menu && now < until; }

    // A list without a place was submitted in frame: true when it starts a hold. Each one renews it.
    bool no_place(bool menu, uint64_t now, unsigned frame)
    {
        see(menu, now);
        if (!menu || now - menu_since < MENU_SETTLE_MS)
            return false;
        until = ran_out ? UINT64_MAX : now + MENU_HOLD_MS;
        if (on)
            return false;
        on = true;
        began = frame;
        return true;
    }

    // A frame closes: why the hold ends with it, when it does.
    End end(bool menu, uint64_t now)
    {
        see(menu, now);
        if (!on || holds(menu, now))
            return NOT_ENDED;
        on = false;
        ran_out = menu;
        return menu ? QUIET : LEFT_MENU;
    }
};

}
