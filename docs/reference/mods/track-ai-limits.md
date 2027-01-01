---
title: AI and track limits on a new layout
description: Why AI cars crash, queue or get penalties on a new F1 25 layout, and what corner lines, pace tables and track limits need, compared with the game's own tracks.
---

# AI and track limits on a new layout

When you build a new layout on another track, its AI data and track limits still describe the old road. This page lists what goes wrong then, and what to change before the first race with a full grid.

::: warning How sure this is
- **Seen in game**: the fault or the fix was seen in a session. The text says on how many tracks.
- **Measured in files**: read from the game's own tracks or from the faulty track. No session has confirmed it.
- **Guess**: it fits what was seen, but nothing proves it.

The numbers of the game's own tracks come from the files of 29 tracks. They show what is usual, not what the game allows.
:::

| What you see | Probable cause | Section |
|---|---|---|
| The AI is far too fast into a corner | The corner starts too late in the AI line | [Corner starts](#corner-starts) |
| The AI brakes on a straight | Perhaps the pace table still has the old corners | [Pace table of the old track](#pace-table-of-the-old-track) |
| Yellow flags all the time, penalties for slow driving | The pace table ends before the lap does | [Pace table that is too short](#pace-table-that-is-too-short) |
| Cars squeeze together on a straight | The racing limits are still those of the old corners | [Racing limits](#racing-limits) |
| The field gets stuck in a hairpin | The racing line is too tight | [Hairpins](#hairpins) |
| The field stands after a hairpin, or the lap runs backwards | A long volume right after it | [Long volumes](#long-volumes-after-a-hairpin) |
| AI cars stand at the apex of a hairpin | Crossed sections of the track limits | [Crossed sections](#crossed-sections) |
| A lap is invalid on the outside kerb | Sections that are too long in corners | [Sections in corners](#sections-in-corners) |
| A car retires after its pit stop | The release zone starts too early | [Pit release](#pit-release) |

What the parts are for is in [What's inside a track](/reference/mods/track-contents#lines-and-limits). The rules the build checks are in [Racing line and other binary XML](/reference/mods/tracks#racing-line-and-other-binary-xml).

## The AI line

### Corner starts

- **What you see:** the AI arrives at a corner at almost full speed and crashes, at the same place every time. In one place the cars stopped on the road instead.
- **Why:** the `corner_start_line` stands inside the corner instead of at its beginning. One corner with a radius of 22 m started 28 m too late, and the car came in at 236 km/h instead of about 130.
- **What to do:**
  - Put each corner start on a gate before the road bends. In a left and right combination, take the first bend.
  - Let every tight point lie between a corner start and its corner end.
  - When you move a start, check the brake line too. One that lay 183 m behind the slowest point led to another crash.
- **How it is known:** seen in game at several corners of one track. After the lines were moved, cars got through, and in the end the AI drove a full race lap there. Measured in files: 320 of the 332 corners of the game's own tracks start before the bend, or at most 5 m into it. The bend is counted from a radius of 150 m. The other 12 mostly follow right after another corner.

### Racing limits

- **What you see:** the field bunches up on a straight and cars hit each other.
- **Why:** `left_racing_limit` and `right_racing_limit` are kept per gate. On a new straight they still have the shape of the old corner. On one track they came within 0.1 m of the racing line.
- **What to do:** on straights, move both racing limits out to just inside the white lines. Don't do that everywhere: in corners the limits are narrower on purpose.
- **How it is known:** seen in game on one track. After the limits were opened at 213 gates, the field ran wide on the straight, and lap 1 was clean in the one race driven. A crash in lap 3 remained. Measured in files: on 26 of the game's 29 tracks the racing limits keep about 1 m or more from the racing line. The closest is 0.8 m (`bahrain`).

### Hairpins

- **What you see:** the field gets stuck in a hairpin in lap 1, with cars standing across the road.
- **Why:** the racing line is tighter than a car can turn. On one track its radius was 4.1 m in one hairpin and 9.3 m in another.
- **What to do:** make the hairpin wider, then lay the racing line from the outside over the apex to the outside. Aim for 12 m or more. Measure the line itself, not the middle of the road: a radius of 18 m in the middle left only 5.5 m on the line.
- **How it is known:** the jam was seen in game on one track. With a wider corner, a better line (about 8 and 9 to 10 m) and a limit on the corner speed, lap 1 had no jam. Which of the three helped isn't known, so 12 m is advice, not a limit. Measured in files: the tightest line of the game's own tracks is about 10 m (`monaco`), and the next 17 m (`singapore`).

## Pace tables

Each car's AI archive holds a `VPTimes` resource with the times of a lap. It has two tables, first the lap and then the pit lane. Each table has 1,152 blocks (768 on `portimao`), one for every mix of grip, mass and other values. A block gives the time since the start of the lap every 5 m. To build one, add up 5 m divided by the speed you want at each point. The launcher has no operation for this table, so you need a tool of your own.

### Pace table of the old track

- **What you see:** the AI brakes on a straight, and the cars behind drive into it. A player's car on autopilot has no trouble there.
- **Why:** probably the table still describes the old track at the same distance. On one track it asked for 152 km/h on a straight for 300.
- **What to do:** build new tables from your own racing line whenever the layout changes, for every car package you support.
- **How it is known:** the crashes were seen in game on one track. The cause is a guess from its files. Later builds with new tables got past that place at about 300 km/h, but walls and trees there were changed too. How much the table sets the speed isn't known: on the same track, tables that covered 4.6 km or the whole lap gave the same speed. If the AI is slow everywhere, look at the brake and corner lines first.

### Pace table that is too short

- **What you see:** yellow flags for most of the race, and penalties for blocking by slow driving.
- **Why:** some blocks ended before the lap did. On one track the blocks for the lower grip levels covered 3,160 m of 6,920 m.
- **What to do:** let every block cover the whole lap. The number of points is the lap length divided by 5, plus 1, and the same in every block. Don't shorten single grip levels to save space. On a very long lap, use a wider step in all blocks instead: a track of 25 km ran with 1,050 points per block. Whether so wide a step makes the AI brake worse isn't known.
- **Watch the size:** one track package held the tables of all its cars. When they grew from 239 to 334 MB, the game crashed as the track loaded. That was in October 2026. The core has raised that memory since, see the heap `GAME_DEFAULT` in [Known limits](/reference/known-limits#memory).
- **How it is known:** seen in game on one track, before and after: 34 penalties fell to 3, and the constant yellow was gone. Measured in files: in one car's archive on each of the 29 tracks, all blocks of the lap table have the same length, and they cover the lap to within 5 m. On `portimao` they are 62 m longer.

An `ERSBoost` table from another track can even crash the game, see [What crashes the game](/reference/crash-causes#tracks).

## Track limits

### Long volumes after a hairpin

- **What you see:** the field stops behind a hairpin. The distance around the lap jumps back while the cars drive forwards.
- **Why:** a single volume of the track limits, 159 to 178 m long, began right after the hairpin. Why that matters isn't known.
- **What to do:** cut the volumes after a tight corner into pieces of 20 m or less yourself. The game also cuts volumes over 100 m, but that didn't help here.
- **How it is known:** seen in game on one track, with only this change: the field got through. Length alone isn't the cause, as the game's own tracks have volumes of up to 287 m (`texas`). But measured in files, those lie on straights. Every volume over 150 m follows one that turns by 6 degrees or less. Right after a volume that turns by more than 45 degrees, the longest has 51 m. On the faulty track it was 72 degrees.

### Crossed sections

- **What you see:** AI cars stand at the apex of a hairpin. The game's log is full of corrections to the speed of cars.
- **Why:** the cross lines of the volumes meet in a tight hairpin, because they all fan out around its inner side.
- **What to do:** look at the line from `point1` to `point4` of each gate. No two neighbours should cross. Shorten them on the inner side, or turn them until they don't.
- **How it is known:** seen in game on one track. After 14 crossed volumes were put right, no car stood at the apex. The corrections fell from 40 in four laps to 3 and 5 in two tests of one lap, but a later build of the track had about 13 per lap again, for a reason that wasn't found. So they aren't a sure sign. Measured in files: only `bahrain` and `spa_francorchamps` have such a crossing, one each.

### Sections in corners

- **What you see:** a lap becomes invalid on the outside kerb, although the car is on the track.
- **Why:** each volume is straight. If all of them have the same length, they cut off the outside of a corner.
- **What to do:** use short volumes in corners and long ones on straights. Then check that the legal edge, `point2` and `point3`, never lies inside the white line.
- **How it is known:** the invalid laps were seen in game on one track. The cause was measured in files: there the legal edge came within 0.1 m of the middle of the road.

### Pit release

- **What you see:** an AI car breaks off its pit stop, drives over the pit wall and retires. It is always the team at the last boxes.
- **Why:** probably `pit_control_release` began before the last pit box.
- **What to do:** let `pit_control_release` and the end of `pit_limiter_on` (the zone's name in the game's own tracks, type `pit_lim_on`) lie at least 15 m behind the last box. Also check that every box lies inside the pit lane's track limits.
- **How it is known:** seen in game on one track. After the zone was moved to about 18 m behind the last box, two AI stops ran to the end. On another track with the right distance, all 22 cars stopped and none retired at the box. The cause isn't certain: on the first track a car failed again later, and there two boxes lay 0.7 to 0.8 m outside the pit lane's volumes. Measured in files: only 10 of the 29 tracks have this zone. It begins 14.5 to 173 m behind the last box.

## See also

- [What's inside a track](/reference/mods/track-contents) for the lines, zones and layers.
- [Measures of the game's own tracks](/reference/mods/track-measures) for the numbers of the game's tracks, to compare yours with.
- [Track packages](/reference/mods/tracks#limits-the-build-warns-about) for the limits the build warns about.
- [What crashes the game](/reference/crash-causes#tracks) for corners without a brake line.
- [Add a track](/make/track) for the whole way from the files to the game.
