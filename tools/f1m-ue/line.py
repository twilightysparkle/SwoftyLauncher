"""A port's race line file from port-export's racing.json, for a track record's `layout` (track's generate::AiLine).

    line.py <racing.json> <out.line.json> [--grid 22] [--garages 22] [--pit-stops 11] [--walls [<port out dir>]]

racing.json is in glTF space (metres, right handed, +Y up), the space of track.glb. The line file is in the cooked
level's frame (Unreal axes, centimetres) through the pipeline's fixed mapping glb.K, so the line runs where the
editor import puts the scenery. It carries:

- lap: the AI racing line round the lap (ai_line.track_route), in driving order;
- widths: the track either side of each lap point from its gate's track limits, (inside, outside) in metres, where
  inside is the right of the driving direction (checked against the points, not assumed);
- pit: the pit lane's racing line from where it leaves the lap to where it joins it (ai_line.pit_route);
- start: the start/finish timing line; sectors: the other timing lines in lap order (an export that lists a timing
  line twice gives it once). When pole stands past that line (as at Buddh and Yeongam, where F1 25 has one timing
  line for both), the line is the finish and the start goes 5 m ahead of pole, as stock Bahrain has it;
- drs: each zone's detection, activation start and activation end; a zone without its own detection shares the
  zone before it's (Sepang's 1b);
- grid, garages, pit_stops: the vehicle placements (GridSlotN, PitGarageN, PitBoxN) in slot order, as many as a stock
  F1 Manager 2024 line has (22, 22, 11) unless told otherwise;
- runoff, with --walls: metres from the track limit to the first wall either side of each lap point, [inside,
  outside] like widths, 0 to 20 (walls.py, from track.glb and substitutions.json beside racing.json unless another
  port folder is named; needs numpy).
"""

import argparse
import json
import math
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import glb  # noqa: E402


def ue(p):
    return [round(v, 1) for v in glb.to_ue(p)]


def slot(placement, prefix):
    m = re.search(prefix + r'(\d+)$', placement.get('name', ''))
    if not m:
        raise ValueError(f'placement {placement.get("name")!r} has no {prefix} number')
    return int(m.group(1))


def placed(placements, kind, prefix, count):
    items = sorted(placements.get(kind, []), key=lambda p: slot(p, prefix))
    if len(items) < count:
        raise ValueError(f'racing.json has {len(items)} {kind} placements, the line needs {count}')
    selected = items[:count]
    if len({slot(item, prefix) for item in selected}) != count:
        raise ValueError(f'duplicate {prefix} placement in {kind}')
    return [ue(p['position']) for p in selected]


def right_of(points, k):
    a, b = points[k], points[(k + 1) % len(points)]
    f = (b[0] - a[0], b[1] - a[1])
    return (-f[1], f[0])


def widths(route, gates):
    by_id = {g['id']: g for g in gates}
    out = []
    for gid in route['gates']:
        off = by_id[gid]['offsets']
        out.append([round(abs(off['right_track_limit']), 2), round(abs(off['left_track_limit']), 2)])
    return out


def inside_is_right(lap, right_limits):
    agree = 0
    for k, (p, r) in enumerate(zip(lap, right_limits)):
        side = right_of(lap, k)
        agree += (r[0] - p[0]) * side[0] + (r[1] - p[1]) * side[1] > 0
    return agree / len(lap)


def length(points, closed):
    n = len(points) if closed else len(points) - 1
    return sum(math.dist(points[k], points[(k + 1) % len(points)]) for k in range(n)) / 100.0


AHEAD = 500.0


def arcs(points):
    out = [0.0]
    for k in range(len(points)):
        out.append(out[-1] + math.dist(points[k][:2], points[(k + 1) % len(points)][:2]))
    return out


def project(points, at, q):
    best = None
    for k in range(len(points)):
        a, b = points[k], points[(k + 1) % len(points)]
        ab = (b[0] - a[0], b[1] - a[1])
        n = ab[0] * ab[0] + ab[1] * ab[1] or 1.0
        f = max(0.0, min(1.0, ((q[0] - a[0]) * ab[0] + (q[1] - a[1]) * ab[1]) / n))
        d = math.dist((a[0] + ab[0] * f, a[1] + ab[1] * f), q[:2])
        if best is None or d < best[0]:
            best = (d, at[k] + f * math.sqrt(n))
    return best[1]


def point_at(points, at, s):
    s %= at[-1]
    k = max(i for i in range(len(points)) if at[i] <= s)
    a, b = points[k], points[(k + 1) % len(points)]
    f = (s - at[k]) / ((at[k + 1] - at[k]) or 1.0)
    return [round(a[i] + (b[i] - a[i]) * f, 1) for i in range(3)]


