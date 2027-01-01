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

## When a binding is missing

A wrap or a site needs its binding to resolve, and so does an address taken through `swofty::game`. When one does not, as can happen on a build the binding was not checked on, swofty_core drops the add-on and installs none of its hooks. A mixin has no optional flag. An add-on that has to keep working without a binding writes its own `SwoftyAddonInit` and passes that [record](/reference/addons/hooking#the-swoftymixin-record) to `register_mixins` only when `api->resolve` of its name is not 0.

## Builds

The binding and the read were checked on Steam 1.0.145 (26566308). The EA App build has not been checked.
