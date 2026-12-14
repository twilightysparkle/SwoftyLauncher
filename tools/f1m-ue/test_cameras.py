"""cameras.py's shots from a port's cameras: python -m unittest discover -s tools/f1m-ue."""

import math
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cameras  # noqa: E402
import glb  # noqa: E402


def circle(n, radius):
    return [[radius * math.cos(2 * math.pi * i / n), radius * math.sin(2 * math.pi * i / n), 0.0] for i in range(n)]


def gltf(p):
    return list(glb.from_ue(p))


def camera(name, at, template='ReplayCam', layer='cameras'):
    return {'name': name, 'template': template, 'layer': layer, 'position': gltf(at)}


LAP = circle(200, 50000.0)
LINE = {'lap': LAP, 'pit': [[45000.0, -5000.0 + 500.0 * i, 0.0] for i in range(21)], 'start': LAP[0]}


class Shots(unittest.TestCase):
    def setUp(self):
        self.cams = [camera(f'tv_{k}', [55000.0 * math.cos(k * math.pi / 3), 55000.0 * math.sin(k * math.pi / 3), 800.0])
                     for k in range(6)]
        self.cams += [camera('01_hero_cam', [0.0, 0.0, 500.0]), camera('pit_cam', [46000.0, 0.0, 600.0]),
                      camera('intro', [0.0, 0.0, 0.0], template='StaticCamera')]

    def test_main_shots_cover_the_lap_one_after_the_other(self):
        out = cameras.make(self.cams, LINE)
        main = out['main']
        self.assertEqual(sorted(s['name'] for s in main), [f'tv_{k}' for k in range(6)])
        for a, b in zip(main, main[1:] + main[:1]):
            self.assertEqual(a['to'], b['from'])
        for s in main:
            mid = s['look']
            self.assertLess(math.dist(s['at'][:2], mid[:2]), 30000.0)

    def test_special_cameras_stay_out_and_pit_cameras_watch_the_pit_lane(self):
        out = cameras.make(self.cams, LINE)
        names = {s['name'] for key in ('main', 'optional', 'statics') for s in out[key]}
        self.assertNotIn('01_hero_cam', names)
        self.assertNotIn('pit_cam', names)
        self.assertNotIn('intro', names)
        self.assertIn('pit_cam', {s['name'] for s in out['pit']})

    def test_helicams_fly_above_the_lap_round_it(self):
        out = cameras.make(self.cams, LINE)
        self.assertEqual(len(out['helicams']), cameras.HELICAMS)
        for h in out['helicams']:
            self.assertGreaterEqual(h['at'][2], cameras.HELICAM_HEIGHT)

    def test_a_spline_camera_becomes_one_view_per_stretch_of_its_rail_standing_where_the_cars_are_watched_from(self):
        rail = [[55000.0, -10000.0 + 100.0 * i, 800.0] for i in range(201)]
        cam = camera('x_rc_1', rail[0], template='ProgressBasedSplineCamera')
        cam['follows_spline'] = 'rail'
        cam['components'] = {'CameraBehaviour_ProgressBasedSplineFollower': {
            'Start point': gltf(LAP[0]), 'End point': gltf(LAP[50])}}
        splines = {'rail': {'knots': [{'position': gltf(p)} for p in rail]}}
        out = cameras.make([cam], LINE, splines)
        names = [m['name'] for m in out['main']]
        self.assertEqual(sorted(n for n in names if n.startswith('x_rc_1.')), [f'x_rc_1.{k}' for k in range(1, 6)])
        shots = {m['name']: m for m in out['main']}
        for k in range(1, 5):
            self.assertLess(shots[f'x_rc_1.{k}']['at'][1], shots[f'x_rc_1.{k + 1}']['at'][1])
            self.assertLess(math.atan2(shots[f'x_rc_1.{k}']['look'][1], shots[f'x_rc_1.{k}']['look'][0]),
                            math.atan2(shots[f'x_rc_1.{k + 1}']['look'][1], shots[f'x_rc_1.{k + 1}']['look'][0]))
        self.assertAlmostEqual(shots['x_rc_1.3']['at'][1], 0.0, delta=100.0)

    def test_a_spline_camera_without_a_rail_stays_one_view_at_its_position(self):
        cam = camera('x_rc_2', [55000.0, 0.0, 800.0], template='ProgressBasedSplineCamera')
        out = cameras.make([cam], LINE, {})
        self.assertEqual([m['name'] for m in out['main']], ['x_rc_2'])

    def test_a_short_stretch_goes_to_a_neighbour(self):
        samples = cameras.resample(LAP, True)
        cams = [(n, p, p) for n, p in (('a', [55000.0, 0.0, 0.0]), ('b', [-55000.0, 0.0, 0.0]), ('c', [0.0, 50500.0, 0.0]))]
        spans = cameras.runs(samples, cams, True, 1e9)
        self.assertEqual(len(spans), 1)
        spans = cameras.runs(samples, cams, True, 1.0)
        self.assertEqual(len(spans), 3)

    def test_without_race_cameras_it_says_so(self):
        with self.assertRaises(ValueError):
            cameras.make([camera('x_intro_cam', [0.0, 0.0, 0.0])], LINE)


if __name__ == '__main__':
    unittest.main()
