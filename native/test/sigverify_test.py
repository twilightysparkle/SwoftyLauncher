"""Every core runtime::Sig on the KB build and on Steam 1.0.145 (re/tools/sigverify.py over native/src/core).

It reads both executables (native/test/game_images.py) and writes nothing. Each must carry its PE timestamp from
native/src/core/runtime/build_proof.hpp. When either is missing or another build, or re/tools/py finds no Python with
pefile, numpy and capstone, the test skips, and fails on the PC that keeps the images.
"""

import os
import re
import struct
import subprocess
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import game_images  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SIGVERIFY = os.path.join(ROOT, 're', 'tools', 'sigverify.py')
PY = os.path.join(ROOT, 're', 'tools', 'py')
BUILD_PROOF = os.path.join(ROOT, 'native', 'src', 'core', 'runtime', 'build_proof.hpp')


def known_timestamps():
    text = open(BUILD_PROOF).read()
    return {b: int(t) for b, t in re.findall(r'\{Build::(\w+), "[^"]*", (\d+)u', text)}


def pe_timestamp(path):
    with open(path, 'rb') as f:
        head = f.read(0x400)
    if head[:2] != b'MZ':
        return None
    pe = struct.unpack_from('<I', head, 0x3c)[0]
    if pe + 12 > len(head) or head[pe:pe + 4] != b'PE\0\0':
        return None
    return struct.unpack_from('<I', head, pe + 8)[0]


class Signatures(unittest.TestCase):
    def without(self, tested, why):
        line, ok = game_images.verdict(tested, 2, game_images.kept_here())
        print(line)
        (self.skipTest if ok else self.fail)(why)

    def test_every_core_signature_matches_once_at_the_same_code(self):
        stamps = known_timestamps()
        images = [('kb', 'kb'), ('steam-1.0.145', 'steam_1_0_145')]
        kb, port = (game_images.path(label) for label, _ in images)
        found = [os.path.isfile(p) and pe_timestamp(p) == stamps.get(build) for p, (_, build) in zip((kb, port), images)]
        if not all(found):
            self.without(sum(found), 'the KB build or Steam 1.0.145 is missing or another build')
        probe = subprocess.run([PY, '-c', 'import pefile, numpy, capstone'], capture_output=True, text=True)
        if probe.returncode:
            self.without(0, 're/tools/py has no Python with pefile, numpy and capstone')
        print(game_images.verdict(2, 2, True)[0])
        r = subprocess.run([PY, '-I', SIGVERIFY, '--ref', kb, '--port', port, '--build', 'steam-26566308'],
                           capture_output=True, text=True, cwd=ROOT)
        lines = r.stdout.splitlines()
        failing = [line for line in lines if line.startswith('FAIL')]
        summary = lines[-1] if lines else r.stderr.strip()
        print('\n'.join([line for line in lines if line.startswith('open')] + [summary]))
        self.assertEqual(r.returncode, 0, '\n'.join(failing) or r.stderr)
        self.assertFalse(failing, '\n'.join(failing))


if __name__ == '__main__':
    unittest.main()
