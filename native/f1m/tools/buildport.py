#!/usr/bin/env python3
"""Ports Swofty Std native for F1 Manager 2024 to a game exe: writes its build file, native/f1m/re/db/builds/
<distribution>-<version>.json, from the exe alone, and says what the RE lane still has to find.

    buildport.py port EXE --distribution Steam|Epic --version 1.11.0 [--db DIR] [--out FILE] [--print]
    buildport.py check EXE [--db DIR]     re-reads EXE against its build file: the section map, every row's match and
                                          target, the recorded capabilities (exit 1 when any differ)
    buildport.py kb EXE [--db DIR]        the KB build: every signatures.json row must reproduce on it (its match and
                                          target); writes its `layout`, the profile `port` finds the sections by

The exe is only read, never run, and stays where it is: the tool writes the small JSON file and nothing else.

What it records, per build:
- identity: exe name, SHA-256, size, PE timestamp, image base, the exe's ProductVersion, the distribution and the game
  version the caller names;
- `sections`: each section the rows name on the KB build mapped to this build's name. The protector shuffles section
  names per build (an Epic build has a data section called .udata), so a section is found by its layout instead: the
  KB build's `layout` gives the section's characteristics and its rank by size among the sections with the same
  characteristics; the section with that rank here is the one. It must also hold matches (a section that holds none
  of its rows is replaced by the best one that does, and the tool says so);
- every row, by the same rules the core applies at runtime (src: native/f1m/core/sites.cpp): the row's pattern
  must match exactly once in the mapped section, then resolve (`addr`, `riprel`, `rel32`) to an address inside the
  image, whose `expect` bytes it must hold. A row that does goes in `hints` with the match and target found; the rest
  in `unresolvable` with why. Rows already in the file's `overrides` (the RE lane's, for a row whose pattern changed
  or that has none) are kept as they are and checked, not re-found;
- `capabilities`: for each capability whether every row it needs resolves (sites.py's rule; a row the loader reads
  also needs a target).

Standard library only. Read a game exe only with this tool or another `python3 -I` script kept outside its folder.
"""

import argparse
import hashlib
import json
import mmap
import os
import re
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import sites  # noqa: E402

DEFAULT_DB = os.path.join(os.path.dirname(HERE), 're', 'db')
MEM_READ = 0x40000000
MAX_HITS = 3


class Pe:
    def __init__(self, path):
        self.path = path
        self.file = open(path, 'rb')
        self.map = mmap.mmap(self.file.fileno(), 0, access=mmap.ACCESS_READ)
        m = self.map
        if m[:2] != b'MZ':
            sys.exit(f'buildport.py: {path} is not a PE file')
        pe = struct.unpack_from('<I', m, 0x3c)[0]
        if m[pe:pe + 4] != b'PE\0\0':
            sys.exit(f'buildport.py: {path} has no PE signature')
        count, self.timestamp = struct.unpack_from('<HI', m, pe + 6)
        opt_size = struct.unpack_from('<H', m, pe + 20)[0]
        opt = pe + 24
        if struct.unpack_from('<H', m, opt)[0] != 0x20B:
            sys.exit(f'buildport.py: {path} is not a PE32+ image')
        self.image_base = struct.unpack_from('<Q', m, opt + 24)[0]
        self.image_size = struct.unpack_from('<I', m, opt + 56)[0]
        self.rsrc_rva, self.rsrc_size = struct.unpack_from('<II', m, opt + 112 + 16)
        self.sections = []
        for i in range(count):
            o = opt + opt_size + 40 * i
            name, vsize, va, rsize, raw, _, _, _, _, ch = struct.unpack_from('<8sIIIIIIHHI', m, o)
            self.sections.append({'name': name.rstrip(b'\0').decode('latin1'), 'vsize': vsize, 'va': va,
                                  'rsize': rsize, 'raw': raw, 'ch': ch})
        self.size = len(m)

    def sha256(self):
        h = hashlib.sha256()
        for off in range(0, self.size, 1 << 24):
            h.update(self.map[off:off + (1 << 24)])
        return h.hexdigest()

    def section(self, name):
        found = [s for s in self.sections if s['name'] == name]
        return found[0] if found else None

    def data(self, s):
        return self.map[s['raw']:s['raw'] + min(s['rsize'], s['vsize'])]

    def readable(self, va, n):
        """The section holding rva va..va+n, as the core's section_of sees it (readable sections, virtual size)."""
        for s in self.sections:
            if s['ch'] & MEM_READ and s['va'] <= va and va - s['va'] <= s['vsize'] and s['vsize'] - (va - s['va']) >= n:
                return s
        return None

    def bytes_at(self, va, n):
        """n bytes at rva va as the file has them, or None when they are not stored (virtual size past the raw data)."""
        s = self.readable(va, n)
        if not s:
            return None
        off = va - s['va']
        if off + n > min(s['rsize'], s['vsize']):
            return None
        return self.map[s['raw'] + off:s['raw'] + off + n]

    def file_version(self):
        blob = self.bytes_at(self.rsrc_rva, self.rsrc_size) if self.rsrc_rva else None
        if blob is None:
            return None
        key = 'ProductVersion'.encode('utf-16le') + b'\0\0'
        at = blob.find(key)
        while at >= 0:
            m = re.match(rb'(?:\0\0)*((?:[0-9]\0|\.\0)+)', blob[at + len(key):at + len(key) + 80])
            if m:
                return m.group(1).decode('utf-16le')
            at = blob.find(key, at + 1)
        return None


