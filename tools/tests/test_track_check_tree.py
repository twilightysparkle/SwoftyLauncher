"""The TSQuadTree check of track_check.py, on trees built here: python3 tools/tests/test_track_check_tree.py"""
import os, struct, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
import track_check as tc  # noqa: E402

import numpy as np  # noqa: E402

KNOTS = np.array([[200 * np.cos(a), 0.0, 200 * np.sin(a)] for a in np.arange(40) * 2 * np.pi / 40])
POINTS = KNOTS[[int(i * len(KNOTS) / 12) for i in range(12)]]


def tree(nodes, listed=range(12)):
    """A TSQuadTree whose root is a leaf holding the `listed` points, followed by unused leaves up to `nodes`."""
    root = (struct.pack('<HH', 0, len(listed)) + bytes(listed)).ljust(16, b'\0')
    head = bytes(24) + struct.pack('<II', len(POINTS), nodes)
    return head + POINTS.astype('<f4').tobytes() + b'QT02' + root + bytes(16 * (nodes - 1))


class Built:
    def __init__(self, data):
        self.data = data

    def trackspace(self):
        return {'maintrack': KNOTS}

    def one(self, rtype):
        return [self.data]


def k6(data):
    tc.RESULTS.clear()
    tc.check_trackspace(Built(data))
    return next((r['status'], r['detail']) for r in tc.RESULTS if r['code'] == 'K6')


class QuadTree(unittest.TestCase):
    def test_more_nodes_than_stock_is_a_warning(self):
        status, detail = k6(tree(501))
        self.assertEqual(status, 'WARN', detail)
        self.assertIn('lookup misses 0/', detail)
        self.assertIn('nodes 501', detail)

    def test_a_lookup_miss_fails(self):
        status, detail = k6(tree(5, listed=range(11)))
        self.assertEqual(status, 'FAIL', detail)

    def test_more_nodes_than_a_child_index_reaches_fails(self):
        self.assertEqual(k6(tree(65536))[0], 'WARN')
        self.assertEqual(k6(tree(65537))[0], 'FAIL')


if __name__ == '__main__':
    unittest.main()
