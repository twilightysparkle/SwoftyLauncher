---
title: Custom tracks
description: Custom tracks in F1 Manager 2024 take an id of their own and race next to the stock tracks. Discover lists 14, from Autopolis to Saudi Arabia Reverse.
---

# Custom tracks

A custom track takes an id of its own, past the game's 26 tracks. Stock tracks are never replaced. Turn its addon on in the **Library** and press **Play**: the track's level, race data, database row, name and minimap go into the build. The **Tracks** page of the in-game [**SWOFTY** menu](/f1-manager-2024/guide/playing#the-swofty-menu) lists every custom track with its addon, its minimap, its country, its id, and its laps and length when the addon gives them:

```text
Bahrain Reverse  ·  new track, id 43  ·  57 laps  ·  5.412 km
```

<!-- TODO(docs): from the uicore lane's core.js applyTrackRecords (place) and lib/menu.js TracksPage (70fd78049). A shot of the Tracks tab waits for uicore's full-frame shots of the page (not proof/uicore/run7/*.png). -->

## Tracks in Discover {#tracks-in-the-addon-browser}

Each is an addon in **Discover** under **F1 Manager 2024**, credited to its creator as on its listing. The id is the track's own.

```text
31  Autopolis              Sviter
32  Sokol                  Sviter
33  Buddh (Delhi)          Pajko
34  Hanoi                  Pajko
35  Hockenheim             Pajko
36  Jerez                  Pajko
37  Yeongam (Korea)        Pajko
38  Nürburgring            Pajko
39  Sepang                 Pajko
40  Fuji Speedway          [FEL] Dromodf
41  Adelaide               MatAsr34
42  Anderstorp             MatAsr34
43  Bahrain Reverse        Twilight Sparkle
44  Saudi Arabia Reverse   Twilight Sparkle
```

The ports are the creators' F1 25 tracks, brought to F1 Manager 2024 by Swofty Launcher with their permission, with the scenery of their own, raced by day. **Bahrain Reverse** and **Saudi Arabia Reverse** are Bahrain and Jeddah driven the other way, on the stock scenery.

![The Circuits page in a new career: Bahrain Reverse Grand Prix, 57 laps, 5.412 km](/screenshots/f1-manager-2024/track-bahrain-reverse-circuit.png)

![A race at Bahrain Reverse, lap 1 of 57](/screenshots/f1-manager-2024/track-bahrain-reverse-race.png)

<!-- TODO(docs): screenshots from proof/track/07 and 14 (new career, 2026-12-13 00:01, run 20261212-115811-track), when Bahrain Reverse still took the Sochi slot; the circuit shot's Grand Prix name and laps are the same at id 43. The calendar panel in that run still said "Russian Grand Prix 2024". Retake once a shot at an id of its own exists. -->

## Importing a track pack

A zip, rar or folder from the community that holds a circuit's pak files (Hockenheim, Sepang, Istanbul) can be dropped on the **Library** like any [pak mod](/f1-manager-2024/addons/paks#importing-pak-mods). It becomes a custom track with an id of its own, whatever id its maker used, so it races beside the other custom tracks and works in the [DB Editor](/f1-manager-2024/guide/db-editor) **Calendar** and **Swap tracks**. See [Importing track packs](/f1-manager-2024/addons/paks#importing-track-packs).

## Ids

A track's id is its own. The ids above are taken; a track addon can use 27 or 29 to 127. A career keeps its races by the id, so an addon keeps its id in every version.

Two track addons with one id are a [conflict](/f1-manager-2024/std/conflicts), and only one of the tracks is in the game: the one you pick in the launcher, else the one its author gave the higher priority, else the one lower in the Library. After **Play**, the **Library** shows a warning on both addons. The one left out says:

```text
Not in the game: Track A takes the New 60 track slot too. Turn one of them off      Use this one
```

The one in the game says:

```text
Track B takes the New 60 track slot too and is not in the game. Turn one of them off
```

**Use this one** gives the id to that addon at the next **Play**. Turn one of the two off to race both in turn. The build log names it too:

```text
yourname.track-a: registry/track.json: track a is left out: yourname.track-a and yourname.track-b both take the track id 60; turn one of them off
```

<!-- TODO(docs): the conflict is build/records.rs (a track's target is "new <id>") and tracks/mod.rs (the left-out line); the Library lines are game_addons.rs conflict_thing, which reads the target as "New 31". Not run on the box with two tracks on one id. The two addons in the examples are made up. -->

A track addon that still takes a stock track's slot, such as `sochi`, `paul_ricard` or `imola`, is left out at **Play** with `this track needs an update: it takes the game's own sochi slot, and a track only adds a track of its own id now`, and the **Library** shows it as **Not ready**. Its author has to update it.

A track mod you put in `Content/Paks/` yourself, such as a pak that replaces Bahrain, takes the stock track's place as before. The launcher leaves it alone and names it in the log at **Play**.

A track mod you put there that brings its own copy of the game's track tables, such as a TrackHub pak (`TrackHub31_99999_P`), keeps working beside the launcher's tracks. The launcher builds its tables on top of that copy, so the mod's track stays in them, and puts them above it in the mount order. The build log at **Play** says so:

```text
race data: built on top of ~Istanbul31/TrackHub31_99999_P.pak (mount order 10000003), which holds the game's track tables; zzzz_swofty_racedata_100000_P outranks it
```

When the launcher can't read that copy, or can't go above it, **Play** warns instead: `<pak> replaces the game's track tables above the launcher's, so new tracks won't load; take it out of the Paks folder or drop it on the Library to import it as a track`.

## Game versions

A track at an id of its own needs Swofty Std native's `track.slots` on your copy of the game, and the game build has to have it. The Steam build (1.11.0) and the Epic builds (1.10.0 and 1.11.0) have it. On a game build Swofty Std native doesn't know, the tracks stay out. When a copy can't take them, **Play** isn't refused and doesn't warn: the build leaves the tracks out and writes one log line:

```text
tracks left out, not available on this game build: Jerez (pajko.f1m-jerez, id 36): <why>
```

See [Native capabilities](/f1-manager-2024/std/native).

<!-- TODO(docs): own_ids_off is native.rs (reasons: native not installed, an exe the loader doesn't know, track.slots not available on the build, the community multiplayer mod) and tracks/mod.rs apply (one line), 212335f28 and 4332d5483. The Steam and Epic rows are bindings notes (steam-1.11.0 all capabilities; both Epic builds game, career.looks, track.slots and track.ai_base only). -->

## Racing a custom track

A custom track is in the game but not in a career's calendar. To race it, open the career in the [DB Editor](/f1-manager-2024/guide/db-editor), go to **Calendar**, and either [**Add a round**](/f1-manager-2024/guide/db-editor#add-a-round) for it or use [**Swap tracks**](/f1-manager-2024/guide/db-editor#swap-tracks): pick a round that hasn't run, then **Put in** the track to replace that round without adding one. The round keeps its date and weekend type and takes the track's weather. A custom track is also in the track picker of **Create a Season**.

Keep the track addon on while a career races its track. The game has no track of its own at that id without the addon, so a career that still has a race there, this season or next, would crash at that weekend. If you turn the addon off, the launcher warns you. When you press **Play** with such a career in your saves, it names the career and the round and asks you to turn the addon back on or play anyway. For a round that hasn't started, it can also put a stock track back on it, such as **Put Bahrain back in round 1**: that changes only that round of the save, which is backed up first. Your other careers play as usual.

A career that raced a track from an older version of an addon, at a stock slot such as Sochi or Paul Ricard, moves to the addon's own id when **Play** starts.

<!-- TODO(docs): the career moves are 7e995df97 (career_risk.rs, games.rs, move to the addon's own ids when Play starts), 22e6b1497, 5bc7381a1; the Play question is tracks::careers plus career_risk.rs; neither is run on the box yet by this lane. Put in is the calendar's cd482ad41 (save_editor/swap.rs). -->

With the addon off, the id is empty again. A career with the track on its calendar then has a race with no level: turn the addon back on before you play that career.

To make a track addon, see the [`track` registry](/f1-manager-2024/registries/track).
