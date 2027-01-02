import hashlib
import io
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))


class MissingGameFiles(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        root = Path(self.dir.name)
        self.game = root / 'game'
        self.game.mkdir()
        self.pristine = root / 'pristine'
        self.pristine.mkdir()
        (self.pristine / 'data.bin').write_bytes(b'original')
        self.want = hashlib.md5(b'original').hexdigest()
        with mock.patch.dict(os.environ, {'F1_25_DIR': str(self.game)}):
            sys.modules.pop('modswap', None)
            import modswap
        self.addCleanup(sys.modules.pop, 'modswap', None)
        modswap.GAME = self.game
        modswap.PRISTINE = self.pristine
        modswap.NATIVE_MANIFEST = self.game / 'swofty/.modswap-native.json'
        modswap.ORIGINAL_MD5 = {'data.bin': self.want}
        self.modswap = modswap

    def test_restore_copies_a_missing_game_file(self):
        self.modswap.restore()
        self.assertEqual((self.game / 'data.bin').read_bytes(), b'original')

    def test_status_reports_a_missing_game_file(self):
        out = io.StringIO()
        with redirect_stdout(out):
            self.modswap.status()
        self.assertIn('missing', out.getvalue())
        self.assertIn('data.bin', out.getvalue())


if __name__ == '__main__':
    unittest.main()
