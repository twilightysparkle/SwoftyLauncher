"""minimap.py's turn from a creator's picture, its finish line mark and the race view's frame, on made-up laps and
pictures:
python -m unittest discover -s tools/f1m-ue."""

import json
import math
import os
import re
import struct
import subprocess
import sys
import tempfile
import unittest
import zlib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import minimap  # noqa: E402

try:
    import numpy  # noqa: F401
except ImportError:
    numpy = None

HERE = os.path.dirname(os.path.abspath(__file__))


def lap_shape():
    corners = [(0, 0), (1000, 0), (1000, 300), (400, 300), (400, 800), (150, 650), (0, 800)]
    pts = []
    for k, a in enumerate(corners):
        b = corners[(k + 1) % len(corners)]
        n = max(1, int(math.dist(a, b) // 25))
        pts += [(a[0] + (b[0] - a[0]) * i / n, a[1] + (b[1] - a[1]) * i / n) for i in range(n)]
    return pts


def paeth(a, b, c):
    pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
    return a if pa <= pb and pa <= pc else b if pb <= pc else c


def write_png(path, w, h, ink):
    rows, prev = b'', bytes(w * 4)
    for y in range(h):
        raw = bytes(v for x in range(w) for v in ((200, 200, 200, 255) if (x, y) in ink else (0, 0, 0, 0)))
        kind = y % 5
        out = bytearray([kind])
        for x in range(w * 4):
            a = raw[x - 4] if x >= 4 else 0
            c = prev[x - 4] if x >= 4 else 0
            guess = (0, a, prev[x], (a + prev[x]) // 2, paeth(a, prev[x], c))[kind]
            out.append((raw[x] - guess) & 255)
        rows += bytes(out)
        prev = raw

    def chunk(kind, data):
        return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))

    with open(path, 'wb') as f:
        f.write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 6, 0, 0, 0))
                + chunk(b'IDAT', zlib.compress(rows)) + chunk(b'IEND', b''))


def drawn(pts, degrees, mirror, w, h):
    q = [minimap.rotated(p, degrees, mirror) for p in pts]
    f = minimap.fit(q, min(w, h), 8)
    ink = set()
    for k, a in enumerate(q):
        b = q[(k + 1) % len(q)]
        for i in range(6):
            x, y = f((a[0] + (b[0] - a[0]) * i / 6, a[1] + (b[1] - a[1]) * i / 6))
            ink |= {(int(x) + dx, int(y) + dy) for dx in (-1, 0, 1) for dy in (-1, 0, 1)}
    return ink


class Turn(unittest.TestCase):
    def test_rotated_turns_after_mirroring_y(self):
        x, y = minimap.rotated((1.0, 2.0), 90, False)
        self.assertAlmostEqual(x, -2.0)
        self.assertAlmostEqual(y, 1.0)
        x, y = minimap.rotated((1.0, 2.0), 90, True)
        self.assertAlmostEqual(x, 2.0)
        self.assertAlmostEqual(y, 1.0)

    @unittest.skipIf(numpy is None, 'needs numpy')
    def test_the_picture_gives_the_angle_and_mirror_it_was_drawn_with(self):
        pts = lap_shape()
        for degrees, mirror in ((40.0, False), (251.5, True)):
            with tempfile.TemporaryDirectory() as d:
                png = os.path.join(d, 'spline_large.png')
                write_png(png, 120, 120, drawn(pts, degrees, mirror, 120, 120))
                err, found, flipped = minimap.picture_turn(pts, png)
            self.assertEqual(flipped, mirror)
            self.assertLess(abs((found - degrees + 180) % 360 - 180), 1.5, (found, degrees))
            self.assertLess(err, 0.08)


