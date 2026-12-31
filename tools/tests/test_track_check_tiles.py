"""The collision tile reading of track_check.py, on tiles built here: python3 tools/tests/test_track_check_tiles.py"""
import os, struct, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
import track_check as tc  # noqa: E402

OLDER, NEWER = tc.OLDER_TILE, tc.NEWER_TILE
GROUND, ROOF = (0, 1), (2, 3)


def older_leaf(ids):
    out, last = struct.pack('>H', ids[0]), ids[0]
    for i in ids[1:]:
        step = i - last
        while step >= 0xfe:
            out += b'\xfe'
            step -= 0xfe
        out, last = out + bytes([step]), i
    return out + b'\xff'


def newer_leaf(ids):
    head = struct.pack('<HHBB', 0x4100, 0, len(ids), len(ids)) + struct.pack(f'<{len(ids)}H', *ids)
    return head + bytes(-len(head) % 4) + bytes(4 * len(ids))


def tile(version, ids, leaf=None, top_vertex=7):
    """A tile with one leaf: a square of ground at height 0 (triangles 0, 1) and one 10 m above it (2, 3)."""
    V = b''.join(struct.pack('<3f4x', x, y, z) for y in (0, 10) for x, z in ((-10, -10), (10, -10), (10, 10), (-10, 10)))
    T = bytes([0, 0, 1, 2, 0, 0, 2, 3, 0, 4, 1, 2, 0, 4, 2, top_vertex - 4])
    nodes = struct.pack('>H', 0x8000)
    body = leaf if leaf is not None else older_leaf(ids) if version == OLDER else newer_leaf(ids)
    voff = 0x90
    noff = voff + len(V)
    toff = noff + len(nodes)
    d = bytearray(voff)
    struct.pack_into('<I6f4I', d, 0, version, -10, 0, -10, 10, 10, 10, 4, 8, 1, voff)
    struct.pack_into('<I', d, 0x30, noff)
    struct.pack_into('<3I', d, 0x38, toff, 0, toff + len(T))
    return bytes(d) + V + nodes + T + body


class Built:
    """What check_collision and check_spawns read of a track: its tiles and one pit box marker at x."""

    def __init__(self, data, x=1.0):
        self._cache, self.x = {}, x
        self.data = data

    def tiles(self):
        return [('qt_00.vcqtc', struct.pack('<4I', 0, 999, 0, 0), 0, self.data)], 1000

    def layers(self):
        return [('vehicles', [('PitBox1', (self.x, 0.5, 2.0), False)])]


def run(t):
    tc.RESULTS.clear()
    tc.check_collision(t, None)
    tc.check_spawns(t)
    return {r['code']: (r['status'], r['detail']) for r in tc.RESULTS}


class Spawns(unittest.TestCase):
    def test_ground_under_the_marker(self):
        for version in (OLDER, NEWER):
            status, detail = run(Built(tile(version, GROUND)))['KSR']
            self.assertEqual(status, 'PASS', f'{version:#x}: {detail}')

    def test_no_ground_under_the_marker(self):
        for version in (OLDER, NEWER):
            for t in (Built(tile(version, GROUND), x=50.0), Built(tile(version, ROOF))):
                status, detail = run(t)['KSR']
                self.assertEqual(status, 'FAIL', f'{version:#x}: {detail}')
                self.assertIn("no ground below 1: ['PitBox1']", detail)

    def test_roof_above_the_marker(self):
        for version in (OLDER, NEWER):
            status, detail = run(Built(tile(version, GROUND + ROOF)))['KSR']
            self.assertEqual(status, 'FAIL', f'{version:#x}: {detail}')
            self.assertIn("collision above 1: ['PitBox1 +10 m']", detail)


class OlderLeaves(unittest.TestCase):
    def test_steps_over_254(self):
        for ids in ((0,), (7, 8, 20), (0, 254, 255), (3, 900, 901)):
            self.assertEqual(tc.older_leaf_ids(older_leaf(ids), 0), ids)


class Unreadable(unittest.TestCase):
    def check(self, data, why):
        res = run(Built(data))
        self.assertEqual(res['KSR'][0], 'SKIP', res['KSR'])
        self.assertIn(why, res['KSR'][1])
        self.assertNotIn('PASS', [res[c][0] for c in ('KP', 'K4', 'K7', 'K8', 'K9', 'K10')], res)

    def test_leaf_list_without_an_end(self):
        self.check(tile(OLDER, GROUND, leaf=b'\x00\x00\x01'), 'without an end')

    def test_unknown_version(self):
        self.check(tile(0x20003, GROUND), 'version 0x20003')

    def test_leaf_past_the_triangles(self):
        for version in (OLDER, NEWER):
            self.check(tile(version, (0, 1, 9)), 'past the triangle list')

    def test_vertex_past_the_list(self):
        self.check(tile(NEWER, GROUND + ROOF, top_vertex=40), 'past the vertex list')

    def test_vertex_that_is_no_number(self):
        for bad in (float('nan'), float('inf')):
            for version in (OLDER, NEWER):
                data = bytearray(tile(version, GROUND))
                struct.pack_into('<f', data, 0x90 + 4, bad)             # the height of the first ground vertex
                self.check(bytes(data), 'not a finite number')

    def test_bad_vertex_no_leaf_names(self):
        data = bytearray(tile(OLDER, GROUND))
        struct.pack_into('<f', data, 0x90 + 4 * 16 + 4, float('nan'))    # a roof vertex, which this leaf leaves out
        res = run(Built(bytes(data)))
        self.assertEqual((res['KSR'][0], res['KP'][0]), ('PASS', 'FAIL'), res)

    def test_cut_off_record(self):
        self.check(tile(NEWER, GROUND)[:-12], 'qt_00.vcqtc')


if __name__ == '__main__':
    unittest.main()
