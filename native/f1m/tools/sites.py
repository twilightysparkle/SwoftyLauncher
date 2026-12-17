#!/usr/bin/env python3
"""Writes sites.h, the table swofty_std.dll is built with, and loader_rows.h, the loader's (version.dll), from
native/f1m/re/db.

From the RE lane's files (import_re.py copies them in):
- signatures.json: the rows. Each has an id, a kind, the section to scan, a pattern of hex bytes and `??`, and how its
  match resolves to the site: `addr` (the match plus its anchor), `riprel` (the rip-relative operand of the
  instruction at `insn`, `len` bytes long) or `rel32` (the target of the call or jmp at `insn`). A `mid` row may name
  the bytes its target starts with (`expect`); `thunk_body` marks a target that is a jmp thunk into `.xtext`.
- builds/*.json: the known builds, by SHA-256. Only on these does the core read anything of the exe. Each names its
  distribution (Steam, Epic) and game version, and maps the analysed build's section names onto its own (`sections`:
  the protector shuffles them per build). The build signatures.json describes is the KB build: every row resolves by
  its pattern. Any other build file must account for every row, in exactly one of: `hints` (the pattern resolves in
  the mapped section; the match and target the port tool found), `overrides` (the row's fields on this build: a new
  pattern, section, resolve, anchor or expect, plus `match` and `target` as found, or just `target` and `expect` for
  a site with no pattern: `target` is then the address the core checks `expect` at) and `unresolvable` (why it does
  not, so the core does not scan for it). A capability is available on a build when every row it needs is in `hints`
  or `overrides`; `capabilities` in the build file records that, and a disagreement stops the build.

The core's own files:
- pending.tsv: rows the core needs that are not found yet (id, notes). A capability or method that needs one is
  unavailable: <id>.
- capabilities.tsv: each capability, the methods that need a session grant (`-` none, `*` all), and the rows it needs,
  with `@<capability>` standing for that capability's rows.
- methods.tsv: rows a single method needs on top of its capability's.
- loader.tsv: rows the loader itself reads before the game starts (row, notes), by their image offset on each known
  build: the KB build's from signatures.json's target, another build's from its override or hint (`target`). The loader checks what it finds there before it writes anything.

A capability or method naming a row neither file has, a malformed pattern or resolve, a rel32 row whose instruction is
not a call or jmp, or a build file that disagrees with signatures.json about the exe stops the build.
"""

import json
import os
import re
import sys

RESOLVE = {'addr': 0, 'riprel': 1, 'rel32': 2}
PATTERN = re.compile(r'(?:[0-9A-Fa-f]{2}|\?\?)(?: (?:[0-9A-Fa-f]{2}|\?\?))*')


def c_string(text):
    if text is None:
        return 'NULL'
    return '"' + text.replace('\\', '\\\\').replace('"', '\\"') + '"'


def number(value, what):
    if isinstance(value, int):
        return value
    try:
        return int(str(value), 0)
    except ValueError:
        sys.exit(f'sites.py: {what} {value!r} is not a number')


def tsv(path):
    lines = [line.rstrip('\n') for line in open(path)][1:]
    return [line.split('\t') for line in lines if line.strip()]


def parse_row(rid, s):
    pattern = s.get('pattern')
    if pattern is None or not PATTERN.fullmatch(pattern):
        sys.exit(f'sites.py: row {rid}: pattern {pattern!r} is not hex bytes and ??')
    resolve = s.get('resolve', {'kind': 'addr'})
    kind = resolve.get('kind')
    if kind not in RESOLVE:
        sys.exit(f'sites.py: row {rid}: resolve {kind!r} is not one of {", ".join(RESOLVE)}')
    insn = number(resolve.get('insn', 0), f'row {rid} insn')
    size = number(resolve.get('len', 5 if kind == 'rel32' else 0), f'row {rid} len')
    anchor = number(s.get('anchor', 0), f'row {rid} anchor')
    cells = pattern.split()
    if kind != 'addr' and not 0 <= insn < len(cells):
        sys.exit(f'sites.py: row {rid}: its instruction at +{insn:#x} is outside its pattern')
    if kind == 'rel32' and cells[insn] not in ('E8', 'E9', 'e8', 'e9'):
        sys.exit(f'sites.py: row {rid}: rel32 at +{insn:#x} is {cells[insn]}, not a call or jmp')
    if kind == 'riprel' and size < 5:
        sys.exit(f'sites.py: row {rid}: a rip-relative instruction of {size} bytes')
    expect = s.get('expect')
    if expect is not None and not PATTERN.fullmatch(expect):
        sys.exit(f'sites.py: row {rid}: expect {expect!r} is not hex bytes')
    return {'id': rid, 'kind': s.get('kind', 'func_start'), 'section': s.get('section'), 'pattern': pattern,
            'resolve': RESOLVE[kind], 'insn': insn, 'len': size, 'anchor': anchor, 'expect': expect,
            'thunk': 1 if s.get('thunk_body') else 0}


