from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import gen_project


class EngineConfig(unittest.TestCase):
    def test_wide_ini_round_trip(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / 'DefaultEngine.ini'
            path.write_text('[Track]\nName=鈴鹿', encoding='utf-16')
            order, sections = gen_project.read_ini(path)
            self.assertEqual(order, ['Track'])
            gen_project.write_ini(path, sections.items())
            self.assertEqual(gen_project.read_ini(path)[1], {'Track': ['Name=鈴鹿']})
