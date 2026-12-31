import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import binding_record


class BindingFinite(unittest.TestCase):
    def test_binding_finite(self):
        for value in (b'1e400', b'-1e400', b'NaN'):
            with self.assertRaises(binding_record.RecordError):
                binding_record.parse_json(b'[ ' + value + b' ]')
        self.assertEqual(binding_record.parse_json(b'[1e2]'), [100.0])
