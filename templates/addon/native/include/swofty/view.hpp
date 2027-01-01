// SPDX-License-Identifier: MIT
#pragma once
#include <windows.h>

#include <cstdint>

// Whether the game is paused. pause_reasons() is the game's pause reason mask, one bit per reason that
// holds the pause (the pause menu, a focus loss and so on); paused() is true while any bit is set. The
// core sets the mask from the game's own pause calls, and fires the `pause` event when it goes from 0 to
// non-zero and `resume` when it returns to 0 (SWOFTY_EVENT_PAUSE and SWOFTY_EVENT_RESUME).
//
// eye() is the world position of one view's camera (docs: reference/std/camera), read from the game's per-view
// camera matrices; it is false until the game has written that view's camera (skip the frame), on a core without the SwoftyCoreViewEye export or a build where the core does not
// find them. Any thread.
//
// Feature detection: the query is read only when the running swofty_core.dll exports
// SwoftyCorePauseReasons, so an addon built against this header also loads on an older core and sees
// available() false and a mask of 0 there. Any thread.

namespace swofty::view {

namespace detail {

using PauseFn = uint32_t (*)();

inline PauseFn pause_fn()
{
    static PauseFn fn = [] {
        HMODULE core = GetModuleHandleW(L"swofty_core.dll");
        return core ? reinterpret_cast<PauseFn>(GetProcAddress(core, "SwoftyCorePauseReasons")) : nullptr;
    }();
    return fn;
}

using EyeFn = int (*)(uint32_t, float *);

inline EyeFn eye_fn()
{
    static EyeFn fn = [] {
        HMODULE core = GetModuleHandleW(L"swofty_core.dll");
        return core ? reinterpret_cast<EyeFn>(GetProcAddress(core, "SwoftyCoreViewEye")) : nullptr;
    }();
    return fn;
}

}

// Writes the eye position (x, y, z) of view `view`, 0 to 3, as Ui_Camera_ProjectPointToClip numbers the views. False,
// with `out` untouched, when it cannot be read or the game has not written that view's camera.
inline bool eye(uint32_t view, float (&out)[3])
{
    auto fn = detail::eye_fn();
    return fn && fn(view, out) != 0;
}

// The running core reports the pause reasons.
inline bool available()
{
    return detail::pause_fn() != nullptr;
}

// The pause reason mask: 0 while the game runs.
inline uint32_t pause_reasons()
{
    auto fn = detail::pause_fn();
    return fn ? fn() : 0;
}

inline bool paused()
{
    return pause_reasons() != 0;
}

}
