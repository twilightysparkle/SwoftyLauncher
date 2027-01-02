"""zen.py's Set and Map values with elements to remove: python -m unittest discover -s tools/f1m-ue."""

import os
import struct
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import zen  # noqa: E402


class Usmap:
    structs = {}
    enums = {}


class Package:
    names = []


def props():
    return zen.Props(Usmap(), Package())


class Containers(unittest.TestCase):
    def test_a_set_skips_the_elements_to_remove(self):
        data = struct.pack('<iiiii', 1, 99, 2, 10, 20)
        self.assertEqual(props().value(zen.Reader(data), ('Set', ('Int',))), [10, 20])

    def test_a_map_skips_the_keys_to_remove(self):
        data = struct.pack('<iiiii', 1, 7, 1, 10, 20)
        self.assertEqual(props().value(zen.Reader(data), ('Map', ('Int',), ('Int',))), [(10, 20)])


if __name__ == '__main__':
    unittest.main()
