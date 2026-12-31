import unittest

import cameras


class Regression(unittest.TestCase):
    def test_camera_rail(self):
        rail = [[0, 0, 0], [0, 0, 0], [10, 0, 0]]
        self.assertEqual(cameras.along(rail, 0.5), [5, 0, 0])
        self.assertEqual(cameras.along(rail[:2], 1), rail[0])
