# F1 Manager 2024 addon with native code

A starting point for an F1 Manager 2024 addon with a plugin of its own: a DLL that runs in the game on Swofty Std native.
It follows the race leader, hooks one of the engine's functions, and answers a call from the addon's page. Copy this
directory, rename it, and change `id` in `swofty.json`, the folder under `ui/swofty/addons/`, `entry` and the name in
`main.js` to the new id.

## Contents

| Path | What it is |
|---|---|
| `swofty.json` | The manifest. `operations.native` names the plugin's DLL |
| `src/plugin.cpp` | The plugin |
| `build.sh` | Builds `native/pit_wall.dll` with zig |
| `registry/records.json` | The `log_leader` option, which the plugin reads |
| `ui/swofty/addons/example.pit-wall/main.js` | The page: asks the plugin who leads as a session starts |

## Build

```sh
./build.sh
```

It needs [zig](https://ziglang.org), or Nix to get it. Outside the Swofty Launcher repository, copy
`packages/sdk/include` to `include/` here or set `SWOFTY_SDK_INCLUDE` to it. Visual Studio builds the same source: a
64-bit DLL, `/std:c++latest`, with that folder as an include path.

## Install

```sh
swofty --game f1_manager_24 addons install .
swofty --game f1_manager_24 addons enable example.pit-wall
```

Press Play. The plugin's lines are in `native.log`, under the addon's id. The page's are on the Log page of the SWOFTY menu.

The guide is `docs/f1-manager-2024/std/plugins.md` in the Swofty Launcher repository.

## Licence

This template is under the MIT licence, see [LICENSE](LICENSE), so addons built from it can use any licence.
