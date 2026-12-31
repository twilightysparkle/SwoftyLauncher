import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import kb


class VerifyRangeErrors(unittest.TestCase):
    def test_verify_range_errors(self):
        bad = dict(first='bad', last='100100', owner='lane', granted='2026-01-01', notes='-')
        row = dict(notes='V100001 checked', verifier='lane', kind='func', item='Engine')
        self.assertTrue(kb.validate_row('verify_ranges', bad))
        self.assertIn('outside', kb.verify_range_errors([bad], [row])[0])
