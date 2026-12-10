import contextlib, io, os, struct, sys, tempfile, unittest

TOOLS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, TOOLS)
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
try:
    import capstone  # noqa: F401
    import numpy  # noqa: F401
except ImportError:
    raise unittest.SkipTest('capstone and numpy are required')
import ripscan  # noqa: E402
from test_bindverify import CODE, DATA, page, pe  # noqa: E402

BASE = 0x140000000
TARGET = 0x4010          # the owner offset the scans look for, in .data
MOVZX = 0x1100           # movzx eax, byte [rip+...]       (in the .pdata function)
CMP = 0x1107             # cmp byte [rip+...], 0            (an immediate after the displacement)
DECOY = 0x110e           # movabs rax, imm64 whose bytes look like a rip displacement toward TARGET
OTHER = 0x1118           # movzx eax, byte [rip+...] toward TARGET - 4, which is another global
LEAF = 0x1200            # lea rdx, [rip+...] outside every .pdata function (decodes at +0 and +1 to the same end)


def rel(at, length, target):
    return struct.pack('<i', target - (at + length))


def image():
    movzx = bytes.fromhex('0fb605') + rel(MOVZX, 7, TARGET)
    cmp = bytes.fromhex('803d') + rel(CMP, 7, TARGET) + b'\x00'
    fake = struct.pack('<i', TARGET - (DECOY + 3 + 4))
    decoy = bytes.fromhex('48b8') + b'\x05' + fake + b'\x00\x00\x00'
    other = bytes.fromhex('0fb605') + rel(OTHER, 7, TARGET - 4)
    ret = b'\xc3'
    lea = bytes.fromhex('488d15') + rel(LEAF, 7, TARGET)
    xtls = page((MOVZX - 0x1000, movzx), (CMP - 0x1000, cmp), (DECOY - 0x1000, decoy), (OTHER - 0x1000, other),
                (OTHER + 7 - 0x1000, ret), (LEAF - 0x1000, lea + ret))
    pdata = struct.pack('<III', MOVZX, OTHER + 8, 0)
    return pe({'.xtls': (0x1000, CODE, xtls), '.pdata': (0x3000, DATA, page((0, pdata))),
               '.data': (0x4000, DATA, page())}, exception=(0x3000, 12))


class RipScanTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.exe = os.path.join(self.dir.name, 'F1_25.exe')
        with open(self.exe, 'wb') as f:
            f.write(image())

    def tearDown(self):
        self.dir.cleanup()

    def test_hits_are_the_instructions_toward_the_target(self):
        _, hits, unconfirmed = ripscan.scan(self.exe, 'steam', [BASE + TARGET])
        self.assertEqual(unconfirmed, [])
        self.assertEqual([i['start'] - BASE for i in hits[0]], [MOVZX, CMP, LEAF])

    def test_neighbouring_target_counts_apart(self):
        _, hits, _ = ripscan.scan(self.exe, 'steam', [BASE + TARGET - 4, BASE + TARGET])
        self.assertEqual([i['start'] - BASE for i in hits[0]], [OTHER])
        self.assertEqual(len(hits[1]), 3)

    def test_check_compares_the_scan_rows(self):
        tsv = os.path.join(self.dir.name, 'plan.tsv')
        with open(tsv, 'w') as f:
            f.write('va\tfield\told\tnew\tsite\tsection\tevidence\tnotes\n')
            f.write(f'0x{BASE + TARGET:x}\tscan\t0x0\t3\tsteam\t.xtls\tscan:test\t0x{BASE + TARGET:x} on steam\n')
        out = io.StringIO()
        with contextlib.redirect_stdout(out), self.assertRaises(SystemExit) as done:
            ripscan.main(['check', tsv, self.exe, '--overlay', 'steam'])
        self.assertEqual(done.exception.code, 0, out.getvalue())
        with open(tsv, 'a') as f:
            f.write(f'0x{BASE + TARGET:x}\tscan\t0x4\t2\tsteam\t.xtls\tscan:test\t0x{BASE + TARGET - 4:x} on steam\n')
        with contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as done:
            ripscan.main(['check', tsv, self.exe, '--overlay', 'steam'])
        self.assertEqual(done.exception.code, 1)


if __name__ == '__main__':
    unittest.main()
