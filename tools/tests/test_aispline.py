import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import aispline
import vtf


def el(name, attrs=(), children=()):
    return vtf.Node(0, 0, name.encode(), [(k.encode(), str(v).encode()) for k, v in attrs], list(children))


def line(links, routes):
    children = [el('gates'), el('links', children=links)]
    children += [el(n) for n in ('corner_start_lines', 'corner_end_lines', 'brake_lines', 'retire_lines')]
    children.append(el('routes', children=routes))
    return vtf.write(el('track', children=children))


def link(i, a, b):
    return el('link', [('id', i), ('from_gate', a), ('to_gate', b)])


def route(i, typ, a, b):
    return el('route', [('id', i), ('type', typ), ('from_route', 'track'), ('to_route', 'track'),
                        ('from_link', a), ('to_link', b)])


class RouteGates(unittest.TestCase):
    def test_a_route_starts_at_the_from_gate_of_its_first_link(self):
        data = line([link(0, 0, 1), link(1, 1, 2), link(2, 2, 3), link(3, 3, 0)],
                    [route(0, 'track', 0, 2), route(1, 'pit', 3, 3)])
        ai = aispline.AISpline(data)
        self.assertEqual(ai.route_gates('track'), [0, 1, 2, 3])
        self.assertEqual(ai.route_gates('pit'), [3, 0])


if __name__ == '__main__':
    unittest.main()
