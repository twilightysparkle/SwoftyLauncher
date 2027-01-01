---
title: Packaging and publishing
description: Build an addon without touching the game, test it in game, read the logs, package it as a .swoftyaddon and publish a release.
---

# Packaging and publishing

A finished addon is built and tested in a profile, then zipped as a `.swoftyaddon` file and attached to a release. The steps are the same for data addons and code addons:

```sh
# 1. build: checks every operation, the game folder is untouched
swofty addons install ./my-addon
swofty addons enable yourname.my-addon
swofty build

# 2. test in game
swofty run --apply

# 3. read the logs
swofty logs

# 4. package: swofty.json at the zip root
cd my-addon
zip -r ../yourname.my-addon.swoftyaddon .

# 5. publish: attach yourname.my-addon.swoftyaddon to a release
```

## 1. Build {#build}

Install the addon folder, enable it in a modded profile, then build the profile. The build checks every operation without touching the game folder:

```sh
swofty addons install ./my-addon
swofty addons enable yourname.my-addon
swofty build
```

```text
profile default: swofty.core -> … -> yourname.my-addon
warning: …
overlay 2ce84ff2c20476d4: $DATA/cache/overlay/default/2ce84ff2c20476d4
  replace game_package/gamedatabases/gamedatabases.2025.bin
```

`swofty build` applies the profile's operations and writes the result to `$DATA/cache/overlay/<profile>/<buildhash>/`. That folder holds `plan.json`, listing the game files the build replaces and adds with their sources, and the session's `swofty/settings.json`.

