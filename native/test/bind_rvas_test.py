"""The verdict on the Steam part of the binding resolver test (bind_rvas.py), with made-up rows."""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from bind_rvas import judge  # noqa: E402

SET = [{'id': 'A', 'status': 'stable', 'rva': '0x10'}, {'id': 'B', 'status': 'experimental', 'rva': '0x20'},
       {'id': 'Gone', 'status': 'unresolvable'}]


class Verdict(unittest.TestCase):
    def test_a_dash_is_not_resolved(self):
        self.assertEqual(judge(SET, ['A\t0x10', 'B\t0x20', 'Gone\t-']), (2, 2, [], ['Gone'], []))

    def test_an_unresolvable_one_with_an_address(self):
        self.assertEqual(judge(SET, ['A\t0x10', 'B\t0x20', 'Gone\t0x30'])[4], ['Gone'])

    def test_a_wrong_address(self):
        self.assertEqual(judge(SET, ['A\t0x11', 'B\t0x20', 'Gone\t-'])[1:3], (1, ['A: 0x11, the KB has 0x10']))

    def test_not_resolved_and_no_row(self):
        for rows in (['A\t-', 'B\t0x20'], ['B\t0x20']):
            self.assertEqual(judge(SET, rows)[1:3], (1, ['A: not resolved, the KB has 0x10']))


if __name__ == '__main__':
    unittest.main()
