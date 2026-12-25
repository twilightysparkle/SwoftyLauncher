"""The AI gate number and older tile checks of track_check.py, on data built here: python3 tools/tests/test_track_check_numbers.py"""
import os, struct, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
from track_check import Node, bad_gate_numbers, older_leaf_list  # noqa: E402


def track(position='12.5', normal='-1.5e-30', length='850'):
    gate = Node('gate', {'id': '3'}, [
        Node('position', dict(x=position, y='0', z='-25000.5')),
        Node('normal', dict(x='1', y=normal, z='0')),
        Node('waypoints', {}, [Node('waypoint', dict(id='4', length=length))]),
    ])
    return Node('track', {}, [Node('gates', {}, [gate])])


class GateNumbers(unittest.TestCase):
    def test_usable_numbers_pass(self):
        self.assertEqual(bad_gate_numbers(track()), [])
        self.assertEqual(bad_gate_numbers(track(position='1000000', length=' -7.25 ')), [])

    def test_unusable_numbers_are_named(self):
        for value in ('nan', '-nan(ind)', 'inf', '1.#QNAN0', '1e39', '-2500000'):
            self.assertEqual(bad_gate_numbers(track(position=value)), [f'gate 3 position x "{value}"'])
            self.assertEqual(bad_gate_numbers(track(normal=value)), [f'gate 3 normal y "{value}"'])
            self.assertEqual(bad_gate_numbers(track(length=value)), [f'gate 3 waypoint 4 length "{value}"'])


def older_tile(leaves, version=0x20002):
    nodes, lists = b'', b''
    for n in leaves:
        body = bytes(2) + b'\x01' * (n - 1) + b'\xff'
        at = lists.find(body) if body in lists else len(lists)
        lists += body if at == len(lists) else b''
        nodes += struct.pack('>H', 0x8000 | at)
    nodes += b'\xff\xff'
    d = bytearray(0x90)
    struct.pack_into('<I', d, 0, version)
    for at, value in ((0x30, 0x90), (0x38, 0x90 + len(nodes)), (0x40, 0x90 + len(nodes))):
        struct.pack_into('<I', d, at, value)
    return bytes(d) + nodes + lists


class OlderTiles(unittest.TestCase):
    def test_the_list_the_game_rebuilds(self):
        self.assertEqual(older_leaf_list(older_tile([1, 2])), (32, 0, 2))
        self.assertEqual(older_leaf_list(older_tile([60] * 360)), (132480, 3, 60))
        self.assertEqual(older_leaf_list(older_tile([255, 256])), (3080, 0, 256))

    def test_a_leaf_on_the_last_step_is_lost(self):
        self.assertEqual(older_leaf_list(older_tile([84] * 254 + [168, 1])), (131076, 0, 168))
        self.assertEqual(older_leaf_list(older_tile([84] * 254 + [169, 1])), (131080, 1, 169))

    def test_newer_tiles_carry_their_own_list(self):
        self.assertIsNone(older_leaf_list(older_tile([60] * 360, version=0x20004)))


if __name__ == '__main__':
    unittest.main()
