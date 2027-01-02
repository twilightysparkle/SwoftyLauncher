// SPDX-License-Identifier: MIT
#pragma once
#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif

#include <swofty_api.h>

#include <cstdint>

// The game's camera descriptions (docs: reference/std/camera). The core knows where they are and how they are laid out,
// so an add-on needs no registers and no offsets. view_cameras() gives the cameras behind one view's
// site_Render_MainViewParamsCall; read() and write() take any camera description, the callee's second argument included.
//
// All three return false, and leave their output alone, on a core without the export, on a game build the layout was not
// checked on, and for memory that is not there. Call them on the thread whose hook handed you the pointers, while that
// hook runs: the pointers belong to the game.

extern "C" {

typedef struct SwoftyViewCameras {
    uint32_t view;     // 0 or 1
    void *view_object; // camera%u_pr, the object the call is about to fill
    void *camera;      // the description of camera%u
    void *camera_nj;   // the description of camera%u_nj
} SwoftyViewCameras;

typedef struct SwoftyCamera {
    float near_plane;
    float far_plane;
    float projection[16];      // 4x4, row major, row vectors, like the two below
    float world_to_view[16];
    float camera_to_world[16]; // the fourth row, [12] to [14], is the camera position
} SwoftyCamera;

}

namespace swofty::camera {

using ViewCameras = SwoftyViewCameras;
using Camera = SwoftyCamera;

namespace detail {

template <class Fn> Fn core_fn(const char *name)
{
#ifdef _WIN32
    HMODULE core = GetModuleHandleW(L"swofty_core.dll");
    return core ? reinterpret_cast<Fn>(GetProcAddress(core, name)) : nullptr;
#else
    (void)name;
    return nullptr;
#endif
}

}

// For a SWOFTY_SITE handler of site_Render_MainViewParamsCall: pass the handler's context.
inline bool view_cameras(const SwoftyContext &site, ViewCameras &out)
{
    static const auto fn = detail::core_fn<int (*)(const SwoftyContext *, ViewCameras *)>("SwoftyCoreViewCameras");
    return fn && fn(&site, &out) != 0;
}

inline bool read(const void *description, Camera &out)
{
    static const auto fn = detail::core_fn<int (*)(const void *, Camera *)>("SwoftyCoreCameraRead");
    return fn && fn(description, &out) != 0;
}

// Writes the three matrices. near_plane and far_plane are read only. Read first and change what you mean to change.
inline bool write(void *description, const Camera &in)
{
    static const auto fn = detail::core_fn<int (*)(void *, const Camera *)>("SwoftyCoreCameraWrite");
    return fn && fn(description, &in) != 0;
}

}
