"""walls.py and line.py's start line on a made-up straight: python -m unittest discover -s tools/f1m-ue."""

import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import glb  # noqa: E402
import line  # noqa: E402

try:
    import numpy  # noqa: F401
    import walls
except ImportError:
    walls = None


def quad(w, name, x0, x1, y0, y1, z, material=None):
    positions = [(x0, y0, z), (x1, y0, z), (x1, y1, z), (x0, y1, z)]
    mesh = w.mesh(name, [{'positions': positions, 'indices': [0, 1, 2, 0, 2, 3], 'material': material}])
    w.node(name, mesh=mesh)


def straight():
    gates = []
    for k in range(5):
        x = -20.0 + 10.0 * k
        gates.append({'id': k, 'lateral': [0.0, 0.0, 1.0], 'position': [x, 0.0, 0.0],
                      'offsets': {'right_track_limit': 6.0, 'left_track_limit': -5.0}})
    return {'ai_line': {'gates': gates, 'track_route': {'gates': [g['id'] for g in gates],
                                                        'racing_line': [g['position'] for g in gates]}}}


@unittest.skipIf(walls is None, 'needs numpy')
class Runoff(unittest.TestCase):
    def build(self, folder, placements):
        w = glb.Writer()
        quad(w, 'wall', -30, 15, -0.5, 1.5, 10.0)
        quad(w, 'kerb', -30, 30, 0.0, 0.1, -6.0)
        quad(w, 'rain', -30, 30, -1.0, 5.0, -7.0, w.material('rainblocker'))
        w.doc['materials'][0]['extras'] = {'drawn': False}
        w.write(os.path.join(folder, 'track.glb'))
        with open(os.path.join(folder, 'substitutions.json'), 'w') as f:
            json.dump({'placements': placements}, f)

    def test_walls_measured_from_the_limit_past_kerbs_and_hidden_volumes(self):
        armco = {'role': 'armco barrier', 'bounds': {'min': [-2, 0, -0.1], 'max': [2, 0.8, 0.1]},
                 'matrix': [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 10, 0, -12, 1]}
        cone = dict(armco, role='cone', matrix=[1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, -20, 0, -8, 1])
        with tempfile.TemporaryDirectory() as d:
            self.build(d, [armco, cone])
            pairs, _ = walls.runoff(straight(), os.path.join(d, 'track.glb'), os.path.join(d, 'substitutions.json'))
        self.assertEqual([p[0] for p in pairs], [4.0, 4.0, 4.0, 4.0, 20.0])
        self.assertEqual([p[1] for p in pairs], [20.0, 20.0, 20.0, 6.9, 20.0])

    def test_a_wall_at_the_edge_is_zero(self):
        with tempfile.TemporaryDirectory() as d:
            w = glb.Writer()
            quad(w, 'street', -30, 30, -0.5, 2.0, 5.6)
            w.write(os.path.join(d, 'track.glb'))
            pairs, _ = walls.runoff(straight(), os.path.join(d, 'track.glb'), os.path.join(d, 'none.json'))
        self.assertEqual(pairs[0], [0.0, 20.0])


class StartLine(unittest.TestCase):
    def lap(self):
        return [[x * 100.0, 0.0, 0.0] for x in range(0, 1000, 50)] + [[1000 * 100.0, 20000.0, 0.0],
                                                                         [0.0, 20000.0, 0.0]]

    def test_a_grid_past_the_timing_line_makes_it_the_finish(self):
        start, finish = line.start_and_finish(self.lap(), [10000.0, 0.0, 0.0], [30000.0, 300.0, 0.0])
        self.assertEqual(finish, [10000.0, 0.0, 0.0])
        self.assertEqual(start, [30500.0, 0.0, 0.0])

    def test_a_pole_just_past_the_timing_line_still_moves_the_start(self):
        start, finish = line.start_and_finish(self.lap(), [10000.0, 0.0, 0.0], [11500.0, 300.0, 0.0])
        self.assertEqual((start, finish), ([12000.0, 0.0, 0.0], [10000.0, 0.0, 0.0]))

    def test_a_grid_behind_the_timing_line_keeps_one_line(self):
        start, finish = line.start_and_finish(self.lap(), [10000.0, 0.0, 0.0], [9200.0, 300.0, 0.0])
        self.assertEqual((start, finish), ([10000.0, 0.0, 0.0], None))


class Summary(unittest.TestCase):
    def zone(self, start, detection=True):
        z = {'activation': {'start': start, 'start_position': [start, 0.0, 0.0],
                            'end_position': [start + 1.0, 0.0, 0.0]}}
        if detection:
            z['detection'] = {'start_position': [start - 1.0, 0.0, 0.0]}
        return z

    def test_a_timing_line_listed_twice_counts_once(self):
        lines = [{'name': 'start_finish', 'fraction': 0.0}, {'name': 'sector_1', 'fraction': 0.5}]
        twice = lines + [dict(t, fraction=t['fraction'] + 1e-9) for t in lines]
        self.assertEqual(line.unique(twice, lambda t: (t['name'], round(t['fraction'], 6))), lines)

    def test_a_drs_zone_without_detection_shares_the_one_before(self):
        zones = line.drs_zones([self.zone(30.0, False), self.zone(10.0)])
        self.assertEqual(zones[0][0], zones[1][0])
        self.assertEqual(zones[1][1], line.ue([30.0, 0.0, 0.0]))
        with self.assertRaises(ValueError):
            line.drs_zones([self.zone(10.0, False)])


if __name__ == '__main__':
    unittest.main()