def start_and_finish(lap, line_at, pole):
    at = arcs(lap)
    ahead = (project(lap, at, pole) - project(lap, at, line_at)) % at[-1]
    if 0 < ahead < at[-1] / 2:
        return point_at(lap, at, project(lap, at, pole) + AHEAD), line_at
    return line_at, None


def unique(items, key):
    """items without the repeats of an earlier one by key: some exports list each timing line twice."""
    seen, kept = set(), []
    for item in items:
        if key(item) not in seen:
            seen.add(key(item))
            kept.append(item)
    return kept


def drs_zones(zones):
    """Each DRS zone's detection, activation start and end, in lap order; a zone without its own detection shares
    the zone before it's."""
    out, detection = [], None
    for zone in sorted(zones, key=lambda z: z['activation']['start']):
        detection = zone.get('detection', detection)
        if detection is None:
            raise ValueError('racing.json\'s first DRS zone has no detection line')
        out.append([ue(detection['start_position']), ue(zone['activation']['start_position']),
                    ue(zone['activation']['end_position'])])
    return out


def convert(racing, grid, garages, pit_stops, walls=None):
    ai = racing['ai_line']
    track, pit = ai['track_route'], ai['pit_route']
    lap = [ue(p) for p in track['racing_line']]
    share = inside_is_right(lap, [ue(p) for p in track['right_track_limit']])
    if share < 0.9:
        raise ValueError(f'the right track limit is on the right of the driving direction at {share:.0%} of the lap '
                         'points only: racing.json is not in glTF space, or its sides are swapped')
    timing = sorted(unique(racing['summary']['timing_lines'], lambda t: (t['name'], round(t['fraction'], 6))),
                    key=lambda t: t['fraction'])
    start = [t for t in timing if t['name'] == 'start_finish']
    if len(start) != 1:
        raise ValueError('racing.json has no single start_finish timing line')
    drs = drs_zones(racing['summary'].get('drs_zones', []))
    placements = racing['placements']
    slots = placed(placements, 'GridWheelMarker', 'GridSlot', grid)
    begin, finish = start_and_finish(lap, ue(start[0]['position']), slots[0])
    line = {
        'lap': lap,
        'widths': widths(track, ai['gates']),
        'pit': [ue(p) for p in pit['racing_line']],
        'start': begin,
        'sectors': [ue(t['position']) for t in timing if t['name'] != 'start_finish'],
        'drs': drs,
        'grid': slots,
        'garages': placed(placements, 'Garage', 'PitGarage', garages),
        'pit_stops': placed(placements, 'Pit', 'PitBox', pit_stops),
    }
    if finish is not None:
        line['finish'] = finish
    if walls is not None:
        import walls as walls_py
        line['runoff'], _ = walls_py.runoff(racing, os.path.join(walls, 'track.glb'),
                                            os.path.join(walls, 'substitutions.json'))
    return line, share


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('racing')
    ap.add_argument('out')
    ap.add_argument('--grid', type=int, default=22)
    ap.add_argument('--garages', type=int, default=22)
    ap.add_argument('--pit-stops', type=int, default=11)
    ap.add_argument('--walls', nargs='?', const='')
    a = ap.parse_args()
    racing = json.load(open(a.racing))
    walls = None if a.walls is None else (a.walls or os.path.dirname(os.path.abspath(a.racing)))
    line, share = convert(racing, a.grid, a.garages, a.pit_stops, walls)
    with open(a.out, 'w') as f:
        json.dump(line, f, separators=(',', ':'))
        f.write('\n')
    pole = math.dist(line['grid'][0], line['start']) / 100.0
    if 'finish' in line:
        gap = (project(line['lap'], arcs(line['lap']), line['start'])
               - project(line['lap'], arcs(line['lap']), line['finish'])) % arcs(line['lap'])[-1] / 100.0
        print(f'{a.out}: the grid stands past the timing line, so it is the finish; the start line is {gap:.0f} m '
              'after it')
    if 'runoff' in line:
        import walls as walls_py
        print(f'{a.out}: runoff {walls_py.summary(line["runoff"])}')
    print(f'{a.out}: lap {len(line["lap"])} points, {length(line["lap"], True):.0f} m; pit lane '
          f'{len(line["pit"])} points, {length(line["pit"], False):.0f} m; {len(line["sectors"])} sector lines, '
          f'{len(line["drs"])} DRS zones; grid {len(line["grid"])} (pole {pole:.1f} m from the start line), garages '
          f'{len(line["garages"])}, pit stops {len(line["pit_stops"])}; inside is the right at {share:.0%} of the lap')


if __name__ == '__main__':
    main()
