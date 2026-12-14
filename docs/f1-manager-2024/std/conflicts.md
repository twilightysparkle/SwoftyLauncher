---
title: Conflicts
description: When two records want one target, such as two tracks in one slot or two replacements for the timing tower, one rule picks the winner - the player's pick, then priority, then load order - and the launcher shows every conflict.
---

# Conflicts

Some registries have one target: one [`track`](/f1-manager-2024/registries/track) per slot, one replacement or overlay per [stock element](/f1-manager-2024/registries/ui-element), one [`string`](/f1-manager-2024/registries/string), [`image`](/f1-manager-2024/registries/image) or [`font`](/f1-manager-2024/registries/font) per key. When two addons that are on want the same target, one rule picks the record that applies:

1. The player's pick in the launcher, when they made one.
2. Else the higher `priority`.
3. Else the later one in load order, lower in the Library.

```json
{
  "registry": "ui.element",
  "key": "race.timing_tower",
  "priority": 10,
  "data": { "mode": "replace", "component": "TimingTower" }
}
```

`priority` is a field of the record, next to `registry` and `key`: a whole number, `0` unless given. A layer has none.

Every conflict is a warning in the build summary, with the addons that claim the target in load order and why the winner has it:

```text
ui.element race.timing_tower is claimed by someone.tower and yourname.broadcast-tower; yourname.broadcast-tower has it as its priority is the highest
track new 60 is claimed by yourname.bahrain-reverse and someone.portimao; someone.portimao has it as it loads later
string TRACK_NAME_16 is claimed by yourname.bahrain-reverse and someone.portimao; yourname.bahrain-reverse has it as the player picked it
```

In the Library, the addon that loses says so on its row, with the target in words, and its panel's **Conflicts** has the line with **Use this one**. Hovering a line shows the registry and the key:

```text
Its fastest lap banner is replaced by Hello Weekend's                       Use this one
```

Two tracks at one id warn on both addons, since only one of the tracks is in the game:

```text
Not in the game: Portimão takes the New 60 track slot too. Turn one of them off           Use this one
Bahrain Reverse takes the New 60 track slot too and is not in the game. Turn one of them off
```

**Use this one** picks it, and the next build gives it the target. The picked addon's panel then says:

```text
Its fastest lap banner is used because you picked it                         Undo pick
```

**Undo pick** takes the pick back. The launcher keeps the player's picks in `picks.json`. A pick holds while the picked addon still claims the target.

Two records with one key in one addon and one registry are no conflict: the second is left out.

<!-- TODO(docs): the warning text is from the build lane's build/records.rs (cdd295669); the conflict UI and picks from the launch lane's efefc4c08 ("show f1 manager 2024 addon conflicts and keep the player's pick"). The Library lines and buttons are the polish lane's 061519a73 (element titles from ad8aafb13), the track slot lines track's 57388ef2b, now game_addons.rs conflict_lines, shown on the row and in the panel's Conflicts by the library lane. Not in a screenshot or a box run yet. -->

Registries with no single target never conflict: any number of addons hide the same element or add `db` records. Two `db` records that change the same value both run, in load order, and the later value stays.
