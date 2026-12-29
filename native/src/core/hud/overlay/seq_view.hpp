#pragma once
#include <cstdint>

#include <swofty_api.h>

namespace hud::seq {

// Whether a sequence may cover the screen in a view the live HUD reads (hidden_by holds SWOFTY_LIVE_HUD_* flags): a
// menu, a cutscene or a replay. Never in photo mode, even when it was opened from a replay or the pause menu, and
// never for a pause alone: a session's pause menu reads only paused, and in an online session or a room the car
// drives on under it, which the core can not tell from an offline session.
constexpr bool coverable(bool known, uint8_t hidden_by)
{
    if (!known || (hidden_by & SWOFTY_LIVE_HUD_PHOTO))
        return false;
    return (hidden_by & (SWOFTY_LIVE_HUD_MENU | SWOFTY_LIVE_HUD_CUTSCENE | SWOFTY_LIVE_HUD_REPLAY)) != 0;
}

}
