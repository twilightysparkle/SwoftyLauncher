import unittest

import iostore


class Regression(unittest.TestCase):
    def test_track_cook_check(self):
        import json
        from pathlib import Path
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as d:
            toc, _, _ = iostore.write_container(d, 'empty', [], {})
            report = Path(d) / 'report.json'
            self.assertFalse(iostore.check(toc, report=report))
            self.assertFalse(json.loads(report.read_text())['ok'])
