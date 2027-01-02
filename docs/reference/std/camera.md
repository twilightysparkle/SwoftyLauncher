# Camera projection

For an add-on that moves a camera or projects world positions itself. The bindings and `eye` need launcher 1.13.104 or later: set `"compat": { "launcher": ">=1.13.104" }` in the [manifest](/reference/addons/manifest#compat).

## Wrap the projection

`Ui_Camera_ProjectPointToClip` turns a world position into clip coordinates for a view. Wrap it through the core, so several add-ons can share it:

```cpp
#include <swofty/game.hpp>
#include <swofty/mixin.hpp>
#include <swofty/view.hpp>

SWOFTY_WRAP(Ui_Camera_ProjectPointToClip, float *, float *out_clip, const float *point, uint32_t view, uint8_t rebuild)
{
    float eye[3];
    if (swofty::view::eye(view, eye))
    {
        // eye is where this view's camera stands, in the same coordinates as point
    }
    return orig(out_clip, point, view, rebuild);
}
```

| Argument | Meaning |
|---|---|
| `out_clip` | four floats the game writes; divide x and y by w for the position on screen |
| `point` | the world position, three floats |
| `view` | which view's camera, 0 to 3 |
| `rebuild` | not 0 to compose the matrix again |

The function returns `out_clip`.

The game keeps **one** copy of the world to clip matrix. It composes it on the first call, when `rebuild` is not 0, and on the first call after the game has dropped the copy. Any other call uses the copy whatever `view` says, so its result can belong to another view than the one `eye` was asked for. To move what is projected, change `point`, or change the result after `orig`.

## A view's eye position

`swofty::view::eye(view, out)` writes the world position of that view's camera. It returns false, and leaves `out` alone, until the game has written that view's camera, for a view above 3, on a core without the `SwoftyCoreViewEye` export, and on a game build where the core does not find the camera matrices. Skip the frame when it returns false.

## The per-view call

`site_Render_MainViewParamsCall` is the call in the game's camera updater that fills `camera%u_pr`, once for each view. Run code there with `SWOFTY_SITE`, which several add-ons can share. The handler runs before the call, with the view object in `rcx` and a camera description in `rdx`:

```cpp
SWOFTY_SITE(site_Render_MainViewParamsCall, swofty::Context &c)
{
    auto view_object = reinterpret_cast<void *>(c.rcx);
}
```

`SWOFTY_REDIRECT` replaces the callee instead. Two redirects on one call conflict, and so do a site and a redirect ([Chains](/reference/addons/hooking#chains)); every add-on in a conflict is dropped.

Either one changes where the callee is called from: a site runs the call from the hook's copy of it, and a redirect from your handler. A hook on the callee that tells this call apart by its return address can then stop matching. Comparing the callee's first argument with the `rcx` a site saw does not depend on the return address.

## Camera descriptions

`swofty/camera.hpp` reads and writes the game's cameras for you, so an add-on needs no registers and no offsets. It needs launcher 1.13.107 or later.

A view has three cameras that matter at the per-view call: `camera%u_pr`, which the call is about to fill, and `camera%u` and `camera%u_nj`, which the updater filled before it. What `_nj` and `_pr` stand for is not known. `view_cameras` finds them from the site's context:

```cpp
#include <swofty/camera.hpp>

static thread_local swofty::camera::ViewCameras current;

SWOFTY_SITE(site_Render_MainViewParamsCall, swofty::Context &c)
{
    if (!swofty::camera::view_cameras(c, current))
        current = {};
}

SWOFTY_WRAP(Render_SceneView_BuildViewParams, uintptr_t, void *view_object, void *description, uintptr_t a, uintptr_t b)
{
    swofty::camera::Camera camera;
    if (view_object && view_object == current.view_object && swofty::camera::read(description, camera))
    {
        camera.camera_to_world[13] += 0.1f;
        // change world_to_view to match
        swofty::camera::write(description, camera);
    }
    return orig(view_object, description, a, b);
}
```

| `ViewCameras` | Meaning |
|---|---|
| `view` | 0 or 1 |
| `view_object` | `camera%u_pr`, the object the call fills |
| `camera` | the description of `camera%u` |
| `camera_nj` | the description of `camera%u_nj` |

`description` can be `camera` itself, so compare them before you change both.

| `Camera` | Meaning |
|---|---|
| `near_plane`, `far_plane` | the clip distances; `write` leaves them |
| `projection` | 4x4, row major, row vectors; [0] and [5] scale x and y, [11] is 0 for an orthographic camera |
| `world_to_view` | the inverse of `camera_to_world` |
| `camera_to_world` | the camera's axes, with its position in [12] to [14] |

Without a headset the callee copies the three matrices of the description you pass on into the object it fills. What it does with them with a headset is not described here. `camera` and `camera_nj` are already built, and a change to them stays until the game fills them again.

All three functions return false on a core without the export, on a game build other than Steam 1.0.141 and 1.0.145 (the EA App build has not been checked), and for memory that is not there.

## When a binding is missing

A wrap or a site needs its binding to resolve, and so does an address taken through `swofty::game`. When one does not, as can happen on a build the binding was not checked on, swofty_core drops the add-on and installs none of its hooks. A mixin has no optional flag. An add-on that has to keep working without a binding writes its own `SwoftyAddonInit` and passes that [record](/reference/addons/hooking#the-swoftymixin-record) to `register_mixins` only when `api->resolve` of its name is not 0.

## Builds

The binding and the read were checked on Steam 1.0.145 (26566308). The EA App build has not been checked.
