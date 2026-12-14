---
title: font
description: A font record registers a font file from the addon under a family name, for use in the addon's CSS.
---

# font

A `font` record registers font files from the addon. Its key is the family name the addon's CSS uses.

```json [registry/fonts.json]
{
  "records": [
    {
      "registry": "font",
      "key": "TowerSans",
      "data": {
        "files": [
          { "file": "fonts/TowerSans-Regular.ttf" },
          { "file": "fonts/TowerSans-Bold.ttf", "weight": "bold" },
          { "file": "fonts/TowerSans-Italic.ttf", "style": "italic" }
        ]
      }
    }
  ]
}
```

```css [ui/swofty/addons/yourname.tower/main.css]
.tower-row { font-family: TowerSans; }
.tower-row .position { font-weight: bold; }
```

- **`file`**: one font file, a TTF, OTF, WOFF or WOFF2, as a path in the addon's folder `ui/swofty/addons/<id>/`. With `weight` and `style` next to it.
- **`files`**: in place of `file`, one entry per file of the family, each with its own `file`, `weight` and `style`.
- **`weight`**: `normal`, `bold` or `100` to `900`. `normal` unless given.
- **`style`**: `normal`, `italic` or `oblique`. `normal` unless given.
- The key, the family name, takes letters, digits, spaces, `-` and `_`.
- Pick a family name no other addon uses: start it with your addon's name. The game's own fonts are `F1Font`, `DisplayFont` and `ParagraphFont`. A record with one of their names replaces the game's font.

<!-- TODO(docs): from the uicore lane's schema (std/schemas/font.json, committed) and games/f1_manager_24/core/std/fonts.js (51356a712). A game font name logs "font F1Font from <id> replaces the game's own F1Font". -->
