"""substitutes.py's stock texture matching: python -m unittest discover -s tools/f1m-ue."""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import substitutes  # noqa: E402

CATALOG = {
    '/Game/T/Asphalt_basecolour': {'class': 'Texture2D'},
    '/Game/T/Asphalt_normal': {'class': 'Texture2D'},
    '/Game/T/Grass_basecolor': {'class': 'Texture2D'},
}
RULES = [(r'^asphalt$', '/Game/T/Asphalt_basecolour'), (r'^grass$', '/Game/T/Grass_basecolor')]


def tex(sid, role, channels):
    return {'stock': sid, 'role': role, 'channels': channels}


class Textures(unittest.TestCase):
    def test_albedo_and_normal_take_the_roles_textures_and_the_rest_stay_out(self):
        table, skipped = substitutes.pick_textures([
            tex('a_d', 'asphalt', 'rgb albedo (sRGB), a height for layer blending'),
            tex('a_n', 'asphalt', 'rg tangent space normal x y (BC5)'),
            tex('a_s', 'asphalt', 'r cavity'),
            tex('g_n', 'grass', 'rg tangent space normal x y (BC5)'),
            tex('b_a', 'blank', 'rgb albedo or macro tint, a opacity'),
            tex('w_d', 'asphalt wear', 'rgb albedo (sRGB), a opacity'),
        ], CATALOG, RULES)
        self.assertEqual(table['a_d']['asset'], '/Game/T/Asphalt_basecolour')
        self.assertEqual(table['a_n']['asset'], '/Game/T/Asphalt_normal')
        self.assertEqual(sorted(skipped), ['a_s', 'b_a', 'g_n', 'w_d'])

    def test_a_normal_needs_a_normal_map_beside_the_base_colour(self):
        table, skipped = substitutes.pick_textures([tex('g_n', 'grass', 'rg tangent space normal x y (BC5)')],
                                                   CATALOG, RULES)
        self.assertEqual(table, {})
        self.assertEqual(list(skipped), ['g_n'])

if __name__ == '__main__':
    unittest.main()