def pending_row(rid):
    return {'id': rid, 'kind': 'pending', 'section': None, 'pattern': None, 'resolve': 0, 'insn': 0, 'len': 0,
            'anchor': 0, 'expect': None, 'thunk': 0}


def load_sigs(db):
    return json.load(open(os.path.join(db, 'signatures.json')))


def load_rows(db):
    sigs = load_sigs(db)
    rows = [parse_row(s['id'], s) for s in sigs['signatures']]
    pending = os.path.join(db, 'pending.tsv')
    rows += [pending_row(cells[0]) for cells in tsv(pending)] if os.path.exists(pending) else []
    ids = [r['id'] for r in rows]
    for rid in ids:
        if ids.count(rid) > 1:
            sys.exit(f'sites.py: row {rid} is in signatures.json or pending.tsv twice')
    return sigs.get('build', {}), rows


def build_files(db, ignore=()):
    folder = os.path.join(db, 'builds')
    return [(name, json.load(open(os.path.join(folder, name)))) for name in sorted(os.listdir(folder))
            if name.endswith('.json') and name not in ignore]


def build_version(name, b):
    stem = name[:-5]
    return b.get('version') or (stem.split('-', 1)[1] if '-' in stem else stem)


def build_label(name, b):
    return f'{b.get("distribution", "unknown")} {build_version(name, b)}'


def is_kb(exe, b):
    return bool(exe.get('sha256')) and exe['sha256'].lower() == b['sha256'].lower()


def hexnum(value, what):
    n = number(value, what)
    if n < 0:
        sys.exit(f'sites.py: {what} {value!r} is negative')
    return n


def load_builds(db, exe, rows, sigs, ignore=()):
    """The known builds: {name, sha, label, doc, kb, sections, overrides, misses, hints, rows} each, checked against
    the rows."""
    by_id = {r['id']: r for r in rows}
    pending = {r['id'] for r in rows if r['pattern'] is None}
    sig_by_id = {s['id']: s for s in sigs['signatures']}
    layout_names = {r['section'] for r in rows if r['section']}
    builds, seen = [], set()
    for name, doc in build_files(db, ignore):
        b = doc['build']
        sha = b['sha256'].lower()
        if sha in seen:
            sys.exit(f'sites.py: builds/{name} repeats a SHA-256 another build file has')
        seen.add(sha)
        kb = is_kb(exe, b)
        if kb:
            for key in ('size', 'image_base'):
                if key in exe and key in b and exe[key] != b[key]:
                    sys.exit(f'sites.py: builds/{name} and signatures.json disagree about the exe\'s {key}')
        if not b.get('distribution'):
            sys.exit(f'sites.py: builds/{name} names no distribution')
        sections = doc.get('sections', {})
        for frm, to in sections.items():
            if frm not in layout_names or not isinstance(to, str) or not to:
                sys.exit(f'sites.py: builds/{name}: sections {frm!r} -> {to!r}: the rows scan only '
                         f'{", ".join(sorted(layout_names))}, each mapped to a section name')
        overrides = {}
        for rid, o in doc.get('overrides', {}).items():
            if rid not in by_id or rid in pending:
                sys.exit(f'sites.py: builds/{name}: override of {rid}, which is not a row with a signature')
            if 'pattern' in o:
                merged = dict(sig_by_id[rid])
                for key in ('pattern', 'section', 'anchor', 'resolve', 'expect', 'thunk_body', 'kind'):
                    if key in o:
                        merged[key] = o[key]
                overrides[rid] = (parse_row(rid, merged), None)
            else:
                expect = o.get('expect')
                if 'target' not in o or not expect or not PATTERN.fullmatch(expect) or '??' in expect or len(expect.split()) < 4:
                    sys.exit(f'sites.py: builds/{name}: override of {rid} has neither a pattern nor a target with at '
                             f'least 4 expected bytes')
                base = hexnum(b.get('image_base', exe.get('image_base')), f'builds/{name} image_base')
                rva = hexnum(o['target'], f'builds/{name} {rid} target') - base
                if not 0 < rva < 1 << 32:
                    sys.exit(f'sites.py: builds/{name}: {rid} target {o["target"]} is not in the image')
                row = pending_row(rid)
                row['expect'] = expect
                row['kind'] = by_id[rid]['kind']
                overrides[rid] = (row, rva)
        misses = dict(doc.get('unresolvable', {}))
        hints = dict(doc.get('hints', {}))
        for rid in list(misses) + list(hints):
            if rid not in by_id or rid in pending:
                sys.exit(f'sites.py: builds/{name}: {rid} is not a row with a signature')
        groups = {'overrides': overrides, 'unresolvable': misses, 'hints': hints}
        for rid in by_id:
            if rid in pending:
                continue
            where = [g for g, d in groups.items() if rid in d]
            if kb:
                if where:
                    sys.exit(f'sites.py: builds/{name} is the KB build; row {rid} is in {where[0]}')
            elif len(where) != 1:
                sys.exit(f'sites.py: builds/{name}: row {rid} must be in exactly one of hints, overrides and '
                         f'unresolvable, it is in {", ".join(where) or "none"}')
        builds.append({'name': name, 'sha': sha, 'label': build_label(name, b), 'doc': doc, 'kb': kb,
                       'sections': sections, 'overrides': overrides, 'misses': misses, 'hints': hints})
    if not any(b['kb'] for b in builds):
        sys.exit('sites.py: no build file is the build signatures.json describes')
    return builds