def classes(pe):
    """{name: {characteristics, rank, rva}} of every section with code in it: rank 1 is the largest (by virtual size)
    of the sections with the same characteristics. Names are not part of the identity."""
    out = {}
    for s in pe.sections:
        same = sorted((t for t in pe.sections if t['ch'] == s['ch']), key=lambda t: -t['vsize'])
        out[s['name']] = {'characteristics': f'{s["ch"]:#010x}', 'rank': same.index(s) + 1, 'rva': f'{s["va"]:#x}'}
    return out


def hexpattern(pattern):
    return [None if t == '??' else int(t, 16) for t in pattern.split()]


class Scanner:
    def __init__(self, data):
        self.data = data

    def compile(self, pattern):
        cells = hexpattern(pattern)
        best, start, run = (0, 0), 0, 0
        for i, c in enumerate(cells + [None]):
            if c is None:
                if run > best[0]:
                    best = (run, start)
                run = 0
            else:
                if run == 0:
                    start = i
                run += 1
        return cells, best[1], best[0]

    def find(self, pattern):
        """(hits, first): how many places the pattern matches (counted up to MAX_HITS) and the first."""
        cells, at, run = self.compile(pattern)
        if run == 0:
            return 0, None
        needle = bytes(cells[at:at + run])
        rx = re.compile(b''.join(b'.' if c is None else re.escape(bytes([c])) for c in cells), re.S)
        hits, first, pos = 0, None, 0
        while hits < MAX_HITS:
            i = self.data.find(needle, pos)
            if i < 0:
                break
            pos = i + 1
            begin = i - at
            if begin < 0 or begin + len(cells) > len(self.data):
                continue
            if rx.match(self.data, begin):
                hits += 1
                first = first if first is not None else begin
        return hits, first


def expect_ok(pe, va, expect):
    want = hexpattern(expect)
    got = pe.bytes_at(va, len(want))
    if got is None:
        return 'unstored'
    return all(w is None or g == w for w, g in zip(want, got))


