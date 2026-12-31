from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import check_port


class Batch(unittest.TestCase):
    def test_reports_both_invalid_folders(self):
        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()) as log:
            root = Path(tmp)
            registry = root / 'broken' / 'registry'
            registry.mkdir(parents=True)
            (registry / 'track.json').write_text('{')
            self.assertEqual(check_port.main([root / 'missing', root / 'broken']), 1)
            self.assertIn('missing', log.getvalue())
            self.assertIn('broken', log.getvalue())