def row_ok(build, rid, pending):
    if rid in pending:
        return False
    return build['kb'] or rid in build['overrides'] or rid in build['hints']


def target_of(build, rid, sigs_target):
    """The row's target on the build as an absolute address, or None: the KB build's from signatures.json, any other's
    from its override or hint."""
    if build['kb']:
        return number(sigs_target[rid], f'row {rid} target') if sigs_target.get(rid) else None
    o = build['doc'].get('overrides', {}).get(rid) or build['hints'].get(rid) or {}
    return number(o['target'], f'builds/{build["name"]} {rid} target') if o.get('target') else None


def load_caps(db, ids):
    caps = {}
    for name, session, needs, *_ in tsv(os.path.join(db, 'capabilities.tsv')):
        expanded = []
        for need in needs.split(','):
            need = need.strip()
            if need.startswith('@'):
                if need[1:] not in caps:
                    sys.exit(f'sites.py: {name} names @{need[1:]}, which comes later or does not exist')
                expanded += caps[need[1:]][1]
            elif need not in ids:
                sys.exit(f'sites.py: {name} needs row {need}, which neither signatures.json nor pending.tsv has')
            else:
                expanded.append(need)
        caps[name] = (session, list(dict.fromkeys(expanded)))
    methods = []
    path = os.path.join(db, 'methods.tsv')
    for cap, method, needs, *_ in tsv(path) if os.path.exists(path) else []:
        if cap not in caps:
            sys.exit(f'sites.py: methods.tsv names the capability {cap}, which capabilities.tsv lacks')
        rows = [n.strip() for n in needs.split(',') if n.strip()]
        for row in rows:
            if row not in ids:
                sys.exit(f'sites.py: {cap}.{method} needs row {row}, which neither signatures.json nor pending.tsv has')
        methods.append((cap, method, rows))
    return caps, methods


def loader_row_ids(db):
    path = os.path.join(db, 'loader.tsv')
    return [cells[0] for cells in tsv(path)] if os.path.exists(path) else []


def availability(build, caps, rows, loader_ids, sigs_target):
    """{capability: reason or ''} on the build, from its rows alone: a capability needs every one of its rows to
    resolve on the build (pending rows never do), and a row the loader reads (loader.tsv) needs a target on it. The
    reason is the first row that fails."""
    pending = {r['id'] for r in rows if r['pattern'] is None}
    out = {}
    for name, (_, needs) in caps.items():
        out[name] = ''
        for rid in needs:
            if not row_ok(build, rid, pending) or (rid in loader_ids and target_of(build, rid, sigs_target) is None):
                out[name] = rid
                break
    return out


