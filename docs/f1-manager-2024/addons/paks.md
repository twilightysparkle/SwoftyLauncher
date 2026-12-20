---
title: Pak files
description: An addon can ship prebuilt Unreal pak files for F1 Manager 2024 in paks/. The launcher places each pak set in the game's Saved/Paks folder as it is, under a name that keeps the Library's load order.
---

# Pak files

An addon can ship prebuilt Unreal pak files in `paks/`, such as a livery pack cooked in the Unreal editor. The launcher places each set in the game's [`Saved/Paks` folder](/f1-manager-2024/guide/playing#the-files-stay) as it is, renamed to keep the Library's load order.

```text
yourname.livery-pack/
├── swofty.json
└── paks/
    ├── LiveryPack_P.pak
    ├── LiveryPack_P.utoc
    ├── LiveryPack_P.ucas
    └── LiveryPackFonts_P.pak
```

```json [swofty.json]
{
  "id": "yourname.livery-pack",
  "name": "Livery Pack",
  "version": "1.0.0",
  "author": "Your Name",
  "description": "Ten team liveries.",
  "compat": { "game": "f1_manager_24", "std": "^1" }
}
```

With the addon the first pak addon in the Library, **Play** places:

```text
Saved/Paks/
├── zzzz_swofty_P.pak                            the generated set
├── zzzz_swofty_yourname.livery-pack_1_P.pak     paks/LiveryPack_P.*
├── zzzz_swofty_yourname.livery-pack_1_P.utoc
├── zzzz_swofty_yourname.livery-pack_1_P.ucas
└── zzzz_swofty_yourname.livery-pack_2_P.pak     paks/LiveryPackFonts_P.pak
```

- A set is the `.pak`, `.utoc` and `.ucas` files with one name in `paks/`, not in a subfolder.
- The name is `zzzz_swofty_<id>_<rank>_P`. The rank counts up by one for each set along the Library, an addon's sets in the order of their names. A `_` in the id becomes `-`.
- The game works the mount order out from the number between the last two `_` of the name, so the rank is that number on purpose: a later set mounts over an earlier one, the generated set is under all of them and the loader pak is above. An addon lower in the Library wins over one above it, whether either has one set or several.

The game's base files are encrypted and compressed. A mod pak loads unencrypted and uncompressed: cook it with the game's Unreal version, 5.1.1, and pack it without encryption.

## Importing pak mods

Drop pak mods that come without a `swofty.json` onto the **Library** of F1 Manager 2024, or use **Install addon…** then **Import pak files…**. It takes:

- loose `.pak`, `.utoc` and `.ucas` files; the files beside a dropped one with the same name come with it
- a folder, or a zip or rar, holding sets in any subfolder (`~mods`, `LogicMods`)

Each becomes a local addon, `local.<name>`, named for the file, folder or archive, with its sets in `paks/` and an `import.json` that records what was found. It is on, installs at the next **Play**, and turns off or is removed like any pak addon. A folder or archive with sets in several folders (variants to pick one of) makes an addon for each folder.

Before it is installed each set is read:

- A set is a `.pak`, `.utoc` and `.ucas` together. A container with no `.pak` gets an empty one, which the engine mounts it through.
- It is refused when encrypted, when its container is not Unreal 5.1's (TOC versions 3 to 5, container header 1 or 2), when it is compressed with a method the game doesn't have, or when the `.ucas` is cut off. The reason is in the error.
- It is imported with a note when a plain pak holds Unreal packages (the game loads those from containers), when a mount point is not `../../../`, when it came from `LogicMods` (Blueprint mods that need a script loader), or when it has the community multiplayer mod's screens.
- Script mods (UE4SS, Lua, installers) are not imported. A zip of only scripts is refused; scripts beside paks are left out and noted. 7z archives are not read: unpack them first.
- The project folder a container was cooked in (`energyarrows/`, `F1m24/`) doesn't matter: the engine finds packages by name.

Order is the Library's, not the file name's: a leading `!`, `pakchunk0-` or `_P` number does not set the mount order. **Check conflicts** names two pak addons that have the same game file; the one lower in the Library wins. Two sets with one container id are warned about.

