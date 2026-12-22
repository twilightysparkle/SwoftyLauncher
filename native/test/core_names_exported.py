#!/usr/bin/env python3
"""Every function, global and site name native/src/core asks the game bindings for must resolve on every build the
bindings are generated for, or sit in core_sites_unexported.txt with a reason.

A name is asked for when a string literal in the core is a name the KB records (or ever recorded), is shaped like one
(its first word is one the KB names start with), is handed to resolve() or heads a mixin entry, or is a career
component type that desc_id() turns into a k_Career_<type>Desc name. A name the core finds by its own byte pattern, as
Sig{"name", ...}, Target{"name", ...} or "name", "<bytes>", needs no export, unless some file also resolves it (as a
literal, a constant or a mixin entry) without calling find() on such a Sig of its own.

An allowlist line is "name<tab>reason" for a name no build exports, or "name@build,build<tab>reason" for a name that
only those builds (re/db/builds/<build>.json) lack. It fails once any build it covers has the name again, except on a
pull request that only changes re/bindings (CORE_NAMES_CONTRIBUTION=true, set by ci.yml), which cannot edit the list:
there it warns, and the push to main fails."""
import os, re, sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
CORE = os.path.join(ROOT, 'native', 'src', 'core')
ALLOW = os.path.join(ROOT, 'native', 'test', 'core_sites_unexported.txt')
SOURCES = ('.c', '.cpp', '.h', '.hpp', '.inc', '.inl')

TOKEN = re.compile(r'''//[^\n]*|/\*.*?\*/|'(?:\\[^'\n]{1,8}|[^'\\\n])'|("(?:\\.|[^"\\\n])*")''', re.S)
NAME = re.compile(r'"([A-Za-z][A-Za-z0-9]*(?:_[A-Za-z0-9]+)+)"')
BYTES = r'"(?:[0-9A-Fa-f?]{2}\s*){3,}'
SCANNED = (re.compile(r'"(\w+)"\s*,\s*' + BYTES),
           re.compile(r'\b(?:Sig|Target)\s+\w+\s*=?\s*\{\s*"(\w+)"'))
ASKED = (re.compile(r'\bresolve\w*\(\s*"(\w+)"'), re.compile(r'\{\s*"(\w+)"\s*,\s*SWOFTY_MIXIN_'))
COMPONENT = re.compile(r'\bcomponent(?:_of)?\s*\(\s*(?:[\w.>-]+\s*,\s*)?"(\w+)"')
DECLARED = re.compile(r'\b(?:Sig|Target)\s+(\w+)\s*=?\s*\{\s*"(\w+)"')
CONSTANT = re.compile(r'\b(\w+)\s*=\s*"(\w+)"')
USED = re.compile(r'(?:\bresolve\w*\(\s*|\{\s*(?=(?:"\w+"|\w+)\s*,\s*SWOFTY_MIXIN_))("\w+"|[A-Za-z_]\w*)')
TARGET = re.compile(r'\w+_TARGET\s*=\s*"(\w+)"')


def without_comments(text):
    return TOKEN.sub(lambda m: m.group(0) if m.group(1) or m.group(0)[0] == "'" else ' ', text)


def resolved_without_fallback(text):
    """The names this file resolves or mixes into with no find() on its own byte pattern for them."""
    constants = dict(CONSTANT.findall(text))
    used = {u.strip('"') if u.startswith('"') else constants.get(u) for u in USED.findall(text)}
    fallbacks = {name for var, name in DECLARED.findall(text) if re.search(rf'\bfind\w*\(\s*{var}\b', text)}
    return used - fallbacks - {None}


def references(sources, known):
    """({name: files that ask for it}, names found by byte pattern) over {path: text}."""
    spaces = {n.split('_')[0] for n in known}
    named, scanned, plain = {}, set(), set()
    for path, raw in sources.items():
        text = without_comments(raw)
        asked = {m for rx in ASKED for m in rx.findall(text)}
        asked |= {t if t.startswith('k_') else f'k_Career_{t}Desc' for t in COMPONENT.findall(text)}
        asked |= {n for n in NAME.findall(text) if n in known or n.split('_')[0] in spaces}
        for n in asked:
            named.setdefault(n, set()).add(path)
        for rx in SCANNED:
            scanned |= set(rx.findall(text))
        plain |= resolved_without_fallback(text)
    return named, scanned - plain


def parse_allow(text):
    """{name: (builds or None for every build, reason)}"""
    allow = {}
    for line in text.splitlines():
        if not line.strip() or line.startswith('#'):
            continue
        key, _, why = line.partition('\t')
        name, at, builds = key.partition('@')
        if not why.strip():
            raise ValueError(f'core_sites_unexported.txt: {key} has no reason')
        if name in allow:
            raise ValueError(f'core_sites_unexported.txt: {name} is listed twice')
        allow[name] = (frozenset(builds.split(',')) if at else None, why)
    return allow


