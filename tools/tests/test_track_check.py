"""track_check.py on a stock track ERP, and on copies of it broken the way crashed tracks were broken.

    TRACK_CHECK_ERP=<game>/2025_asset_groups/environment_package/tracks/bahrain/wep/bahrain_common.erp python3 -I tools/tests/test_track_check.py

Skipped without TRACK_CHECK_ERP (the game files are not in the repository).
"""
import os
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import track_check as tc

ERP = os.environ.get('TRACK_CHECK_ERP')


def run(t):
    tc.RESULTS.clear()
    tc.check_collision(t, None)
    tc.check_trackspace(t)
    tc.check_ai(t)
    tc.check_tsd(t)
    tc.check_spawns(t)
    tc.check_pit_release(t)
    return {r['code']: r['status'] for r in tc.RESULTS}


@unittest.skipUnless(ERP and os.path.exists(ERP), 'set TRACK_CHECK_ERP to a stock wep/<slot>_common.erp')
class StockTrack(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.t = tc.Track(ERP)
        cls.base = run(cls.t)

    def fresh(self):
        t = tc.Track(ERP)
        t._cache.update({k: v for k, v in self.t._cache.items() if k not in ('ai',)})
        t._cache['ai'] = dict(self.t.ai(), lines={k: list(v) for k, v in self.t.ai()['lines'].items()}, P=self.t.ai()['P'].copy())
        return t

    def test_stock_has_no_fail(self):
        self.assertNotIn('FAIL', self.base.values(), self.base)

    def test_corner_span_without_brake_line(self):
        t = self.fresh()
        ln = t.ai()['lines']
        st, en = ln['corner_start_lines'][0], ln['corner_end_lines'][0]
        ln['brake_lines'] = [g for g in ln['brake_lines'] if not st <= g <= en]
        self.assertEqual(run(t)['K74'], 'FAIL')

    def test_overlapping_corner_spans(self):
        t = self.fresh()
        ln = t.ai()['lines']
        ln['corner_end_lines'][0] = ln['corner_start_lines'][1]
        self.assertEqual(run(t)['K74'], 'FAIL')

    def test_racing_line_outside_legal_volumes(self):
        t = self.fresh()
        ai = t.ai()
        ai['P'][40:46] += ai['N'][40:46] * 25.0
        self.assertEqual(run(t)['K75'], 'FAIL')

    def test_mirrored_tsd(self):
        t = self.fresh()
        tsd = t.tsd()
        mirrored = {k: [tuple(g[::-1] for g in v) for v in vols] for k, vols in tsd.items()}
        t.tsd = lambda: mirrored
        self.assertEqual(run(t)['K40'], 'FAIL')


if __name__ == '__main__':
    unittest.main()
