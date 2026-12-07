#pragma once
#include <cstdint>

#include <swofty_api.h>

#include "core/frontend/view_state.hpp"

namespace swofty_core::live::hud {

struct Shown {
    bool known = false;
    uint8_t hidden_by = 0;
};

inline Shown from_view(bool flow_seen, uint32_t flags, uint32_t pause_reasons)
{
    if (!flow_seen)
        return {};
    uint8_t by = 0;
    if (flags & frontend::view::MENU)
        by |= SWOFTY_LIVE_HUD_MENU;
    if (flags & frontend::view::CUTSCENE)
        by |= SWOFTY_LIVE_HUD_CUTSCENE;
    if (flags & frontend::view::REPLAY)
        by |= SWOFTY_LIVE_HUD_REPLAY;
    if (flags & frontend::view::PHOTO)
        by |= SWOFTY_LIVE_HUD_PHOTO;
    if (pause_reasons)
        by |= SWOFTY_LIVE_HUD_PAUSED;
    return {true, by};
}

// At lights out the game passes through unnamed flow nodes between StartLights and InGame for two or three frames,
// which read as the menu. A menu-only hide within BRIDGE_MS of the last shown frame keeps the HUD shown.
class Bridge {
public:
    static constexpr uint64_t BRIDGE_MS = 100;

    Shown step(const Shown &h, uint64_t now_ms)
    {
        if (h.known && !h.hidden_by) {
            shown_ = true;
            shown_at_ = now_ms;
            return h;
        }
        if (shown_ && h.known && h.hidden_by == SWOFTY_LIVE_HUD_MENU && now_ms - shown_at_ <= BRIDGE_MS)
            return {true, 0};
        shown_ = false;
        return h;
    }

private:
    bool shown_ = false;
    uint64_t shown_at_ = 0;
};

namespace fv = frontend::view;
static_assert(fv::UNKNOWN == SWOFTY_LIVE_CAMERA_UNKNOWN && fv::COCKPIT == SWOFTY_LIVE_CAMERA_COCKPIT &&
                  fv::TCAM == SWOFTY_LIVE_CAMERA_TCAM && fv::TCAM_OFFSET == SWOFTY_LIVE_CAMERA_TCAM_OFFSET &&
                  fv::CHASE_NEAR == SWOFTY_LIVE_CAMERA_CHASE_NEAR && fv::CHASE_FAR == SWOFTY_LIVE_CAMERA_CHASE_FAR &&
                  fv::OTHER == SWOFTY_LIVE_CAMERA_OTHER && fv::TRACKSIDE == SWOFTY_LIVE_CAMERA_TRACKSIDE &&
                  fv::REVERSE_POD == SWOFTY_LIVE_CAMERA_REVERSE_POD && fv::NOSE == SWOFTY_LIVE_CAMERA_NOSE &&
                  fv::NOSE_ALT == SWOFTY_LIVE_CAMERA_NOSE_ALT && fv::WING == SWOFTY_LIVE_CAMERA_WING,
              "SWOFTY_LIVE_CAMERA_* are the view state's kinds");

// The camera the game shows, from the view state: the bit is set while the state is valid and names a camera.
inline void apply_camera(SwoftyLiveSession &s, const fv::State &v)
{
    if (v.valid && v.kind != fv::UNKNOWN && v.kind <= fv::WING) {
        s.camera = uint8_t(v.kind);
        s.have |= SWOFTY_LIVE_SHAVE_CAMERA;
    } else {
        s.camera = SWOFTY_LIVE_CAMERA_UNKNOWN;
        s.have &= ~SWOFTY_LIVE_SHAVE_CAMERA;
    }
}

inline void apply(SwoftyLiveSession &s, const Shown &h)
{
    s.hud_visible = h.known && !h.hidden_by;
    s.hud_hidden_by = h.known ? h.hidden_by : 0;
    if (h.known)
        s.have |= SWOFTY_LIVE_SHAVE_HUD;
    else
        s.have &= ~SWOFTY_LIVE_SHAVE_HUD;
}

}
