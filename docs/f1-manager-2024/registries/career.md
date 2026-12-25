---
title: career
description: A career record adds a way to start a career, such as a season. Its database changes and runtime records apply only inside careers of that type, and the stock career stays as the game ships it.
---

# career

A `career` record adds a **career type**: a way to start a career, such as the 2021 season. It only adds. The stock career, the stock database, the cars and the liveries stay exactly as the game ships them, in a stock career and on the menus. What a type brings applies only inside careers of that type, see [Scopes](/f1-manager-2024/std/scopes).

The key is the type's own name, such as `2021`; its id is `<addon id>/<key>`. A key holds letters, digits and `. - _`.

```json [registry/career.json]
{
  "records": [
    {
      "registry": "career",
      "key": "2021",
      "data": {
        "name": "2021 Season",
        "year": 2021,
        "tagline": "Hamilton against Verstappen, all the way to Abu Dhabi",
        "description": "Start in January 2021 with the 2021 teams, line-ups, cars and calendar.",
        "art": { "card": "career/2021/card.png", "background": "career/2021/background.png" },
        "facts": [ { "label": "Champion", "value": "Max Verstappen" }, { "label": "Races", "value": "22" } ],
        "teams": [
          { "team": 3, "name": "Red Bull Racing Honda", "logo": "career/2021/teams/redbull.png",
            "colour": "#1E41FF", "drivers": ["Max Verstappen", "Sergio Perez"] }
        ]
      }
    },
    {
      "registry": "db",
      "key": "bahrain-laps",
      "when": { "career": "2021" },
      "data": { "set": { "table": "Races_Tracks", "where": { "TrackID": 2 }, "values": { "Laps": 57 } } }
    }
  ]
}
```

| Field | | What it does |
|---|---|---|
| `name` | required | The title on the picker card and in the launcher's save list |
| `year` | required | The season the career starts in; the picker sorts by it |
| `art.card` | required | The picker card, a 16:9 image in the addon's folder, such as `career/2021/card.png` |
| `art.background` | optional | A full-screen image behind the picker while the card is selected |
| `tagline`, `description` | optional | Text on the picker card |
| `facts` | optional | Up to 4 label and value pairs on the card |
| `teams` | optional | The picker's team step: the stock slot `team` (1 to 10) the season's team races in, its `name`, `logo`, `colour` and `drivers`. A `colour` other than the stock team's is also the team's colour in this career, unless the season has a [colour](/f1-manager-2024/registries/colour) record for the slot. Without it the picker shows the stock teams |

Art and logos are looked up in `ui/swofty/addons/<id>/` first and beside `swofty.json` after it, and the launcher puts them in the generated pak. A file that is missing is a warning, and it is left out.

## `when.career`

A record of another registry scopes itself to career types with `when.career`: a key of the same addon's `career` records, a full `<addon id>/<key>`, or a list of either, which means any of them. It sits next to `when.option`, and both must hold. Another addon can target a season with the full id.

- **`db`** records with `when.career` go into that type's database only, never the stock database. A `db` record without it changes the stock database only, so an addon that adds career types should not ship one: the Library warns about it.
- **`string`, `image`, `font`, `ui.element`, `menu.page` and `menu.entry`** records apply while a career of that type is active.
- **`track`** records take no `when.career`. Their database rows go into the stock database and into every career type's, so any custom track can be a round in any season.
- A type of an addon that is off is left out without a word. A type that its own addon doesn't declare is a warning, and the record is left out.

## The database of a type

The launcher builds one database per career type on your computer, from your own `Volta`, the tracks' rows and the type's `db` records, in `games/f1_manager_24/build/careers/<addon>/<key>.db` of the data folder. They are never part of the generated pak, and never leave your computer.

Every one carries a marker table, `Swofty_Career`, which stays in the career's own database for its life:

| Key | Value |
|---|---|
| `career` | `<addon id>/<key>` |
| `addon` | The addon's id |
| `version` | The addon's version when the career started |
| `year`, `name` | From the record |
| `std` | The Swofty Std version |
| `created` | When the career started |

The launcher reads the marker to show each save's type, and keeps an index of careers by their `CareerID` in `games/f1_manager_24/careers/index.json`.

## What an addon may ship

Nothing that comes from the game: no database built or generated from the game, no stock assets. A career type's database is built from the player's own game files and the addon's `db` records. An addon carries only data you wrote, such as line-ups, stats, strings and calendar changes, and art that is yours or licensed, with credit. Never copy the game's team logos into an addon.