class FinishMark(unittest.TestCase):
    SVG = ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><path id="track" d="M10,10 L90,10 L90,90 '
           'L10,90Z"/><line id="finish" x1="45" y1="5" x2="55" y2="5"/></svg>')

    def mark(self, line):
        with tempfile.TemporaryDirectory() as d:
            os.makedirs(os.path.join(d, 'stock'))
            with open(os.path.join(d, 'stock', 'minimapTestSmall.svg'), 'w') as f:
                f.write(self.SVG)
            with open(os.path.join(d, 'line.json'), 'w') as f:
                json.dump(line, f)
            subprocess.run([sys.executable, os.path.join(HERE, 'minimap.py'), os.path.join(d, 'stock'), 'Test',
                            os.path.join(d, 'none.json'), os.path.join(d, 'line.json'), os.path.join(d, 'out'),
                            '--angle', '0'], check=True, capture_output=True)
            svg = open(os.path.join(d, 'out', 'small.svg')).read()
        tag = re.search(r'<line[^>]*\bid="finish"[^>]*>', svg).group(0)
        x1, y1, x2, y2 = (float(re.search(rf'\b{a}="([^"]+)"', tag).group(1)) for a in ('x1', 'y1', 'x2', 'y2'))
        f = minimap.fit([(q[0], q[1]) for q in line['lap']], 100, 10)
        return ((x1 + x2) / 2, (y1 + y2) / 2), f

    def lap(self):
        along = [[x * 100.0, 0.0, 0.0] for x in range(0, 100, 10)]
        return along + [[10000.0, y * 100.0, 0.0] for y in range(0, 50, 10)]

    def test_the_mark_goes_on_the_finish_when_the_line_has_one(self):
        line = {'lap': self.lap(), 'start': [5000.0, 0.0, 0.0], 'finish': [2000.0, 0.0, 0.0]}
        at, f = self.mark(line)
        self.assertLess(math.dist(at, f((2000.0, 0.0))), 0.01)

    def test_the_mark_goes_on_the_start_without_a_finish(self):
        line = {'lap': self.lap(), 'start': [5000.0, 0.0, 0.0]}
        at, f = self.mark(line)
        self.assertLess(math.dist(at, f((5000.0, 0.0))), 0.01)


class RaceView(unittest.TestCase):
    def test_the_lap_sits_centred_across_and_the_margin_from_the_top(self):
        pts = [(x * 10.0, y * 10.0) for x, y in lap_shape()]
        f, corner, side = minimap.race_view(pts, 340)
        q = [f(p) for p in pts]
        xs, ys = [p[0] for p in q], [p[1] for p in q]
        m = 340 * minimap.RACE_VIEW_MARGIN
        self.assertAlmostEqual(min(xs), m)
        self.assertAlmostEqual(max(xs), 340 - m)
        self.assertAlmostEqual(min(ys), m)
        self.assertLess(max(ys), 340 - m)
        tall = [(y, x) for x, y in pts]
        f, corner, side = minimap.race_view(tall, 340)
        q = [f(p) for p in tall]
        xs, ys = [p[0] for p in q], [p[1] for p in q]
        self.assertAlmostEqual(min(ys), m)
        self.assertAlmostEqual(max(ys), 340 - m)
        self.assertAlmostEqual((min(xs) + max(xs)) / 2, 170)

    def test_the_component_frame_maps_the_world_as_the_picture_does(self):
        world = [(x * 37.0 - 9000, y * -51.0 + 4000) for x, y in lap_shape()]
        for k in (0, 3, 5, 6):
            turned = [minimap.turned(p, k) for p in world]
            f, corner, side = minimap.race_view(turned, 340)
            (lx, ly), yaw, side = minimap.world_frame(k, corner, side)
            t = math.radians(yaw)
            ax, ay = (math.cos(t), math.sin(t)), (-math.sin(t), math.cos(t))
            for p, q in zip(world[::7], turned[::7]):
                d = (p[0] - lx, p[1] - ly)
                u = (d[0] * ax[0] + d[1] * ax[1]) / side * 340
                v = (d[0] * ay[0] + d[1] * ay[1]) / side * 340
                self.assertLess(math.dist((u, v), f(q)), 1e-6, (k, yaw))
        self.assertAlmostEqual(minimap.world_frame(6, (0.0, 0.0), 1.0)[1], 90.0)


class SpeedExtras(unittest.TestCase):
    def test_a_speed_map_without_the_track_2_path_does_not_crash(self):
        svg = ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">'
               '<path id="track" d="M10,10 L90,10 L90,90 L10,90Z"/></svg>')
        drawn = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
        line = {'lap': [[0, 0, 0], [100, 0, 0], [100, 100, 0], [0, 100, 0]], 'start': [0, 0, 0]}
        out = minimap.extras(svg, 'Speed', drawn, lambda q: q, None, 0, line, lambda q: q)
        self.assertIn('class="cls-', out)
        self.assertIn('</svg>', out)

    def test_a_speed_map_around_one_bend_class_draws_the_whole_lap(self):
        n = 24
        lap = [[1000.0 * math.cos(2 * math.pi * i / n), 1000.0 * math.sin(2 * math.pi * i / n), 0.0]
               for i in range(n)]
        svg = ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">'
               '<path id="track-2" d="M10,10 L90,10 L90,90 L10,90Z"/></svg>')
        drawn = [(p[0], p[1]) for p in lap]
        out = minimap.extras(svg, 'Speed', drawn, lambda q: q, None, 0,
                             {'lap': lap, 'start': lap[0]}, lambda q: q)
        d = re.search(r'<path class="cls-\d+" d="([^"]+)"', out).group(1)
        self.assertEqual(len(d.split()), n + 1)


if __name__ == '__main__':
    unittest.main()
