---
title: Seasons
description: A season addon adds a way to start an F1 Manager 2024 career, such as the 2021 season. New Career then opens a season picker, and the stock career stays the first card.
---

# Seasons

A season addon adds a **career type**: a way to start a career, such as a past season with its own teams, line-ups, cars and calendar. The stock career, its database and its saves stay as the game ships them. Season addons are in Discover; see [Playing with the launcher](/f1-manager-2024/guide/playing) for turning addons on.

## Start a season

1. Turn a season addon on in the **Library** and press **Play**.
2. At the main menu, choose **New Career**. The game opens **Choose the season your career starts in** instead of the stock screen.
3. Pick a card and press **Continue**. The first card is the stock career: **The stock career, exactly as the game ships it.** Every other card is a season with its year, tagline, description and up to four facts.
4. Pick your team. The step says **Choose your team** and shows the season's teams with their drivers. A season without its own team list says **Choose your team in the game**, and the game's own team step follows.
5. The game's **Building your season** screen builds the career's database, then the career starts with the game's own settings screen.

If the build fails, the screen says **Could not build your 2021 season** with the reason and **Back to the menu**. When the career database fails its check, the reason names your own database mods to move out of the Paks folders, or asks you to send logs.

With no season addon on, **New Career** is the game's own.

### Some seasons need a second start

Some seasons, such as SWOFTY 2026, have cars that load only for their own careers. The game loads cars only when it starts, and **Play** picks them from your newest career save. So the first time you make a career in one of these seasons, it has the stock cars until you save, close the game and press **Play** again. The game says so as the career is made, and the **Library** repeats it while the game runs.

When a season addon is on and none of your careers is in it, **Play** says so once.

## Your own mods

Mods you put in the game's `Content/Paks` or `Saved/Paks` folders by hand can replace the files a season builds on, which can make the game crash, and in a room the other players don't see them. With a season addon on, **Play** and a room's start show a warning that names their folders, once each time you open the launcher and again if the folders change. The launcher leaves the files as they are and starts the game; move them out of the Paks folders before you play a season. `LogicMods` folders and files that aren't `.pak`, `.utoc` or `.ucas` get no warning.

## Your seasons later

A career remembers its type. **Load Career** and **Continue** open it with its season's database, whether or not you press **Play** with other addons on.

- The [DB Editor](/f1-manager-2024/guide/db-editor) shows each save's type under its date, such as `2021 Season · SWOFTY 2021`; a stock career says `F1 Manager 2024`. `swofty --game f1_manager_24 career list` prints it too, as the type's name and its addon id.
- The **Library** warns when a save needs a season addon that is off or not installed: `Your 2021 Season career in save3 needs SWOFTY 2021.` **Turn it on** switches an installed one on. With several seasons affected it is one line, `3 seasons have careers but are turned off`, and **Show list** opens each one. In the vanilla profile it only says `Your careers from 3 seasons need another profile.`, or that a season isn't installed. **Dismiss** hides it until a save needs another season, or a season you dismissed is uninstalled, or is turned on and then affected again.
- **Play** asks first when a save needs a season that is off or not installed: the game loads that career as a stock one. **Play anyway** starts the game, and Play doesn't ask again in that profile until another season is affected, or one you turned off is uninstalled. Dismissing the Library's line doesn't answer this question. In the vanilla profile, saves that also need add-on tracks are covered by the same single question, which comes back when another save needs them.
- A season addon's page in the **Library** lists its career types and how many saves each has.
- A season can have its own team colours and car looks, which apply only while a career of that type is active.

To make a season, see the [`career` registry](/f1-manager-2024/registries/career), [`colour`](/f1-manager-2024/registries/colour) and [`car.look`](/f1-manager-2024/registries/car-look).

<!-- TODO(docs): from games/f1_manager_24/core/lib/picker.js and the Library/DB Editor career type strings (8276a419d). The published SWOFTY 2020 to 2023 season addons are not named: they are not in Discover yet. Add them with their listings once they are. -->

## Create a Team

A `career` record with `"custom_team": true` is also offered when the player starts a Create a Team career: the picker also opens from Create a Team, and the season then goes to every team except the one the player makes.

The launcher takes a career for a Create a Team career when its player is on team 32 with the custom team switch on. The player's team keeps its team 32 rows, its livery and logo, its staff contracts, its headquarters, its car loadout and its board, and the season is applied to the other teams. The custom team is the eleventh team on the grid.

The 2026 season gives team 32 to Cadillac. A Create a Team career has no Cadillac: the season's rows for team 32 are dropped, and the two Cadillac drivers are left free to sign. Moving Cadillac to another id was not chosen, because the game keys the custom team, its car and its create-a-team screens on 32, and a season that moved Cadillac would break every other career of that season.

A driver the season puts on another team who is under contract with the custom team stays with the custom team, and the seat they leave goes to the best free driver of the last season's standings. The launcher says so in the shift's notes.

The Create a Team screens build their driver list from the game's stock 2024 database, so a player can pick a driver who cannot race in the chosen season: one under 18 on 1 January of the season, one without a super licence, one retired or missing from the season, or the driver the game generates for an empty seat of the custom team. After the shift, every race seat of the custom team that holds such a driver goes to another driver of the season. A pick who can race keeps the seat, and the seat the season gives them elsewhere gets the usual refill. The driver who loses the seat becomes a free agent and leaves the standings, and the game's generated drivers are never chosen as a replacement. A seat is filled with the best of, in this order: a free super-licensed driver, a reserve (the seat's own team first), a free driver without a super licence, a Formula 2 or 3 driver; each is at least 18 on 1 January, and whoever lacks a super licence is given one. A seat of another team that none of these can fill goes to any free driver. A custom team seat that none can fill keeps its pick, so the season start does not stop. The shift's notes list one line per swap, `custom_team: seat N: <pick> can't race in <year> (<reason>), <driver> takes it`.

Every driver in a race seat gets a row in the season's championship standings, as the game reads that row for each car when a race starts and crashes without it. Pressing Play adds the missing rows to a Create a Team save made before this.

Each race seat's driver is paired with the race engineer of that seat, the custom team's included, as the game shows the engineer seat as vacant for a driver without a pair. A Create a Team save made before this is checked at every Play until a seat has been paired, and not again after that; a pair inside a team is left as it is.

The game starts every car with as many engines, ERS and gearboxes as its 2024 limits allow. For a season with a lower limit (three engines in 2018 to 2022) the start removes the unused spares above it, so no car is over its allocation; A career started before this is checked at every Play until a spare has been removed, and not again after that: a 2017 career started before this is trimmed when it reaches 2018, unused spares only. A career started since is done at its start and isn't checked again, so a limit a later season change lowers is not covered for it. A car whose parts were added to or removed in play is left as it is.

The custom team's car is the stock My Team car. A set of paks that replaces the My Team car with a season's own team car (the 2026 Cadillac) lists `"custom_team": "off"` beside its `career` in `paks`, and the same set is then left out of a Create a Team career. A set that is for a Create a Team career only lists `"custom_team": "on"`. The key takes only `on` or `off`.

The season's own line-up takes every race seat on the ten teams. A driver the Create a Team screens moved into a seat the season gives to another driver becomes a free agent.
