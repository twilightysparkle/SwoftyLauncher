import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import make_preview_clip


class PpmSize(unittest.TestCase):
    def size(self, header):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, 'clip-0.ppm')
            Path(path).write_bytes(header + b'\x00' * 48)
            return make_preview_clip.ppm_size(path)

    def test_reads_a_plain_header(self):
        self.assertEqual(self.size(b'P6\n4 4\n255\n'), (4, 4))

    def test_reads_a_header_with_a_comment_longer_than_64_bytes(self):
        self.assertEqual(self.size(b'P6\n#' + b'x' * 80 + b'\n4 4\n255\n'), (4, 4))

    def test_rejects_a_file_that_is_not_a_binary_ppm(self):
        with self.assertRaises(SystemExit):
            self.size(b'P3\n4 4\n255\n')


if __name__ == '__main__':
    unittest.main()