def resolve(pe, row, match_va):
    """The core's resolve_one on the file: (site, address, why), the addresses as image offsets (rva)."""
    kind, insn, size, anchor = row['resolve'], row['insn'], row['len'], row['anchor']
    if kind == sites.RESOLVE['addr']:
        site = address = match_va + anchor
    elif kind == sites.RESOLVE['riprel']:
        site = match_va + insn
        end = site + size
        raw = pe.bytes_at(site, size) if size >= 5 else None
        if size < 5 or raw is None:
            return site, None, 'its rip-relative instruction does not fit in the image'
        address = end + struct.unpack('<i', pe.bytes_at(end - 4, 4))[0]
    else:
        site = match_va + insn
        op = pe.bytes_at(site, 5)
        if op is None:
            return site, None, 'its call does not fit in the image'
        if op[0] not in (0xE8, 0xE9):
            return site, None, 'the instruction at its site is not a call or jmp'
        address = site + 5 + struct.unpack('<i', op[1:5])[0]
    if not pe.readable(address, 1):
        return site, None, f'its target {pe.image_base + address:#x} is outside the exe\'s image'
    if row['expect']:
        n = len(row['expect'].split())
        if not pe.readable(address, n):
            return site, None, 'its expected bytes run past the image'
        ok = expect_ok(pe, address, row['expect'])
        if ok == 'unstored':
            return site, address, ''
        if not ok:
            return site, None, 'the bytes at its target are not the ones it expects'
    return site, address, ''


def choose_sections(pe, layout, rows, scan):
    """{analysed name: (section dict, note)}: by layout rank, replaced by the best section when none of the rows
    match in it."""
    wanted = sorted({r['section'] for r in rows if r['section']})
    here = {s['name']: s for s in pe.sections}
    ranks = classes(pe)
    out = {}
    for name in wanted:
        profile = layout.get(name)
        if not profile:
            sys.exit(f'buildport.py: the KB build file has no layout for {name}; run `buildport.py kb` on the KB exe')
        fits = [n for n, c in ranks.items() if c['characteristics'] == profile['characteristics'] and c['rank'] == profile['rank']]
        mine = [r for r in rows if r['section'] == name and r['pattern']]
        scores = {}

        def score(sec):
            if sec['name'] not in scores:
                scanner = Scanner(pe.data(sec))
                scores[sec['name']] = sum(1 for r in mine if scanner.find(r['pattern'])[0] == 1)
            return scores[sec['name']]

        chosen, note = (here[fits[0]] if len(fits) == 1 else None), ''
        if chosen is not None and score(chosen) > 0:
            note = f'by layout (characteristics {profile["characteristics"]}, rank {profile["rank"]})'
        else:
            pool = [s for s in pe.sections if s['ch'] & 0x20 and s['vsize'] >= 0x10000]
            best = max(pool, key=score, default=None)
            if not best or score(best) == 0:
                sys.exit(f'buildport.py: no section of this exe holds any of the {name} rows')
            note = (f'the layout pick {chosen["name"] if chosen else "(none)"} holds none of its rows; took {best["name"]}, '
                    f'which holds {score(best)}')
            chosen = best
        out[name] = (chosen, note)
        if chosen['name'] in scores:
            scan[name] = scores[chosen['name']]
    return out


def find_rows(pe, rows, picked, skip):
    """{row id: ('ok', match_rva, site, address) | ('miss', why)} for the rows with a pattern, in their mapped section."""
    results, scanners = {}, {}
    for r in rows:
        if r['pattern'] is None or r['id'] in skip:
            continue
        sec = picked[r['section']][0] if r['section'] else None
        if sec is None:
            results[r['id']] = ('miss', 'its row names no section')
            continue
        if sec['name'] not in scanners:
            scanners[sec['name']] = Scanner(pe.data(sec))
        hits, first = scanners[sec['name']].find(r['pattern'])
        if hits == 0:
            results[r['id']] = ('miss', f'no match in {sec["name"]}')
        elif hits > 1:
            results[r['id']] = ('miss', f'{hits}{"+" if hits >= MAX_HITS else ""} matches in {sec["name"]} (needs exactly one)')
        else:
            match = sec['va'] + first
            site, address, why = resolve(pe, r, match)
            results[r['id']] = ('ok', match, site, address) if not why else ('miss', why)
    return results


def hexa(pe, rva):
    return f'{pe.image_base + rva:#x}'


