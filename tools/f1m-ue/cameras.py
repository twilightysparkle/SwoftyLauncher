"""A port's race view cameras for a track record's `cameras`, from port-export's cameras.json and the port's line file.

    cameras.py <cameras.json> <line.json> <out.cameras.json>

cameras.json holds the creator's own F1 25 cameras in glTF space (metres, right handed, +Y up, the space of track.glb
and racing.json); the line file is line.py's output for the same port, in the cooked level's frame (Unreal axes,
centimetres). The output is in the level's frame too, every list in driving order:

- main: the lap cut into stretches, each watched by the race camera nearest it (short stretches go to a neighbour),
  so the base level's broadcast cameras cover the whole lap between them. A progress-based spline camera rides a rail
  while the cars go from its follower's Start point to its End point, and the base's cameras are static, so such a
  camera becomes one view per SPLIT_LENGTH of rail, each at the rail point of its share of the stretch and watching that
  share of the lap (a stretch is judged by where its view looks, not by where the camera stands);
- optional: each main stretch again from the next nearest camera;
- statics: fixed views from cameras close to the lap, each looking at the lap point nearest it;
- pit: the pit lane's stretches, watched by the cameras nearest them;
- start: the shot over the start line; wire: the straight through the start line, for the base's wire camera;
- helicams: helicopter waypoints round the lap, above the highest point of the lap near each.

Race cameras are the creator's replay and progress-based spline cameras, without the intro, hero, safety car, pit
stop and other special shots.
"""

import argparse
import json
import math
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import glb  # noqa: E402

STEP = 1000.0
MIN_STRETCH = 15000.0
MIN_PIT_STRETCH = 6000.0
STATIC_REACH = 8000.0
STATICS = 8
HELICAMS = 9
HELICAM_HEIGHT = 4500.0
HELICAM_REACH = 40000.0
SPLIT_LENGTH = 4000.0
RACE_TEMPLATES = {'ReplayCam', 'ProgressBasedSplineCamera'}
SPECIAL = re.compile(r'hero|donut|safety|(^|_)sc(_|$)|\dsc_|form|flag|init|first|heli|wire|spectator|spec_|intro|'
                     r'outro|scenery|crowd|filler|extra|special|art_?cam|ui_|grid|eye|wet|tree|vista|pit_stop|'
                     r'pitwall|cutscene', re.I)
PIT = re.compile(r'pit|(^|_)p\d', re.I)


def ue(p):
    return [round(v, 1) for v in glb.to_ue(p)]


def resample(points, closed, step=STEP):
    pts = points + ([points[0]] if closed else [])
    out = [list(pts[0])]
    left = step
    for a, b in zip(pts, pts[1:]):
        d = math.dist(a, b)
        at = 0.0
        while d - at >= left:
            at += left
            t = at / d
            out.append([a[k] + (b[k] - a[k]) * t for k in range(3)])
            left = step
        left -= d - at
    if closed and math.dist(out[-1], out[0]) < step / 2:
        out.pop()
    return out


def rail_points(camera, splines):
    spline = (splines or {}).get(camera.get('follows_spline') or '')
    if not spline or len(spline.get('knots', [])) < 2:
        return []
    return [ue(k['position']) for k in spline['knots']]


def along(points, share):
    lengths = [math.dist(a, b) for a, b in zip(points, points[1:])]
    target = share * sum(lengths)
    for a, b, d in zip(points, points[1:], lengths):
        if d == 0.0:
            continue
        if target <= d:
            t = target / d
            return [a[k] + (b[k] - a[k]) * min(t, 1.0) for k in range(3)]
        target -= d
    return list(points[-1])


def stretch(lap, start, end):
    n = len(lap)
    i0, i1 = nearest(lap, start), nearest(lap, end)
    span = (i1 - i0) % n
    return i0, span if 0 < span <= n // 2 else 0


def views(camera, splines, lap):
    name = camera.get('name', '')
    at = ue(camera['position'])
    rail = rail_points(camera, splines)
    follower = (camera.get('components') or {}).get('CameraBehaviour_ProgressBasedSplineFollower') or {}
    if not rail or not follower.get('Start point') or not follower.get('End point'):
        return [(name, at, at)]
    i0, span = stretch(lap, ue(follower['Start point']), ue(follower['End point']))
    length = sum(math.dist(a, b) for a, b in zip(rail, rail[1:]))
    count = max(1, round(length / SPLIT_LENGTH)) if span else 1
    out = []
    for k in range(count):
        share = (k + 0.5) / count
        focus = lap[(i0 + round(share * span)) % len(lap)] if span else along(rail, 0.5)
        out.append((name if count == 1 else f'{name}.{k + 1}', along(rail, share), list(focus)))
    return out


def candidates(cameras, splines=None, lap=None):
    race, pit = [], []
    for c in cameras:
        if c.get('template') not in RACE_TEMPLATES:
            continue
        name, layer = c.get('name', ''), c.get('layer') or ''
        if SPECIAL.search(name) or SPECIAL.search(layer) or 'introplacement' in layer:
            continue
        if 'pitbox' in layer or PIT.search(name):
            pit.append((name, ue(c['position']), ue(c['position'])))
        elif lap:
            race.extend(views(c, splines, lap))
        else:
            race.append((name, ue(c['position']), ue(c['position'])))
    return dedupe(race), dedupe(pit)


def dedupe(cams):
    out = []
    for name, at, focus in cams:
        if all(math.dist(at, o[1]) > 200.0 for o in out):
            out.append((name, at, focus))
    return out


