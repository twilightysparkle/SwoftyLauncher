import hashlib
import os
import struct
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import erpdump
import erpw


def write_erp(path, data, comp):
    name = b'eaid://x\0'
    frag = b'temp' + struct.pack('<QQIBQ', 0, len(data), 0x10, comp, len(data))
    body = (struct.pack('<H', len(name)) + name + b'Test'.ljust(16, b'\0')
            + struct.pack('<I', 1) + bytes([1]) + frag + hashlib.md5(data).digest())
    info = struct.pack('<II', 1, 1) + struct.pack('<I', len(body)) + body
    header = b'ERPK' + struct.pack('<I', 3) + b'\0' * 8
    header += struct.pack('<QQQ', 0x30, len(info), 0x30 + len(info)) + b'\0' * 8
    Path(path).write_bytes(header + info + data)


class Fragments(unittest.TestCase):
    def fragments(self, data, comp):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, 'x.erp')
            write_erp(path, data, comp)
            return [f[4] for f in erpdump.fragments(path, lambda n, t: True)]

    def test_stored_fragment_keeps_its_bytes_even_when_they_look_like_zstd(self):
        frame = erpw.zstd_c(b'hello')
        self.assertEqual(self.fragments(frame, 0x91), [frame])

    def test_zstd_fragment_is_decompressed(self):
        self.assertEqual(self.fragments(erpw.zstd_c(b'hello'), 0x11), [b'hello'])

    def test_broken_zstd_fragment_raises_instead_of_returning_compressed_bytes(self):
        with self.assertRaises(RuntimeError):
            self.fragments(b'not a zstd frame', 0x11)


if __name__ == '__main__':
    unittest.main()
