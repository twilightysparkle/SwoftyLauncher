"""check_port.py's pit lane mapping jumps, both ways round the lap: python -m unittest discover -s tools/f1m-ue."""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check_port  # noqa: E402


def narrow_loop():
    """Two straights 10 m apart: outbound at y = 0, return at y = 1000."""
    lap = [(float(x), 0.0) for x in range(0, 17001, 100)]
    lap += [(17000.0, float(y)) for y in range(100, 1001, 100)]
    lap += [(float(x), 1000.0) for x in range(16900, -1, -100)]
    return lap


class MappingJumps(unittest.TestCase):
    def test_a_jump_back_along_the_lap_is_reported(self):
        # The pit lane runs beside the return straight, then crosses to beside the outbound one at x = 15 km.
        pit = [(15000.0, float(y)) for y in range(900, 99, -100)] + [(14000.0, 50.0), (13000.0, 50.0)]
        jumps = check_port.mapping_jumps(narrow_loop(), pit)
        self.assertEqual(len(jumps), 1)
        self.assertEqual(jumps[0][0], 4)
        self.assertAlmostEqual(jumps[0][1], 50.0, delta=0.1)


if __name__ == '__main__':
    unittest.main()
