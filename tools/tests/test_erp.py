import hashlib
import os
import struct
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import erp


def build(path, version):
    data = b'hello'
    name = b'eaid://x\0'
    frag = b'temp' + struct.pack('<QQIBQ', 0, len(data), 0x10, 0x91, len(data))
    body = (struct.pack('<H', len(name)) + name + b'Test'.ljust(16, b'\0')
            + struct.pack('<I', 1) + (b'\0\0' if version >= 4 else b'') + bytes([1])
            + frag + hashlib.md5(data).digest())
    index = struct.pack('<I', len(body)) + body
    info = struct.pack('<II', 1, 1) + index
    header = b'ERPK' + struct.pack('<I', version) + b'\0' * 8
    header += struct.pack('<QQQ', 0x30, len(info), 0x30 + len(info)) + b'\0' * 8
    Path(path).write_bytes(header + info + data)


class Parse(unittest.TestCase):
    def check(self, version):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, 'test.erp')
            build(path, version)
            meta, res = erp.parse(path)
        self.assertEqual((meta['ver'], meta['nres'], meta['ntemp']), (version, 1, 1))
        self.assertEqual(len(res), 1)
        name, rtype, unk, frags, _ = res[0]
        self.assertEqual((name, rtype, unk), ('eaid://x', 'Test', 1))
        self.assertEqual(len(frags), 1)
        self.assertEqual(frags[0][0], 'temp')
        self.assertEqual((frags[0][1], frags[0][2], frags[0][4], frags[0][5]), (0, 5, 0x91, 5))

    def test_reads_a_version_4_entry(self):
        self.check(4)

    def test_reads_a_version_3_entry(self):
        self.check(3)


if __name__ == '__main__':
    unittest.main()