Read every line of output before you launch. It prints every `warn` message, each owned unlock row, skipped operations and each conflict. A conflict means a later addon replaced a target that an earlier addon wrote. Fix the warnings, then build again. See [`swofty build`](/reference/cli#swofty-build).

Installing the folder again replaces the copy in `$DATA/addons/<id>/`, so reinstall after each change.

## 2. Test in game {#test-in-game}

```sh
swofty run --apply
```

`swofty run --apply` installs your profile, starts the game and follows the logs. When the game exits, the game folder returns to its stock files. If the game crashes, run `swofty restore` to put them back.

1. Test with only your addon enabled.
2. Test with the addons and mods players combine it with.
3. Try every value of each setting. Changing a `db` setting rebuilds the profile, so build and relaunch after changing one.

## 3. Read the logs {#logs}

- **`<game>/swofty/loader.log`**: the in-game loader, your engine plugin's `swofty::log` lines, the runtime asset steps (`[assets]`) and the game's own warnings.
- **`$DATA/sessions/<id>/`**: one folder per session. `swofty logs` prints the latest summary.
- **`$DATA/cache/addons/<id>/helper.log`**: your launcher plugin's stderr.

An engine plugin that loads and initialises writes these lines to `loader.log`:

```text
addon my_plugin.dll: loading …\swofty\addons\yourname.my-addon\native\my_plugin.dll
addon my_plugin.dll: loaded at 00006fffea3e0000, calling SwoftyAddonInit (API v8)
addon my_plugin.dll: SwoftyAddonInit returned 1 (ok)
```

## 4. Package it {#package-it}

A `.swoftyaddon` is a zip of your addon folder's contents. Change into the folder before zipping it, so `swofty.json` sits at the zip root:

```sh
cd my-addon
zip -r ../yourname.my-addon.swoftyaddon .
```

A `.swoftyaddon` whose only entry is one folder holding `swofty.json` installs too.

For an addon with a large `.erp`, such as a track, store that file without compressing it again:

```sh
zip -r -n .erp ../yourname.my-addon.swoftyaddon .
```

An update then downloads only the parts of a stored `.erp` that changed. A compressed one is downloaded whole each time. Archives of 4 MB and more are updated this way.

Players drop the file on the launcher, or install and enable it from the command line:

```sh
swofty addons install yourname.my-addon.swoftyaddon
swofty addons enable yourname.my-addon
```

`swofty addons install` also takes a plain `.zip`, or the folder itself. A `.swoftymod` file from an earlier version installs too. A `.zip` that holds more than one addon installs from the launcher only:

```text
swofty: my-addons.zip holds 3 addons; drop it on the launcher to install them all
```

Before you zip:

1. Set `id`, `name`, `version`, `author` and `description` in [`swofty.json`](./manifest). If your source code is public, set `repository` too, so players can find it.
2. Set `compat.game_builds` and `compat.seasons` to the builds and seasons your addon was made for. Set `compat.platforms` to `["steam"]`, `["ea"]` or both for the game copies you tested on; [Discover](/using/addon-browser) shows **Not tested** without it.
3. Remove every file that none of your operations name. Leave out build folders such as `target/`.
4. Ship your compiled binaries: the engine plugin DLL and one launcher plugin binary per OS in `launcher.program`.
5. Include a README crediting each author whose files you ship, and get their permission to redistribute those files. Never include the game's own archives, database or executable.

## 5. Publish {#publish}

1. Bump `version` in `swofty.json` for each release.
2. Tell players which game build and season you tested on, and check that `compat.game_builds` and `compat.seasons` match.
3. Credit every author whose files you include.
4. Attach the `.swoftyaddon` to your release.

To list the addon in [Discover](/using/addon-browser), publish the addons it [requires](./manifest#requires-conflicts-load-after) there first.

### On the Publish page

Creators with the [Addon Creator role](/using/addon-browser#publish-your-own) publish on the [Publish page](/publish/):

- **Id:** a new addon's id starts with one of your namespaces ([`id`](./manifest#identity)). The site lists them above the upload box. The preview refuses any other id before the upload, with your namespaces and a suggested id.
- **Confirmation:** a required checkbox confirms that everything in the addon is your own work. **Publish** turns on once it's ticked.
- **Changelog:** [Markdown](#markdown), shown when the launcher offers the version. You can't edit it once the version is approved, so put a correction in the next version's changelog.
- **Description:** [Markdown](#markdown), and the preview shows it as the launcher does. Images don't show there; add pictures to the gallery instead.
- **Gallery:** pictures, videos and YouTube, Vimeo or Streamable links, shown on the addon's page in the launcher. See [Gallery](/using/addon-browser#gallery).
- **Review:** the version shows **Pending review**, and Swofty sends a Discord message when it's reviewed.
- **Yank:** **Stop offering this version to players** yanks a version, and **Unyank** undoes it. It's the only action on a version. Players who have a yanked version installed see it as [withdrawn](/using/addons#withdrawn) on the Addons page.

### Co-publishing {#co-publishing}

An addon has 1 to 4 publishers with the same rights, so any of them can publish its next version. Invite people under **Publishers** on the addon's page on the [Publish page](/publish/); they join when they accept, which needs the Addon Creator role. The addon's id stays in its namespace whoever publishes it. See [Publish with others](/using/addon-browser#co-publishing).

### Publisher accounts {#publisher-accounts}

A publisher account is a publisher of its own, such as a studio or a team, with its own name, picture, bio, links and addons. Downloads and stars on its addons count for the publisher account, not for its members.

- **Create:** on the [Publish page](/publish/), open **Publishing as** and choose **Create a publisher**.
- **Publish as it:** choose it under **Publishing as** before you upload. The upload step names the profile that publishes. Mod packs stay with you, so they're hidden while you act as a publisher account.
- **Members:** any member invites others under **Members**, and they need the Addon Creator role. Every member can do for its addons what a publisher can. Only the owner removes members, and anyone can leave.
- **With others:** an addon can be published by a publisher account and people together. Add or invite either under **Publishers** on the addon's page. Downloads and stars count in full for each publisher listed.

### Markdown {#markdown}

Descriptions and changelogs show headings, paragraphs, bullet and numbered lists, quotes, code blocks, rules, tables, columns, bold, italics, inline code and links. HTML and pictures inside the text are left out. Links open when they start with `https://`, `mailto:` or `/`; other links show as plain text.

**Tables** are pipe tables. The line under the header sets each column's alignment: `---` or `:---` left, `:---:` centred and `---:` right. Cells take bold, italics, inline code and links, and `\|` writes a `|` inside a cell.

```md
| Car | Team | Year |
| :--- | :---: | ---: |
| **FW35** | Williams | 2013 |
| `F138` | Ferrari \| Scuderia | 2013 |
```

- A row with fewer cells than the header gets empty cells, and cells past the header's count are left out.
- A table ends at a blank line, or at a heading, list, quote, code block, rule or `:::` line.
- A table is at most 32 columns. A table wider than the page scrolls sideways.
- Without the alignment line, each row shows as one line of text with ` · ` between its cells.

**Columns** put blocks side by side. Wrap the columns in `::: columns`, start each one with `::: column`, and close each with `:::`:

```md
::: columns
::: column
### Install
1. Turn the addon on.
2. Press **Play**.
:::
::: column
### Works with
| Season | Game build |
| --- | --- |
| 2025 | 1.18 |
:::
:::
```

- A `:::` line closes the innermost `::: columns`, `::: column` or other `:::` block.
- Columns share the width equally. Below 220 pixels per column, the last columns move onto a new line.
- Text inside `::: columns` and outside a `::: column` is a column of its own.
- A `::: columns` block with one column shows its content without columns. A `::: columns` inside a column doesn't start new columns.
- `:::: {.columns}` and `::: {.column}` work too.

Launchers before 1.9.82 show each table row as one line of text with ` · ` between its cells, and show columns one after another.

## Reference

- [Addon manifest](./manifest): every `swofty.json` field, including `compat`.
- [Command line](/reference/cli): `swofty build`, `swofty run`, `swofty logs`, `swofty restore` and `swofty addons`.
- [Logging](/reference/std/logging): writing to `swofty/loader.log` from an engine plugin.
- [`.serps` packages](/reference/mods/serps): sharing whole game files as a mod instead.
