"""Checks a track port's addon folder before it ships: python tools/f1m-ue/check_port.py <addon dir>...

Reads the folder's registry/track.json, its race line file and its cameras file (coordinates are the level's frame,
centimetres) and prints one line per problem; the exit code is 1 when any is an error, 0 otherwise.

- error: the record has scenery of its own (levels.add) and no cameras file, so the TV cameras stay where the base
  track's are and the broadcast looks at nothing;
- error: a cameras file whose shots stand far from the lap or, bar the pit shots, look away from it;
- warning: a pit lane that runs across a loop of the lap, which makes the pit lane mapping jump along the lap
  (generate.rs spreads the jump out, so the pit lane still wants a look in game).
"""

import bisect
import json
import math
import os
import sys

SHOT_REACH = 60000.0
LOOK_REACH = 3000.0
SHORTCUT = 3000.0
WINDOW_AHEAD = 40000.0
WINDOW_BEHIND = 10000.0
STEP = 50.0


def cumulative(points, closed):
    out = [0.0]
    ring = points + ([points[0]] if closed else [])
    for a, b in zip(ring, ring[1:]):
        out.append(out[-1] + math.dist(a[:2], b[:2]))
    return out


def at(points, cum, s, closed):
    if closed:
        s %= cum[-1]
    s = max(0.0, min(cum[-1], s))
    i = min(bisect.bisect_right(cum, s) - 1, len(points) - (1 if closed else 2))
    a, b = points[i], points[(i + 1) % len(points)]
    t = (s - cum[i]) / ((cum[i + 1] - cum[i]) or 1.0)
    return (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t)


def distance_to_lap(lap, p):
    best = math.inf
    for a, b in zip(lap, lap[1:] + lap[:1]):
        dx, dy = b[0] - a[0], b[1] - a[1]
        n = dx * dx + dy * dy
        t = 0.0 if n == 0 else max(0.0, min(1.0, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / n))
        best = min(best, math.hypot(p[0] - a[0] - t * dx, p[1] - a[1] - t * dy))
    return best


def mapping_jumps(lap, pit):
    """The lap arcs, in centimetres from the first lap point, of the lap point beside each metre of the pit lane, found
    the way generate.rs's pit_point looks (around the entry before) and where they jump more than SHORTCUT."""
    lap_cum, pit_cum = cumulative(lap, True), cumulative(pit, False)
    length = lap_cum[-1]
    near = None
    arcs = []
    for metre in range(int(pit_cum[-1] // 100) + 1):
        q = at(pit, pit_cum, metre * 100.0, False)
        if near is None:
            candidates = (x * STEP for x in range(int(length / STEP)))
        else:
            span = WINDOW_AHEAD + WINDOW_BEHIND
            candidates = (near - WINDOW_BEHIND + x * STEP for x in range(int(span / STEP)))
        best = min(candidates, key=lambda s: math.dist(at(lap, lap_cum, s, True), q))
        near = best % length
        arcs.append(near)
    jumps = []
    for i in range(1, len(arcs)):
        step = (arcs[i] - arcs[i - 1]) % length
        jump = min(step, length - step)
        if jump > SHORTCUT:
            jumps.append((i, jump / 100.0))
    return jumps


def check(folder):
    name = os.path.basename(os.path.normpath(folder))
    with open(os.path.join(folder, 'registry', 'track.json')) as f:
        records = json.load(f)['records']
    errors, warnings = [], []
    for record in records:
        if record.get('registry') != 'track':
            continue
        data = record['data']
        if 'layout' not in data:
            continue
        with open(os.path.join(folder, data['layout'])) as f:
            line = json.load(f)
        lap = [p[:2] for p in line['lap']]
        scenery = bool((data.get('levels') or {}).get('add'))
        if data.get('cameras') is None:
            if scenery:
                errors.append(f"{name}: {record['key']} has scenery of its own and no cameras file")
        else:
            with open(os.path.join(folder, data['cameras'])) as f:
                cams = json.load(f)
            for group in ('main', 'optional', 'statics', 'pit'):
                for shot in cams.get(group, []):
                    where = distance_to_lap(lap, shot['at'][:2])
                    if where > SHOT_REACH:
                        errors.append(f"{name}: {group} shot {shot['name']} stands {where / 100:.0f} m from the lap")
                    looks = distance_to_lap(lap, shot['look'][:2])
                    if group != 'pit' and looks > LOOK_REACH:
                        errors.append(f"{name}: {group} shot {shot['name']} looks {looks / 100:.0f} m from the lap")
        if line.get('pit'):
            for metre, step in mapping_jumps(lap, [p[:2] for p in line['pit']]):
                warnings.append(
                    f"{name}: {record['key']}'s pit lane mapping jumps {step:.0f} m along the lap {metre} m into the pit lane"
                )
    return errors, warnings


def main(argv):
    failed = False
    for folder in argv:
        try:
            errors, warnings = check(folder)
        except (OSError, ValueError, KeyError) as error:
            print(f'error: {folder}: {error}')
            failed = True
            continue
        for line in errors:
            print('error:', line)
        for line in warnings:
            print('warning:', line)
        failed = failed or bool(errors)
    return 1 if failed else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
