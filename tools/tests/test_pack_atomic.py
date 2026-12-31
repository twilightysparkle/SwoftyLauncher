import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import zipfile

PACK = Path(__file__).resolve().parents[1] / 'pack_addon.py'


class Package(unittest.TestCase):
    def test_pack_atomic(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = {'id': 'sample', 'operations': {'files': [{'source': 'payload.bin'}]}}
            (root / 'swofty.json').write_text(json.dumps(manifest))
            payload = root / 'payload.bin'
            archive = root / 'sample.swoftyaddon'
            payload.write_bytes(b'content')
            archive.write_bytes(b'previous package')
            # The output is also a requested input. A build must read the old file intact.
            subprocess.run([sys.executable, PACK, '--with', archive.name, root, root], check=True)
            with zipfile.ZipFile(archive) as z:
                self.assertEqual(z.read(archive.name), b'previous package')
