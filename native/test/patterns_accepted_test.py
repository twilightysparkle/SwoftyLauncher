"""Every pattern the core ships is one the loader's scan accepts: each runtime::Sig of native/src/core, each binding of
re/bindings and each pattern a build overlay replaces. The loader answers 0 hits to one it does not accept, on every game
build, so the hook behind it never installs. It reads sources only and runs everywhere.
"""

import glob
import json
import os
import re
import sys
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SRC = os.path.join(ROOT, 'native', 'src')
sys.path.insert(0, os.path.join(ROOT, 're', 'tools'))
import sigdecl  # noqa: E402

SECTIONS = ('.xtls', '.data1')
# Core signatures known to be refused: (file, name) -> why. One that is accepted again has to come out.
OPEN = {}


def read(path):
    with open(path, encoding='utf-8') as f:
        return f.read()


def limit():
    """The most bytes scan() in the loader takes."""
    m = re.search(r'static int scan\(const char \*section.*?int pat\[(\d+)\]', read(os.path.join(SRC, 'loader', 'version.c')), re.S)
    return int(m.group(1))


def refused(pattern, most):
    """Why the loader does not take the pattern, else None."""
    tokens = pattern.split()
    if not tokens:
        return 'it is empty'
    bad = [t for t in tokens if not re.fullmatch(r'\?+|[0-9A-Fa-f]{1,2}', t)]
    if bad:
        return f'{bad[0]!r} is not a byte'
    if len(tokens) > most:
        return f'it is {len(tokens)} bytes long and the loader takes {most}'
    if all(t.startswith('?') for t in tokens):
        return 'it has no fixed byte'
    return None


def core_signatures():
    """(file, name, fields or the error) of every Sig in the core."""
    for path in sorted(glob.glob(os.path.join(SRC, 'core', '**', '*.[ch]pp'), recursive=True)):
        text = read(path)
        found = list(sigdecl.declarations(text))
        if not found:
            continue
        texts = [text] + [read(os.path.join(SRC, i)) for i in sigdecl.includes(text, SRC)]
        strings, ints = (sigdecl.near_consts(texts, c) for c in (sigdecl.string_consts, sigdecl.int_consts))
        for _, name, _, args in found:
            try:
                yield os.path.basename(path), name, sigdecl.fields(args, strings=strings, ints=ints), None
            except ValueError as err:
                yield os.path.basename(path), name, None, str(err)


def declared():
    """How many `Sig NAME{"` the core's sources hold, read without the parser."""
    return sum(len(re.findall(r'\bSig\s+\w+\s*\{\s*"', sigdecl.strip_comments(read(p))))
               for p in glob.glob(os.path.join(SRC, 'core', '**', '*.[ch]pp'), recursive=True))


class Patterns(unittest.TestCase):
    def test_the_rule_is_the_loaders(self):
        most = limit()
        self.assertEqual(refused(' '.join(['90'] * most), most), None)
        self.assertIn('bytes long', refused(' '.join(['90'] * (most + 1)), most))
        self.assertIn('no fixed byte', refused('?? ??', most))
        self.assertIn('not a byte', refused('48 8Z', most))

    def test_core_signatures(self):
        most, failing, still, n = limit(), [], set(), 0
        for file, name, sig, err in core_signatures():
            n += 1
            why = err or refused(sig['pattern'], most)
            if not why and sig['section'] not in SECTIONS:
                why = f'{sig["section"]} is not a section the build sets map'
            if why and (file, name) in OPEN:
                still.add((file, name))
                print(f'open: {file}: {name}: {why} ({OPEN[file, name]})')
            elif why:
                failing.append(f'{file}: {name}: {why}')
        print(f'{n} core signatures read, {len(still)} open, {len(failing)} refused')
        self.assertEqual(failing, [], '\n'.join(failing))
        self.assertEqual(still, set(OPEN), 'an entry of OPEN is accepted now or gone: take it out')
        self.assertEqual(n, declared(), 'the parser does not read every Sig')

    def test_bindings(self):
        most, failing, n = limit(), [], 0
        for path in glob.glob(os.path.join(ROOT, 're', 'bindings', '**', '*.json'), recursive=True):
            sig = json.loads(read(path)).get('signature')
            if sig:
                n += 1
                why = refused(sig['pattern'], most)
                if why:
                    failing.append(f'{os.path.basename(path)}: {why}')
        for path in glob.glob(os.path.join(ROOT, 're', 'db', 'builds', '*.json')):
            for name, o in json.loads(read(path))['overrides'].items():
                n += 1
                why = refused(o['pattern'], most)
                if why:
                    failing.append(f'{os.path.basename(path)}: {name}: {why}')
        print(f'{n} binding patterns read, {len(failing)} refused')
        self.assertGreater(n, 0)
        self.assertEqual(failing, [], '\n'.join(failing))


if __name__ == '__main__':
    unittest.main()
