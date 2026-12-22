---
title: string
description: A string record replaces one of F1 Manager 2024's strings by its localisation key, such as a track's or a race's name, in each language.
---

# string

A `string` record replaces a game string by its localisation key, in each language the record gives.

```json [registry/strings.json]
{
  "records": [
    {
      "registry": "string",
      "key": "TRACK_NAME_16",
      "data": { "en": "Bahrain International Circuit (Reverse)", "de": "Bahrain International Circuit (Rückwärts)" }
    },
    {
      "registry": "string",
      "key": "RACE_NAME_16",
      "data": { "en": "Bahrain Reverse Grand Prix" }
    },
    {
      "registry": "string",
      "key": "TRACK_COUNTRY_16",
      "data": { "en": "Bahrain" }
    }
  ]
}
```

- The key is the game's localisation key without its brackets: the game shows `[TRACK_NAME_16]` as the name of the track in slot 16.
- The texts are keyed by the game's culture names: `en`, `de`, `es`, `es-MX`, `fr`, `it`, `ja`, `nl`, `pl`, `pt`, `ru`, `tr`, `zh-Hans` and `zh-Hant`, the languages the game has text in, and `ko`, `fi`, `sv`, `nb`, `da`, `th`, `hu` and `cs`, its other menu languages.
- `en` is required. The game's language picks the text, else its parent language (`es` for `es-MX`), else `en`. Spanish with a Latin American locale is `es-MX`.
- **`when`**: `{ "option", "is" | "not" }` or `{ "career" }`, as in other registries. With `career`, `save_has` names a `Custom_` table the loaded career's save must have, so a name a newer version of a season adds (its feeder teams) stays off careers started before it. A career being created counts as having it.
- One record per key applies. Two records on one key are a [conflict](/f1-manager-2024/std/conflicts).
- A key the game nests in another key shows the record's text too:

```text
[RACE_NAME_YEAR:Race=[RACE_NAME_16]:Year={2024}]
goes to the game as
[RACE_NAME_YEAR:Race=|Bahrain Reverse Grand Prix|:Year={2024}]
```

  The nested text loses any `|`, `[` and `]`.

The track keys are `TRACK_NAME_<id>`, `RACE_NAME_<id>`, `TRACK_COUNTRY_<id>` and `TRACK_CITY_<id>`, by [TrackID](/f1-manager-2024/registries/track#ids). A [`track`](/f1-manager-2024/registries/track) record sets its own name and country, and needs no `string` record for them.

<!-- TODO(docs): from the uicore lane's schema (std/schemas/string.json, committed) and games/f1_manager_24/core/std/strings.js (51356a712, the language from System.LanguageCode; nested keys fa8892ce4, not proven in game yet). A track record writes the track keys itself, as string records and into the game's Volta.locres (track 647ef6404). Culture names, parent and es-MX from uicore 1c81a5ecd, e92c9ab13 (the cz/zh mismatch reported 00:30 is fixed). -->
