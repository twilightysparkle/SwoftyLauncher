import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import pack_addon


class Outside(unittest.TestCase):
    def test_a_path_that_leaves_the_addon_is_refused(self):
        with TemporaryDirectory() as d:
            root = Path(d)
            addon = root / 'addon'
            addon.mkdir()
            (root / 'secret.txt').write_text('secret')
            for rel in ('../secret.txt', str(root / 'secret.txt')):
                with self.assertRaises(SystemExit) as cm:
                    pack_addon.collect(str(addon), [rel])
                self.assertIn('outside the addon', str(cm.exception))

    def test_a_path_inside_the_addon_still_packs(self):
        with TemporaryDirectory() as d:
            addon = Path(d, 'addon')
            addon.mkdir()
            (addon / 'ok.txt').write_text('ok')
            self.assertEqual(pack_addon.collect(str(addon), ['./ok.txt']), ['ok.txt'])


if __name__ == '__main__':
    unittest.main()