def runs(samples, cams, closed, min_len):
    owner = [min(range(len(cams)), key=lambda c: math.dist(cams[c][2], s)) for s in samples]
    while True:
        spans = []
        for i, c in enumerate(owner):
            if spans and spans[-1][2] == c:
                spans[-1][1] = i + 1
            else:
                spans.append([i, i + 1, c])
        if closed and len(spans) > 1 and spans[0][2] == spans[-1][2]:
            first = spans.pop(0)
            spans[-1][1] = len(owner) + first[1]
        if len(spans) <= 1:
            return spans
        short = min(spans, key=lambda s: s[1] - s[0])
        if (short[1] - short[0]) * STEP >= min_len:
            return spans
        k = spans.index(short)
        before, after = spans[k - 1] if closed or k else None, spans[(k + 1) % len(spans)] if closed or k + 1 < len(spans) else None
        mid = samples[(short[0] + short[1]) // 2 % len(samples)]
        pick = min((s for s in (before, after) if s), key=lambda s: math.dist(cams[s[2]][2], mid))
        for i in range(short[0], short[1]):
            owner[i % len(owner)] = pick[2]


def shot(cams, c, samples, a, b, closed):
    n = len(samples)
    at = lambda i: samples[i % n] if closed else samples[min(i, n - 1)]
    look = at((a + b) // 2)
    return {'name': cams[c][0], 'at': cams[c][1], 'look': [look[0], look[1], look[2] + 100.0], 'from': at(a),
            'to': at(b)}


def nearest(samples, p):
    return min(range(len(samples)), key=lambda i: math.dist(samples[i], p))


def make(cameras, line, splines=None):
    lap = resample(line['lap'], True)
    pit = resample(line['pit'], False) if len(line.get('pit', [])) > 1 else []
    race, pit_cams = candidates(cameras, splines, lap)
    if not race:
        raise ValueError('cameras.json has no race cameras (replay or progress-based spline cameras)')
    n = len(lap)
    spans = runs(lap, race, True, MIN_STRETCH)
    main = [shot(race, c, lap, a, b, True) for a, b, c in spans]
    optional = []
    for (a, b, c), m in zip(spans, main):
        mid = lap[(a + b) // 2 % n]
        others = sorted((k for k in range(len(race)) if k != c), key=lambda k: math.dist(race[k][2], mid))
        if others:
            optional.append(shot(race, others[0], lap, a, b, True))
    close = sorted(((nearest(lap, at), k) for k, (_, at, _) in enumerate(race)
                    if min(math.dist(at, s) for s in lap) < STATIC_REACH))
    statics = []
    for j in range(min(STATICS, len(close))):
        i, k = close[j * len(close) // min(STATICS, len(close))]
        statics.append(shot(race, k, lap, i - 6, i + 6, True) | {'look': lap[i]})
    pits = []
    if pit:
        cams = pit_cams + candidates(cameras)[0]
        pits = [shot(cams, c, pit, a, b, False) for a, b, c in runs(pit, cams, False, MIN_PIT_STRETCH)]
    s = nearest(lap, line['start'])
    covering = next((m for (a, b, _), m in zip(spans, main) if a <= s < b or a <= s + n < b), main[0])
    start = covering | {'look': lap[s], 'from': lap[(s - 15) % n], 'to': lap[(s + 5) % n]}
    wire = {'from': lap[(s - 15) % n], 'to': lap[(s + 25) % n]}
    helicams = []
    for k in range(HELICAMS):
        i = round((k + 0.5) * n / HELICAMS) % n
        top = max(p[2] for p in lap if math.dist(p[:2], lap[i][:2]) < HELICAM_REACH)
        ahead = lap[(i + 1) % n]
        d = [ahead[0] - lap[i][0], ahead[1] - lap[i][1]]
        size = math.hypot(*d) or 1.0
        helicams.append({'at': [lap[i][0], lap[i][1], top + HELICAM_HEIGHT],
                         'start': lap[round(k * n / HELICAMS) % n],
                         'tangent': [2000.0 * d[0] / size, 2000.0 * d[1] / size, 0.0]})
    rounded = lambda v: [round(x, 1) for x in v]
    out = {'main': main, 'optional': optional, 'statics': statics, 'pit': pits, 'start': start, 'wire': wire,
           'helicams': helicams}
    for key in ('main', 'optional', 'statics', 'pit'):
        for sh in out[key]:
            for p in ('at', 'look', 'from', 'to'):
                sh[p] = rounded(sh[p])
    for p in ('at', 'look', 'from', 'to'):
        start[p] = rounded(start[p])
    wire.update({p: rounded(wire[p]) for p in wire})
    for h in helicams:
        h.update({p: rounded(h[p]) for p in h})
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('cameras')
    ap.add_argument('line')
    ap.add_argument('out')
    a = ap.parse_args()
    cameras = json.load(open(a.cameras, encoding='utf-8'))
    line = json.load(open(a.line, encoding='utf-8'))
    out = make(cameras['cameras'] if isinstance(cameras, dict) else cameras, line,
               cameras.get('splines') if isinstance(cameras, dict) else None)
    with open(a.out, 'w', encoding='utf-8') as f:
        json.dump(out, f, separators=(',', ':'))
        f.write('\n')
    stretches = ', '.join(f'{s["name"]} {math.dist(s["from"], s["to"]) / 100:.0f} m' for s in out['main'])
    print(f'{a.out}: {len(out["main"])} main shots ({stretches}); {len(out["optional"])} optional, '
          f'{len(out["statics"])} static, {len(out["pit"])} pit shots, {len(out["helicams"])} helicams')


if __name__ == '__main__':
    main()
