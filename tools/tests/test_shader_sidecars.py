import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import pack_addon


class ShaderSidecars(unittest.TestCase):
    def test_shader_sidecars(self):
        with TemporaryDirectory() as d:
            for name in ('tone.hlsl', 'tone.hlsli', 'look.cube', 'unused.txt'):
                Path(d, name).touch()
            manifest = {'postfx': [{'shader': 'tone.hlsl'}], 'shader': {'lut': 'look.cube'}}
            self.assertCountEqual(pack_addon.shader_files(d, manifest), ['tone.hlsl', 'tone.hlsli', 'look.cube'])
