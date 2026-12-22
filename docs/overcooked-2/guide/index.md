---
title: Introduction
description: What Swofty Launcher does for Overcooked 2 today. The native Linux build plays with Swofty Core, which loads C# addons, patches the game with Harmony and adds a MODS tab to the main menu.
---

# Swofty Launcher

Swofty Launcher runs [Overcooked 2](https://store.steampowered.com/app/728880/) with **Swofty Core**, a small in-game loader. Swofty Core loads your addons, patches the game with [Harmony](https://github.com/pardeike/Harmony), and adds a **MODS** tab to the main menu. Its **Addons** button lists every addon and its state.

An addon is a .NET 3.5 assembly with a `swofty.json`. It builds against `Swofty.Overcooked2.dll`, the standard library.

```csharp
using Swofty.Overcooked2;

public sealed class HelloKitchen : IAddon
{
    public void Load(AddonContext ctx)
    {
        MainMenu.AddButton("swofty.hello-kitchen.hello", "Hello", () =>
            Dialogs.Message("Hello Kitchen", "Hello from " + ctx.Name + " " + ctx.Version));
    }
}
```

## What works today

- **The native Linux build** from Steam (`Overcooked2.x86_64`). The launcher finds it, Play starts it with Swofty Core, and Stop closes it.
- **The Windows build** (`Overcooked2.exe`), on Windows and under Proton on Linux. Play starts it with Swofty Core the same way: see [Windows](#windows).
- **The Library**: install addons from a zip or a folder, turn them on and off, uninstall them.
- **The Addon Browser** for Overcooked 2. It lists addons once the registry opens to the game.
- **Swofty Core** 0.1.0: the **MODS** tab with the **Addons** dialog, `core.log` and `status.json` for every session.
- **The standard library** 0.1.0: [buttons on the MODS tab](/overcooked-2/std/main-menu), [dialogs](/overcooked-2/std/dialogs), [scene events](/overcooked-2/std/game), [versions and the addon list](/overcooked-2/std/runtime), a [log and a data folder per addon](/overcooked-2/std/addon-context), and [Harmony](/overcooked-2/std/harmony).

F1 25's addons, profiles and data stay as they are. Overcooked 2 keeps its own under `$DATA/games/overcooked_2/`.

## Windows

On Windows, Play copies Doorstop's `winhttp.dll` into the game folder and asks Steam to start the game with Doorstop turned on from its command line, so Steam's overlay works in it. Steam's Windows build is 32-bit, so it gets Doorstop's 32-bit dll. Starting the game from Steam's library stays vanilla, even with the dll left there. The launcher takes the dll out when the game closes, or at its next start if the game or the launcher crashed.

On Linux, Steam starts the game through a launch option the launcher sets once, with your go-ahead: see [the Steam launch option](/overcooked-2/guide/playing#the-steam-launch-option). A game folder with only the Windows build plays under Proton, as Steam starts it. A game in a Steam library keeps Steam's own Proton prefix, so its saves are the ones Steam shows.

Tested in game under Proton on Linux: Swofty Core and the **MODS** tab, addons, a Taco Stand order served, custom levels, the level editor, an addon hot-loaded while the game runs, and the game folder left clean after quitting. A run on a real Windows PC is still to come.

## Get started

1. [Install the launcher](/guide/installation).
2. [Pick Overcooked 2](/overcooked-2/guide/playing) in the game switcher in the top bar, add addons in the Library and press **Play**.
3. To make an addon, start with [Your first addon](/overcooked-2/addons/).
