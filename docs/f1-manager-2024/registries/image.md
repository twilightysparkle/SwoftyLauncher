---
title: image
description: An image record replaces one of F1 Manager 2024's images by its image key, such as a track's banner or a team's logo, with a PNG or SVG from the addon.
---

# image

An `image` record replaces a game image with an image from the addon. Its key is an image key from the [catalogue](/f1-manager-2024/catalogues/images).

```json [registry/images.json]
{
  "records": [
    {
      "registry": "image",
      "key": "track.6.banner",
      "data": { "file": "monaco-banner.png" }
    },
    {
      "registry": "image",
      "key": "team.6.logo",
      "data": { "file": "img/williams-classic.svg" }
    },
    {
      "registry": "image",
      "key": "staff.254.face",
      "data": { "file": "img/face-254.png", "when": { "career": "2020" } }
    }
  ]
}
```

- **`file`**: the image, a PNG, SVG, JPG or WebP file, as a path in the addon's folder `ui/swofty/addons/<id>/`, or beside `swofty.json` (`career/2020/teams/x.png`) when that folder has no such file. The launcher puts it in the generated pak; a file that is in neither is a build warning.
- **`game`**: instead of `file`, a game image by the path the game's own UI uses, such as `TeamLogos/Standard/Ferrari` (letters, digits, `_` and `-` in `/`-separated parts). Nothing is copied; the record points at the image the game already loads, and `when.career` applies as for `file`. Exactly one of `file` and `game`.
- **`when`**: `{ "option", "is" | "not" }` or `{ "career" }`, as in other registries. With `career`, the image replaces the game's only inside careers of that [career type](/f1-manager-2024/registries/career).
- **`when.save_has`**, with `career`: a `Custom_` table the loaded career's save must have, so art for something a newer version of a season adds (its feeder teams) stays off careers started before it. A career being created counts as having it.
- A `staff.<StaffID>.face` or `.body` key replaces that person's face or body photo everywhere the game draws it.
- The game draws the image at the size of the one it replaces. Make it the same size and shape.
- One record per key applies. Two records on one key are a [conflict](/f1-manager-2024/std/conflicts).

A [`track`](/f1-manager-2024/registries/track) record brings its own minimaps and art, and needs no `image` record for them.

<!-- TODO(docs): from the uicore lane's schema (std/schemas/image.json, committed) and games/f1_manager_24/core/std/images.js (51356a712). Check the sizes per key. -->