def port(pe, db, distribution, version, existing, kb_layout):
    sha = pe.sha256()
    ignore = {name for name, doc in sites.build_files(db) if doc['build']['sha256'].lower() == sha}
    sigs, rows, builds, caps, methods, loader_ids = sites.load_all(db, ignore)
    kb = next(b for b in builds if b['kb'])
    layout = kb_layout or kb['doc'].get('layout') or {}
    if sha == kb['sha']:
        sys.exit('buildport.py: this exe is the KB build; use `buildport.py kb` on it')
    scan = {}
    picked = choose_sections(pe, layout, rows, scan)
    sections = {name: sec['name'] for name, (sec, _) in picked.items() if sec['name'] != name}
    mapped = [name for name, (sec, _) in picked.items()]
    kept = (existing or {}).get('overrides', {})
    results = find_rows(pe, rows, picked, set(kept))
    hints, unresolvable = {}, {}
    for rid, res in results.items():
        if res[0] == 'ok':
            _, match, site, address = res
            hints[rid] = {'match': hexa(pe, match), 'target': hexa(pe, address)}
        else:
            unresolvable[rid] = res[1]
    doc = {
        'schema': 1,
        'build': {
            'exe': 'F1Manager24.exe',
            'sha256': sha,
            'size': pe.size,
            'pe_timestamp': pe.timestamp,
            'image_base': f'{pe.image_base:#x}',
            'distribution': distribution,
            'version': version,
            'packed': True,
        },
        'sections': sections,
        'overrides': kept,
        'hints': hints,
        'unresolvable': unresolvable,
    }
    fv = pe.file_version()
    if fv:
        doc['build']['file_version'] = fv
    if existing and existing.get('note'):
        doc['note'] = existing['note']
    probe = {'name': 'new.json', 'sha': sha, 'label': f'{distribution} {version}', 'doc': doc, 'kb': False,
             'sections': sections, 'overrides': {rid: (None, None) for rid in kept}, 'misses': unresolvable,
             'hints': hints}
    targets = sites.sig_targets(sigs)
    avail = sites.availability(probe, caps, rows, loader_ids, targets)
    doc['capabilities'] = {name: not why for name, why in avail.items()}
    ordered = {k: doc[k] for k in ('schema', 'build', 'note', 'sections', 'overrides', 'hints', 'unresolvable',
                                  'capabilities') if k in doc}
    return ordered, avail, picked, results, caps, rows, kept


def report(doc, avail, picked, results, caps, rows, kept, out=sys.stdout):
    b = doc['build']
    p = lambda *a: print(*a, file=out)  # noqa: E731
    p(f'{b["distribution"]} {b["version"]}: {b["exe"]} {b["sha256"]}')
    p(f'  size {b["size"]}, PE timestamp {b["pe_timestamp"]}, image base {b["image_base"]}, ProductVersion '
      f'{b.get("file_version", "(none)")}')
    for name, (sec, note) in picked.items():
        p(f'  section {name} -> {sec["name"]} (va {sec["va"]:#x}, {sec["vsize"]:#x} bytes): {note}')
    total = sum(1 for r in rows if r['pattern'])
    p(f'  rows: {len(doc["hints"])} resolve by pattern, {len(kept)} overrides kept, {len(doc["unresolvable"])} miss, of '
      f'{total}')
    by_cap = {}
    for name, (_, needs) in caps.items():
        for rid in needs:
            if rid in doc['unresolvable']:
                by_cap.setdefault(name, []).append(rid)
    if doc['unresolvable']:
        p('  misses, for an RE pass (row: why):')
        owner = {}
        for name, ids in by_cap.items():
            for rid in ids:
                owner.setdefault(rid, name)
        for rid, why in doc['unresolvable'].items():
            p(f'    {rid} [{owner.get(rid, "-")}]: {why}')
    p('  capabilities:')
    for name, why in avail.items():
        p(f'    {name}: {"available" if not why else "unavailable: " + why}')


