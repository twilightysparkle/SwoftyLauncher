import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import kb_lint


class StructLayout(unittest.TestCase):
    def test_struct_layout(self):
        with TemporaryDirectory() as d:
            path = Path(d) / 'Example.h'
            for count, end in [('2', ''), ('0', '};'), ('-1', '};'), ('2', '};')]:
                path.write_text('struct Example {\n/* 0x00 */ char items[' + count + ']; // L0 unused\n' + end)
                parsed = kb_lint.parse_struct(path)
                self.assertEqual(bool(parsed['errors']), count != '2' or not end)
