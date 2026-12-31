import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import pack_addon


class PackSources(unittest.TestCase):
    def test_pack_sources(self):
        import json
        with TemporaryDirectory() as d:
            addon = Path(d, 'addon')
            addon.mkdir()
            Path(d, 'other').touch()
            (addon / 'keep').touch()
            (addon / 'ops.json').write_text(json.dumps({'sources': ['keep', '../other', str(Path(d, 'other'))]}))
            self.assertEqual(pack_addon.sources(addon, 'ops.json'), ['keep'])