def kb_check(pe, db, write):
    sigs, rows, builds, caps, methods, loader_ids = sites.load_all(db)
    kb = next(b for b in builds if b['kb'])
    sha = pe.sha256()
    if sha != kb['sha']:
        sys.exit(f'buildport.py: this exe is {sha}, the KB build is {kb["sha"]}')
    layout = classes(pe)
    wanted = sorted({r['section'] for r in rows if r['section']})
    prof = {name: layout[name] for name in wanted if name in layout}
    picked = {name: (pe.section(name), 'the KB build\'s own') for name in wanted}
    results = find_rows(pe, rows, picked, set())
    sig = {s['id']: s for s in sigs['signatures']}
    bad = 0
    for rid, res in results.items():
        s = sig[rid]
        want_match = sites.number(s['match'], rid) - pe.image_base
        want_target = sites.number(s['target'], rid) - pe.image_base
        if res[0] != 'ok':
            print(f'  {rid}: {res[1]}')
            bad += 1
        elif res[1] != want_match or res[3] != want_target:
            print(f'  {rid}: match {hexa(pe, res[1])} target {hexa(pe, res[3])}, signatures.json has {s["match"]} {s["target"]}')
            bad += 1
    print(f'KB build: {len(results) - bad} of {len(results)} rows reproduce their match and target')
    print('  layout: ' + ', '.join(f'{n} {c["characteristics"]} rank {c["rank"]}' for n, c in prof.items()))
    if write and not bad:
        path = os.path.join(db, 'builds', kb['name'])
        doc = kb['doc']
        doc['layout'] = prof
        with open(path, 'w') as f:
            json.dump(doc, f, indent=1)
            f.write('\n')
        print(f'  wrote layout to {path}')
    return 1 if bad else 0


def check(pe, db):
    sigs, rows, builds, caps, methods, loader_ids = sites.load_all(db)
    sha = pe.sha256()
    mine = next((b for b in builds if b['sha'] == sha), None)
    if not mine:
        print(f'buildport.py: {sha} has no build file in {db}/builds')
        return 1
    if mine['kb']:
        return kb_check(pe, db, False)
    doc, avail, picked, results, caps, rows, kept = port(pe, db, mine['doc']['build']['distribution'],
                                                         mine['doc']['build']['version'], mine['doc'], None)
    same = True
    for key in ('sections', 'hints', 'unresolvable', 'capabilities', 'overrides'):
        if doc.get(key) != mine['doc'].get(key):
            same = False
            old, new = mine['doc'].get(key, {}), doc.get(key, {})
            for k in sorted(set(old) | set(new)):
                if old.get(k) != new.get(k):
                    print(f'  {key}.{k}: file {old.get(k)!r}, exe {new.get(k)!r}')
    for key in ('size', 'pe_timestamp', 'image_base'):
        if doc['build'][key] != mine['doc']['build'].get(key):
            same = False
            print(f'  build.{key}: file {mine["doc"]["build"].get(key)!r}, exe {doc["build"][key]!r}')
    print(f'{mine["label"]}: ' + ('the build file matches the exe' if same else 'the build file and the exe differ'))
    return 0 if same else 1


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    sub = ap.add_subparsers(dest='cmd', required=True)
    for name in ('port', 'check', 'kb'):
        sp = sub.add_parser(name)
        sp.add_argument('exe')
        sp.add_argument('--db', default=DEFAULT_DB)
        if name == 'port':
            sp.add_argument('--distribution', required=True, choices=['Steam', 'Epic'])
            sp.add_argument('--version', required=True)
            sp.add_argument('--out')
            sp.add_argument('--print', action='store_true', help='print the build file, write nothing')
        if name == 'kb':
            sp.add_argument('--no-write', action='store_true')
    args = ap.parse_args()
    pe = Pe(args.exe)
    if args.cmd == 'kb':
        sys.exit(kb_check(pe, args.db, not args.no_write))
    if args.cmd == 'check':
        sys.exit(check(pe, args.db))
    sha = pe.sha256()
    existing = None
    for name, doc in sites.build_files(args.db):
        if doc['build']['sha256'].lower() == sha:
            existing = doc
    doc, avail, picked, results, caps, rows, kept = port(pe, args.db, args.distribution, args.version, existing, None)
    report(doc, avail, picked, results, caps, rows, kept)
    if args.print:
        print(json.dumps(doc, indent=1))
        return
    path = args.out or os.path.join(args.db, 'builds', f'{args.distribution.lower()}-{args.version}.json')
    with open(path, 'w') as f:
        json.dump(doc, f, indent=1)
        f.write('\n')
    print(f'wrote {path}')


if __name__ == '__main__':
    main()
