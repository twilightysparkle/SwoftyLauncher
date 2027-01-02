import gzip
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import deepkeys


class CatalogWords(unittest.TestCase):
    def test_reads_the_row_keys_of_the_f1_25_activation_folder(self):
        tmp = Path(tempfile.mkdtemp(prefix="deepkeys-"))
        self.addCleanup(shutil.rmtree, tmp, True)
        f = tmp / "packages/core/src/games/f1_25/activation/row_keys.txt.gz"
        f.parent.mkdir(parents=True)
        with gzip.open(f, "wt", encoding="utf-8") as z:
            z.write("# comment\nrowname.zzonlyword\n")
        old = deepkeys.ROOT
        deepkeys.ROOT = str(tmp)
        try:
            words = deepkeys.catalog_words()
        finally:
            deepkeys.ROOT = old
        self.assertIn(b"zzonlyword", words)
        self.assertIn(b"rowname", words)


if __name__ == "__main__":
    unittest.main()
