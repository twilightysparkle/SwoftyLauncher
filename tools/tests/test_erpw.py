import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import erpw


class CpuCount(unittest.TestCase):
    def test_falls_back_to_os_cpu_count_without_sched_getaffinity(self):
        with mock.patch.object(erpw.os, 'sched_getaffinity', None, create=True):
            self.assertEqual(erpw.cpu_count(), erpw.os.cpu_count() or 1)

    def test_uses_sched_getaffinity_when_present(self):
        with mock.patch.object(erpw.os, 'sched_getaffinity', lambda pid: {1, 2, 3}, create=True):
            self.assertEqual(erpw.cpu_count(), 3)


if __name__ == '__main__':
    unittest.main()
