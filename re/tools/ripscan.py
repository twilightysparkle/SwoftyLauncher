#!/usr/bin/env python3
"""The core's scanned accessors (native/src/core/capacity/rip_scan_logic.hpp) run on an exe or a decrypted image dump,
so the counts a plan expects per build come from the same rule the core applies (lanes/COMMON.md item 5 in the GT3
repo; native/README.md "Capacity relocations").

  ripscan.py count EXE --overlay NAME --target VA [--target VA ...]   confirmed hits per target on that build
  ripscan.py rows EXE --overlay NAME --target VA:OWNER:OFFSET:NAME     TSV rows (field rip) for each confirmed hit
  ripscan.py check TSV EXE --overlay NAME                             the TSV's scan rows for that build hold

count and rows take --section .data1 to run the same rule over the KB .data1 (through the overlay's map), which the core
never scans or patches; rows then have field data1.

The rule: one pass over the build's code section (the KB `.xtls` through the overlay's section map) for every disp32
whose ModRM byte is rip-relative ((modrm & 0xc7) == 0x05) and whose target, taken from the end of the displacement,
lies in [target - 4, target] (0 to 4 immediate bytes may follow it). Each candidate is decoded: inside a .pdata
function by linear decoding from the function's start (the instruction that covers the displacement must use it as its
rip displacement), outside every .pdata function backwards from 1 to 15 bytes before it (every decode that uses those
4 bytes as its rip displacement must end at the same byte, or the candidate is unconfirmed; the hit is the longest of
those decodes, prefixes included). A candidate whose decode
reaches the target is a hit; one whose decode reaches another address is not; an unconfirmed one refuses the plan.

TARGET VAs are on the build being scanned. Needs capstone and numpy (the KB tools' python).
"""
import argparse, csv, json, os, sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)
import bindverify

MAX_INSN = 15


def code_section(img, overlay, kb_name='.xtls'):
    with open(os.path.join(ROOT, 'db', 'builds', f'{overlay}.json')) as f:
        name = json.load(f).get('sections', {}).get(kb_name, kb_name)
    s = img.section_by_name(name)
    if not s:
        sys.exit(f'ripscan.py: {img.path} has no section {name} (overlay {overlay})')
    return s


def candidates(img, sec, targets):
    """(disp VA, target index) for every raw candidate, in address order."""
    lo = sec.va
    n = min(sec.size, img.size - lo)
    buf = np.frombuffer(img.mem, dtype=np.uint8, count=n, offset=lo)
    p = np.nonzero((buf[:-5] & 0xc7) == 0x05)[0] + 1
    p = p[p + 4 <= n]
    d = (buf[p].astype(np.int64) | buf[p + 1].astype(np.int64) << 8 | buf[p + 2].astype(np.int64) << 16
         | buf[p + 3].astype(np.int64) << 24)
    d = np.where(d >= 1 << 31, d - (1 << 32), d)
    base = img.image_base + lo
    x = base + p + 4 + d
    out = []
    for k, t in enumerate(targets):
        for q in p[(x >= t - 4) & (x <= t)]:
            out.append((base + int(q), k))
    out.sort()
    return out


class Decoder:
    def __init__(self, img):
        from capstone import Cs, CS_ARCH_X86, CS_MODE_64
        self.img = img
        self.md = Cs(CS_ARCH_X86, CS_MODE_64)
        self.md.detail = True

    def at(self, va):
        b = self.img.read(va - self.img.image_base, MAX_INSN)
        i = next(self.md.disasm(b, va, count=1), None) if b else None
        if not i:
            return None
        rip = (i.modrm & 0xc7) == 0x05 and i.disp_size == 4
        return {'start': va, 'length': i.size, 'rip': rip, 'disp_offset': i.disp_offset, 'disp': i.disp,
                'text': f'{i.mnemonic} {i.op_str}'}