def site_text(r):
    return (f'{{{c_string(r["id"])}, {c_string(r["kind"])}, {c_string(r["section"])}, {c_string(r["pattern"])}, '
            f'{r["resolve"]}, {r["insn"]}, {r["len"]}, {r["anchor"]}, {c_string(r["expect"])}, {r["thunk"]}}}')


def render(builds, rows, caps, methods):
    text = ['/* Generated by native/f1m/tools/sites.py from native/f1m/re/db; do not edit. */', '#pragma once', '',
            '/* How a row\'s match resolves to its site: the match plus its anchor, the rip-relative operand of the',
            '   instruction at insn (len bytes), or the target of the call or jmp at insn. */',
            'enum { SWOFTY_F1M_RESOLVE_ADDR = 0, SWOFTY_F1M_RESOLVE_RIPREL = 1, SWOFTY_F1M_RESOLVE_REL32 = 2 };', '',
            '/* A row of pending.tsv has no pattern: not found yet. */',
            'typedef struct {', '    const char *id, *kind, *section, *pattern;', '    int resolve, insn, len, anchor;',
            '    const char *expect;', '    int thunk;', '} SwoftyF1mSiteRow;', '',
            'typedef struct {', '    const char *name, *session, *rows;', '} SwoftyF1mCapRow;', '',
            'typedef struct {', '    const char *capability, *method, *rows;', '} SwoftyF1mMethodRow;', '',
            '/* A section the rows name on the analysed build, as this build calls it. */',
            'typedef struct {', '    const char *from, *to;', '} SwoftyF1mSectionMap;', '',
            '/* A row as this build has it: the analysed row with the build file\'s fields over it. A row with no pattern',
            '   and a target_rva is checked at that image offset against its expect bytes, with no scan. */',
            'typedef struct {', '    SwoftyF1mSiteRow row;', '    unsigned target_rva;', '} SwoftyF1mRowOverride;', '',
            '/* A row known not to resolve on this build, and why: it is not scanned for. */',
            'typedef struct {', '    const char *row, *why;', '} SwoftyF1mRowMiss;', '',
            'typedef struct {', '    const char *sha256, *name;', '    const SwoftyF1mSectionMap *sections;', '    int section_count;',
            '    const SwoftyF1mRowOverride *overrides;', '    int override_count;', '    const SwoftyF1mRowMiss *misses;',
            '    int miss_count;', '    unsigned image_size;', '    unsigned pe_timestamp;', '} SwoftyF1mKnownBuild;', '']
    for i, b in enumerate(builds):
        text.append(f'static const SwoftyF1mSectionMap SWOFTY_F1M_B{i}_SECTIONS[] = {{')
        text += [f'    {{{c_string(f)}, {c_string(t)}}},' for f, t in b['sections'].items()] or ['    {NULL, NULL},']
        text += ['};', f'static const SwoftyF1mRowOverride SWOFTY_F1M_B{i}_OVERRIDES[] = {{']
        text += [f'    {{{site_text(r)}, {rva or 0}u}},' for r, rva in b['overrides'].values()] or [
            '    {{NULL, NULL, NULL, NULL, 0, 0, 0, 0, NULL, 0}, 0u},']
        text += ['};', f'static const SwoftyF1mRowMiss SWOFTY_F1M_B{i}_MISSES[] = {{']
        text += [f'    {{{c_string(rid)}, {c_string(why)}}},' for rid, why in b['misses'].items()] or ['    {NULL, NULL},']
        text += ['};', '']
    text.append('static const SwoftyF1mKnownBuild SWOFTY_F1M_KNOWN_BUILDS[] = {')
    for i, b in enumerate(builds):
        text.append(f'    {{{c_string(b["sha"])}, {c_string(b["label"])}, SWOFTY_F1M_B{i}_SECTIONS, {len(b["sections"])}, '
                    f'SWOFTY_F1M_B{i}_OVERRIDES, {len(b["overrides"])}, SWOFTY_F1M_B{i}_MISSES, {len(b["misses"])}, '
                    f'{b["doc"]["build"].get("size_of_image", 0)}u, {b["doc"]["build"]["pe_timestamp"]}u}},')
    text += ['};', '', 'static const SwoftyF1mSiteRow SWOFTY_F1M_SITE_ROWS[] = {']
    text += [f'    {site_text(r)},' for r in rows]
    text += ['};', '', 'static const SwoftyF1mCapRow SWOFTY_F1M_CAP_ROWS[] = {']
    text += [f'    {{{c_string(name)}, {c_string(session)}, {c_string(",".join(needs))}}},' for name, (session, needs) in caps.items()]
    text += ['};', '', 'static const SwoftyF1mMethodRow SWOFTY_F1M_METHOD_ROWS[] = {']
    text += [f'    {{{c_string(cap)}, {c_string(method)}, {c_string(",".join(needs))}}},' for cap, method, needs in methods]
    if not methods:
        text.append('    {NULL, NULL, NULL},')
    text += ['};', '']
    return '\n'.join(text)


