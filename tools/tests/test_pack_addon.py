import json
import random
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import pack_addon as P

LARGE = P.IN_PARTS_MIN


class Pack(unittest.TestCase):
    def pack(self, files):
        """The packed addon's entries by name, after checking that it holds `files` and packs to the same bytes again."""
        with tempfile.TemporaryDirectory() as tmp:
            addon = Path(tmp) / 'mod.track'
            addon.mkdir()
            manifest = {'id': 'mod.track', 'operations': {'files': [{'source': name} for name in files]}}
            (addon / 'swofty.json').write_text(json.dumps(manifest))
            for name, data in files.items():
                (addon / name).write_bytes(data)
            packed = []
            for out in ('a', 'b'):
                with mock.patch.object(sys, 'argv', ['pack_addon.py', str(addon), str(Path(tmp) / out)]):
                    with mock.patch('builtins.print'):
                        P.main()
                packed.append((Path(tmp) / out / 'mod.track.swoftyaddon').read_bytes())
            self.assertEqual(*packed)
            with zipfile.ZipFile(Path(tmp) / 'a' / 'mod.track.swoftyaddon') as z:
                self.assertIsNone(z.testzip())
                for name, data in files.items():
                    self.assertEqual(z.read(name), data)
                return {i.filename: i for i in z.infolist()}

    def test_a_large_archive_that_hardly_compresses_is_stored(self):
        dense = random.Random(1).randbytes(LARGE)
        entries = self.pack({
            'track.erp': dense,
            'UPPER.ERP': dense,
            'loose.erp': bytes(LARGE // 5) + dense,
            'small.erp': dense[:-1],
            'other.bin': dense,
        })
        stored = {n for n, i in entries.items() if i.compress_type == zipfile.ZIP_STORED}
        self.assertEqual(stored, {'track.erp', 'UPPER.ERP'})


if __name__ == '__main__':
    unittest.main()
