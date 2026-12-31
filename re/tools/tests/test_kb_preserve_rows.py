import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import kb


class KbPreserveRows(unittest.TestCase):
    def test_kb_preserve_rows(self):
        from types import SimpleNamespace
        from unittest.mock import patch
        with TemporaryDirectory() as d, patch.multiple(kb, DB=d, LOCK=d+'/lock', JOURNAL=d+'/log'):
            table = Path(d) / 'subsystems.tsv'
            text = 'id\tprefix\towner\tstatus\tdescription\ncar\tCar\t-\topen\tcars\nbroken\n'
            table.write_text(text)
            original = table.read_bytes()
            args = SimpleNamespace(table='subsystems', key='car', assign=['status=done'], agent='test')
            with self.assertRaisesRegex(SystemExit, 'columns'):
                kb.cmd_set(args)
            self.assertEqual(table.read_bytes(), original)
