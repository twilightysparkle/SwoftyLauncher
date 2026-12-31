import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import kb


class KbInbox(unittest.TestCase):
    def test_kb_inbox(self):
        from types import SimpleNamespace
        from unittest.mock import patch
        with TemporaryDirectory() as d, patch.multiple(kb, DB=d, LOCK=d+'/lock', JOURNAL=d+'/log'):
            path = Path(d, 'subsystems', 'car.md')
            path.parent.mkdir()
            path.write_text('## Inbox\n\n## Decisions\nKeep this\n')
            kb.cmd_note(SimpleNamespace(subsystem='car', agent='dev', text='Check wheels'))
            text = path.read_text()
            self.assertEqual(text.count('## Inbox'), 1)
            self.assertLess(text.index('Check wheels'), text.index('## Decisions'))