def sig_targets(sigs):
    return {s['id']: s.get('target') for s in sigs['signatures']}


def check_capabilities(builds, caps, rows, loader_ids, sigs):
    targets = sig_targets(sigs)
    for b in builds:
        got = availability(b, caps, rows, loader_ids, targets)
        recorded = b['doc'].get('capabilities')
        if recorded is None:
            if not b['kb']:
                sys.exit(f'sites.py: builds/{b["name"]} records no capabilities; run buildport.py to write them')
            continue
        want = {name: not why for name, why in got.items()}
        if recorded != want:
            diff = sorted(n for n in set(want) | set(recorded) if want.get(n) != recorded.get(n))
            sys.exit(f'sites.py: builds/{b["name"]} records capabilities that its rows do not give ({", ".join(diff)}); '
                     f'run buildport.py to rewrite them')


def load_loader_rows(db, builds, sigs, loader_ids):
    targets = sig_targets(sigs)
    exe = sigs.get('build', {})
    out = []
    for rid in loader_ids:
        if rid not in targets:
            sys.exit(f'sites.py: loader.tsv names row {rid}, which signatures.json lacks')
        for b in builds:
            target = target_of(b, rid, targets)
            if target is None:
                continue
            base = number(b['doc']['build'].get('image_base', exe.get('image_base')), f'builds/{b["name"]} image_base')
            rva = target - base
            if not 0 < rva < 1 << 32:
                sys.exit(f'sites.py: row {rid} on builds/{b["name"]}: {target:#x} is not in the image')
            out.append((b['sha'], rid, rva))
    return out


def render_loader(rows):
    text = ['/* Generated by native/f1m/tools/sites.py from native/f1m/re/db (loader.tsv); do not edit. */', '#pragma once',
            '#include "track_slots.h"', '', 'static const SwoftyF1mLoaderRow SWOFTY_F1M_LOADER_ROWS[] = {']
    text += [f'    {{{c_string(sha)}, {c_string(rid)}, {rva:#x}u}},' for sha, rid, rva in rows]
    if not rows:
        text.append('    {"", "", 0u},')
    text += ['};', '']
    return '\n'.join(text)


def load_all(db, ignore=()):
    sigs = load_sigs(db)
    exe, rows = load_rows(db)
    builds = load_builds(db, exe, rows, sigs, ignore)
    caps, methods = load_caps(db, {r['id'] for r in rows})
    loader_ids = loader_row_ids(db)
    check_capabilities(builds, caps, rows, loader_ids, sigs)
    return sigs, rows, builds, caps, methods, loader_ids


def put(out, text):
    try:
        if open(out).read() == text:
            return
    except OSError:
        pass
    with open(out, 'w') as f:
        f.write(text)


def write(db, out, loader_out=None):
    sigs, rows, builds, caps, methods, loader_ids = load_all(db)
    put(out, render(builds, rows, caps, methods))
    if loader_out:
        put(loader_out, render_loader(load_loader_rows(db, builds, sigs, loader_ids)))
    return len(rows)


def main():
    if len(sys.argv) not in (3, 4):
        sys.exit('usage: sites.py <re/db> <out sites.h> [<out loader_rows.h>]')
    write(*sys.argv[1:])


if __name__ == '__main__':
    main()
