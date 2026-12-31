import hashlib
import os
import struct
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import rtassets


def build_v4(path):
    data = b'hello'
    name = b'eaid://x\0'
    frag = b'temp' + struct.pack('<QQIBQ', 0, len(data), 0x10, 0x91, len(data))
    body = (struct.pack('<H', len(name)) + name + b'Test'.ljust(16, b'\0')
            + struct.pack('<I', 1) + b'\0\0' + bytes([1]) + frag + hashlib.md5(data).digest())
    index = struct.pack('<I', len(body)) + body
    info = struct.pack('<II', 1, 1) + index
    header = b'ERPK' + struct.pack('<I', 4) + b'\0' * 8
    header += struct.pack('<QQQ', 0x30, len(info), 0x30 + len(info)) + b'\0' * 8
    Path(path).write_bytes(header + info + data)


class Index(unittest.TestCase):
    def test_reads_a_version_4_resource(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, 'v4.erp')
            build_v4(path)
            ver, res = rtassets.erp_index(path)
            self.assertEqual(ver, 4)
            self.assertEqual(len(res), 1)
            r = res[0]
            self.assertEqual((r['uri'], r['type'], r['arg']), ('eaid://x', b'Test'.ljust(16, b'\0'), 1))
            self.assertEqual(len(r['frags']), 1)
            fr = r['frags'][0]
            self.assertEqual((fr['fourcc'], fr['off'], fr['size'], fr['comp'], fr['packed']),
                             (b'temp', 0, 5, 0x91, 5))
            _, raw = rtassets.erp_fragments(path, 'eaid://x')
            self.assertEqual(raw, [b'hello'])

    def test_reads_a_version_3_resource(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, 'v3.erp')
            rtassets.erp_write(path, [{'uri': 'eaid://x', 'type': 'Test', 'frags': [{'data': b'hello'}]}])
            ver, res = rtassets.erp_index(path)
            self.assertEqual(ver, 3)
            self.assertEqual((res[0]['uri'], res[0]['arg'], len(res[0]['frags'])), ('eaid://x', 1, 1))


if __name__ == '__main__':
    unittest.main()
