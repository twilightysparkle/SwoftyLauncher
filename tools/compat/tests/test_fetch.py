import hashlib
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from compat import catalog, fetch


class BrokenResponse:
    def __enter__(self):
        return self

    def __exit__(self, *args):
        return False

    def read(self, size):
        raise OSError("connection reset")


class Download(unittest.TestCase):
    def test_a_failed_read_leaves_no_part_file(self):
        sha = hashlib.sha256(b"abc").hexdigest()
        entry = catalog.Entry(id="x", name="X", version="1.0.0", launcher="", size=3, sha256=sha, url="https://example.invalid/x.addon")
        with tempfile.TemporaryDirectory() as tmp:
            dst = fetch.cache_path(tmp, entry)
            dst.parent.mkdir(parents=True)
            with mock.patch.object(fetch.urllib.request, "urlopen", return_value=BrokenResponse()):
                with self.assertRaises(OSError):
                    fetch._download(entry.url, dst, entry)
            self.assertEqual(list(dst.parent.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
