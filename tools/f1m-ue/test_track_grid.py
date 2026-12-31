import unittest

import line


class Regression(unittest.TestCase):
    def test_track_grid(self):
        items = [{'name': 'GridSlot2', 'position': [0, 0, 1]}, {'name': 'GridSlot1', 'position': [0, 0, 0]}]
        self.assertEqual(line.placed({'grid': items}, 'grid', 'GridSlot', 2)[0], [0, 0, 0])
        with self.assertRaises(ValueError):
            line.placed({'grid': items * 2}, 'grid', 'GridSlot', 2)