def confirm(dec, disp_at, target, walk):
    """('hit' | 'other' | 'unconfirmed', insn) for the candidate whose displacement starts at disp_at. `walk` keeps
    the linear decode of the current .pdata function between calls (candidates come in address order)."""
    img = dec.img
    f = img.func_base_of(disp_at - img.image_base)
    if f is not None:
        f += img.image_base
        if walk.get('function') != f or walk['at'] > disp_at:
            walk.update(function=f, at=f, insn=None)
        while True:
            i = walk['insn'] if walk['insn'] and walk['insn']['start'] == walk['at'] else dec.at(walk['at'])
            if not i:
                return 'unconfirmed', None
            walk['insn'] = i
            if walk['at'] + i['length'] > disp_at:
                break
            walk['at'] += i['length']
        if not i['rip'] or i['disp_offset'] != disp_at - i['start']:
            return 'other', i
        return ('hit' if i['start'] + i['length'] + i['disp'] == target else 'other'), i
    found = None
    for k in range(1, MAX_INSN + 1):
        i = dec.at(disp_at - k)
        if not i or not i['rip'] or i['disp_offset'] != k:
            continue
        if found and found['start'] + found['length'] != i['start'] + i['length']:
            return 'unconfirmed', i
        found = i
    if not found:
        return 'other', None
    return ('hit' if found['start'] + found['length'] + found['disp'] == target else 'other'), found


def scan(path, overlay, targets, kb_name='.xtls'):
    img = bindverify.Image(path)
    sec = code_section(img, overlay, kb_name)
    dec = Decoder(img)
    hits = [[] for _ in targets]
    unconfirmed = []
    walk = {}
    for disp_at, k in candidates(img, sec, targets):
        verdict, i = confirm(dec, disp_at, targets[k], walk)
        if verdict == 'hit':
            hits[k].append(i)
        elif verdict == 'unconfirmed':
            unconfirmed.append((disp_at, k))
    return img, hits, unconfirmed


def parse_va(s):
    return int(s, 16)


def cmd_count(a):
    targets = [parse_va(t) for t in a.target]
    img, hits, unconfirmed = scan(a.exe, a.overlay, targets, a.section)
    print(f'{os.path.basename(a.exe)} pe_timestamp {img.stamp} size_of_image 0x{img.size:x} overlay {a.overlay} '
          f'section {code_section(img, a.overlay, a.section).name} (KB {a.section})')
    for t, h in zip(targets, hits):
        print(f'  0x{t:x}: {len(h)} hits')
    for disp_at, k in unconfirmed:
        print(f'  unconfirmed: displacement at 0x{disp_at:x} toward 0x{targets[k]:x}')
    sys.exit(1 if unconfirmed else 0)


def cmd_rows(a):
    specs = [t.split(':') for t in a.target]
    targets = [parse_va(s[0]) for s in specs]
    img, hits, unconfirmed = scan(a.exe, a.overlay, targets, a.section)
    if unconfirmed:
        sys.exit(f'ripscan.py: {len(unconfirmed)} unconfirmed candidates; no rows')
    w = csv.writer(sys.stdout, delimiter='\t', lineterminator='\n')
    for (va, owner, offset, name), h in zip(specs, hits):
        for i in h:
            w.writerow([f'0x{i["start"]:x}', 'rip' if a.section == '.xtls' else 'data1', offset, '', '', img.section_of(i['start'] - img.image_base).name,
                        f'scan:ripscan.py', f'{name} +{offset}: {i["text"]}'])


def cmd_check(a):
    import relocations
    rows = [r for r in relocations.read_rows(a.tsv) if r['field'] == 'scan' and r['site'] == a.overlay]
    if not rows:
        sys.exit(f'ripscan.py: {a.tsv} has no scan row for overlay {a.overlay}')
    targets = [parse_va(r['notes'].split()[0]) for r in rows]
    img, hits, unconfirmed = scan(a.exe, a.overlay, targets)
    bad = len(unconfirmed)
    for r, t, h in zip(rows, targets, hits):
        want = int(r['new'])
        ok = len(h) == want and not unconfirmed
        bad += len(h) != want
        print(f'{"ok  " if ok else "FAIL"} {a.overlay} 0x{t:x} ({r["va"]} +{r["old"]} on the KB build): {len(h)} hits, '
              f'the TSV says {want}')
    sys.exit(1 if bad else 0)


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest='cmd', required=True)
    for name, fn in (('count', cmd_count), ('rows', cmd_rows)):
        c = sub.add_parser(name)
        c.add_argument('exe')
        c.add_argument('--overlay', required=True)
        c.add_argument('--target', action='append', required=True)
        c.add_argument('--section', default='.xtls', choices=('.xtls', '.data1'))
        c.set_defaults(fn=fn)
    c = sub.add_parser('check')
    c.add_argument('tsv')
    c.add_argument('exe')
    c.add_argument('--overlay', required=True)
    c.set_defaults(fn=cmd_check)
    a = p.parse_args(argv)
    a.fn(a)


if __name__ == '__main__':
    main()
