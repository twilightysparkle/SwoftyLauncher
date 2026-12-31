import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import kb


class KbEvidence(unittest.TestCase):
    def test_kb_evidence(self):
        from types import SimpleNamespace
        from unittest.mock import patch
        with TemporaryDirectory() as d, patch.multiple(kb, DB=d, LOCK=d+'/lock', JOURNAL=d+'/log'):
            Path(d, 'subsystems.tsv').write_text('id\tprefix\towner\tstatus\tdescription\ncar\tCar\t-\topen\tcars\n')
            cols = kb.TABLES['db_keys'][0]
            row = dict(zip(cols, ['-', '?', '0x140000000', '-', 'L1', 'car', 'decomp:test', '-']))
            kb.write_table('db_keys', [row])
            args = SimpleNamespace(table='db_keys', key='-|?|0x140000000',
                                   assign=['evidence+=;xref:site'], agent='test', force=False)
            kb.cmd_set(args)
            rows, errors = kb.read_table('db_keys')
            self.assertFalse(errors)
            self.assertEqual(kb.tokens(rows[0]['evidence']), [('decomp', 'test'), ('xref', 'site')])