## Importing track packs

A pak set that holds a circuit's own level (`Content/Circuits/<Folder>/Lvl_<Name>.umap`) is imported as a **track** addon, `local.track-<folder>`, not a pak addon. Such packs (Hockenheim, Sepang, Istanbul) were made for a loader that adds a track id of their own, and replace shared game data whole to give the circuit that id; the importer keeps the circuit and takes the rest out:

- The circuit gets a **new id** from 64 to 127, highest free first, never one a `track` record of an installed addon takes. The id is kept in `track-ids.json` in the game's folder of the data folder, by the level's package name, so the same circuit imported again, after an update or a removal, has the id it had and careers that raced it keep their races. If an addon takes that id since, the circuit moves to a free one.
- The level and everything below it stay as cooked in `paks/`. The record is `registry/track.json` with `"level"` naming the persistent level, the Hungaroring as `base` (the game's own fallback, so its race data, tyres and AI tables), the circuit's name from its folder, and laps and length when a readme says them (`56 laps, 5.543 km`). Edit the record to change any of it.
- `RaceTrackDataAsset`, `AutogeneratedRaceTrackDataAsset`, `AutogeneratedRaceSimAIDataAsset`, `GlobalCinematicsDataAsset` and `Database/Volta` are left out of the sets at **Play**: the build writes each with an entry for every track. A set that holds only those, such as a hub, is left out whole.
- A pack's UI pak is not kept: its scripts, loader text and config name the pack's own ids. Its `minimap<Name><Variant>.svg` pictures are taken into the addon as the record's `minimap`.
- Sets keep the order of the numbers in their names (`..._1011_P`), as a pack's patches rely on it.
- UE4SS, `dwmapi.dll`, Lua and installers are never imported. Swofty Std native's `track.slots` and `track.ai_base` do what a pack's loader did.
- A level in a folder of the game's own (`Circuits/Miami/Lvl_Miami.umap`) takes that track's place for every career: that pack is imported as a pak addon with a note, not as a track.

Names, flags and banners of the pack's own are not used: add `art` and `translations` to the record.

## Sets chosen by an option

An addon with several sets can mount one of them for the value of a [`choice` option](/f1-manager-2024/registries/option). List the sets in `paks` in `swofty.json`, each with the option values it is for:

```json [swofty.json]
{
  "kind": ["pak"],
  "options": [
    { "id": "intensity", "type": "choice", "values": ["mild", "wild"], "default": "mild" }
  ],
  "paks": [
    { "set": "Race_Mild_P", "when": { "intensity": "mild" } },
    { "set": "Race_Wild_P", "when": { "intensity": "wild" } }
  ]
}
```

- `set` is the name of a set in `paks/` without its extension; `when` maps option ids to values, and every pair must hold for the set to be mounted. A set with no `when` is always mounted.
- With `paks` listed, a set the list leaves out is never mounted. Without it, every set is.
- The launcher refuses a `paks` entry for an option the addon doesn't have, for one that isn't a `choice`, for a value it doesn't list, or for a set missing from `paks/`. It warns when a combination of values mounts no set.
- The player's value is read when the build is made, so a change applies at the next start of the game.
- Where the addon's sets change a game file that a [track](/f1-manager-2024/registries/track) or the [`db`](/f1-manager-2024/registries/db) registry also changes, such as `RaceSim/RaceTrackDataAsset`, the build starts from the mounted set's copy of the file and adds its own changes, so neither is lost.

Prefer records: [`ui.element`](/f1-manager-2024/registries/ui-element) and [`image`](/f1-manager-2024/registries/image) for the interface, [`db`](/f1-manager-2024/registries/db) for data and [`track`](/f1-manager-2024/registries/track) for tracks. Records layer and resolve conflicts by one rule. Two paks that replace one game file clash, and the later one wins.

<!-- TODO(docs): check the mount order claim (later name wins) on the box, and whether the build warns when two pak addons ship the same game path. -->
