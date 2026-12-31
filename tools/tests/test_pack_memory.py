import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import zipfile

PACK = Path(__file__).resolve().parents[1] / 'pack_addon.py'


class Package(unittest.TestCase):
    def test_pack_memory(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = {'id': 'sample', 'operations': {'files': [{'source': 'payload.bin'}]}}
            (root / 'swofty.json').write_text(json.dumps(manifest))
            payload = root / 'payload.bin'
            archive = root / 'sample.swoftyaddon'
            with payload.open('wb') as f:
                f.truncate(24 << 20)
            probe = ("import runpy, sys, tracemalloc; sys.argv.pop(0); tracemalloc.start(); "
                     "runpy.run_path(sys.argv[0], run_name='__main__'); "
                     "print(tracemalloc.get_traced_memory()[1])")
            result = subprocess.check_output([sys.executable, '-c', probe, PACK, root, root], text=True)
            self.assertLess(int(result.splitlines()[-1]), payload.stat().st_size)
            with zipfile.ZipFile(archive) as z:
                self.assertEqual(z.getinfo('payload.bin').file_size, payload.stat().st_size)
                self.assertIsNone(z.testzip())