def advice(reason):
    """What to do about a missing name, from the reason bindgen skipped it."""
    if 'unresolvable on this build' in reason:
        return 'give it an override in re/db/builds/<build>.json, or list it as name@build with a reason'
    if 'no record' in reason:
        return 'correct the name in the core, or add its record with re/tools/binding.py new'
    if 'signature' in reason:
        return 'give the record a signature verified on the KB build (re/tools/binding.py verify)'
    if 'partial' in reason or 'disagree' in reason:
        return 'settle the dispute in the record, then a different verifier writes a new agree row'
    if 'agree' in reason:
        return ('a verifier other than the author checks the record and writes an agree row at its level '
                '(re/tools/binding.py agree)')
    return 'raise the record to L2 (re/PROTOCOL.md §1), then a different verifier writes an agree row at that level'


def check(named, scanned, allow, exports, why, warnings=None):
    """The failures. exports is {build: names that build's set resolves}; why(name, build) says why it does not.
    With a warnings list, a listed name that is exported again goes there instead."""
    bad = []
    for name, files in sorted(named.items()):
        if name in scanned:
            continue
        missing = {b for b, names in exports.items() if name not in names}
        covered, _ = allow.get(name, (frozenset(), ''))
        new = missing - (set(exports) if covered is None else covered)
        if new:
            where = 'every build' if new == set(exports) else ', '.join(sorted(new))
            reasons = sorted({why(name, b) for b in new})
            fixes = '; '.join(sorted({advice(r) for r in reasons}))
            bad.append(f'{name}: asked for by {", ".join(sorted(files))}, not exported on {where}. bindgen skipped it: '
                       f'{"; ".join(reasons)}. Fix: {fixes}')
    for name, (builds, _) in sorted(allow.items()):
        covered = set(exports) if builds is None else set(builds)
        if covered - set(exports):
            bad.append(f'{name}: listed for unknown build(s) {", ".join(sorted(covered - set(exports)))}')
        elif name not in named:
            bad.append(f'{name}: listed but no longer asked for; remove it from core_sites_unexported.txt')
        elif name in scanned:
            bad.append(f'{name}: listed but found by byte pattern; remove it from core_sites_unexported.txt')
        else:
            back = sorted(b for b in covered if name in exports[b])
            if back:
                (bad if warnings is None else warnings).append(f'{name}: listed but exported again on {", ".join(back)}; remove it (or narrow its @build list) '
                           'in core_sites_unexported.txt')
    return bad


def load_bindings():
    sys.path.insert(0, os.path.join(ROOT, 're', 'tools'))
    import bindgen, kb
    reasons = {}
    build, bindings, _, _ = bindgen.load(reasons=reasons)
    kb_name, overlays = bindgen.load_overlays(build)
    exports, unresolvable = {}, {}
    for name, overlay in overlays.items():
        entries = bindgen.build_set(overlay, bindings, name == kb_name)['bindings']
        exports[name] = {e['id'] for e in entries if e['status'] != 'unresolvable'}
        unresolvable.update({(e['id'], name): e['reason'] for e in entries if e['status'] == 'unresolvable'})
    records = {r['name'] for t in ('functions', 'globals') for r in kb.read_table(t)[0]}
    retired = {r['item'][len('retired:'):] for r in kb.read_table('verify')[0] if r['item'].startswith('retired:')}

    def why(name, b):
        if (name, b) in unresolvable:
            return f'unresolvable on this build ({unresolvable[name, b]})'
        if name in reasons:
            return reasons[name]
        if name in retired:
            return 'the record was renamed, so no record holds this name'
        return 'no record in re/db/functions.tsv or globals.tsv holds this name'

    bound = {e['id'] for e in bindings if e['kind'] == 'func' and not e.get('proto')}
    return records | retired, exports, why, bound


def main():
    sources = {}
    for folder, _, files in os.walk(CORE):
        for f in files:
            if f.endswith(SOURCES):
                path = os.path.join(folder, f)
                with open(path) as fh:
                    sources[os.path.relpath(path, ROOT)] = fh.read()
    with open(ALLOW) as f:
        allow = parse_allow(f.read())
    known, exports, why, bound = load_bindings()
    named, scanned = references(sources, known.union(*exports.values()))
    warnings = [] if os.environ.get('CORE_NAMES_CONTRIBUTION') == 'true' else None
    bad = check(named, scanned, allow, exports, why, warnings)
    for w in warnings or []:
        print(f'::warning::{w}. This fails once merged into main.')
    targets = {t for text in sources.values() for t in TARGET.findall(without_comments(text))}
    bad += [f'{n}: a *_TARGET the core resolves by name is not an exported address binding' for n in sorted(targets - bound)]
    if bad:
        print('\n'.join(bad))
        print('\nA guard that asks for a missing name turns itself off in game. After changing a record, run '
              're/tools/bindgen.py. A name that has to stay unexported goes in native/test/core_sites_unexported.txt '
              'with a reason.')
        return 1
    print(f'core names: {len(named)} asked for on {len(exports)} builds, {len(allow)} allowlisted, the rest exported or '
          f'found by byte pattern; {len(targets)} named target(s) exported')
    return 0


if __name__ == '__main__':
    sys.exit(main())
