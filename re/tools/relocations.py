#!/usr/bin/env python3
"""Accessor lists for the core's capacity relocation plans (native/src/core/capacity, native/README.md "Capacity
relocations"): one TSV per plan, re/db/relocations/<plan>.tsv.

  relocations.py census LOG [--exe EXE] [--kb KB_EXE] [--watch NAME]    rows from a field census in a loader.log
  relocations.py check TSV [--kb KB_EXE]                                 every row against the KB build
  relocations.py emit TSV                                                the plan's C++ accessor table
  relocations.py register TSV --agent A --subsystem S --prefix P [--used-by FILE] [--dry-run]
                                                                         a KB site binding for each row without one
  relocations.py fsites TSV --image NAME=PATH... [--kb KB_EXE]          the fsite rows of every function-scoped row
  relocations.py overlaps TSV... [--kb KB_EXE]                           rows of different plans that patch the same bytes

Columns: va (the instruction on the KB build), field (disp, disp8, rip, imm; `indirect` from the census when the
instruction reaches the field through a pointer it computed, which needs reading), old (the value on the KB build,
hex: the displacement, the rip target's offset from the owner, or the immediate), new (blank to derive, or an
expression in VEHICLES), site (the binding name once registered), section, evidence, notes.

Extension table rows (lanes/COMMON.md item 11; native/README.md "Capacity relocations") name the site of a table whose
ids past its stock capacity live in the owner's extension: `ext_count` (a displacement of the game's count, old = the
count's offset), `ext_index` (an imul by the stride, old = the stride), `ext_scaled` (one indexed memory operand, old =
its displacement inside the stock table, the index an id or a byte offset) and `ext_step` (a walk's `add p, stride` or
`lea p, [p + stride]`, old = the stride). A step stub moves a pointer only at a stock end that holds its own owner's
tag, so an ext_step row's notes name the instruction that points the walk at its owner, `walk start 0x<va>`, an
instruction before the step in the same code, which a reviewer reads to see the walk stays in one owner. An ext_scaled
row whose instruction's displacement is not the table offset (its base register already holds owner + part of it, as
`mov rdx, [rbx + rcx]` after `lea rbx, [rsi + 0xb0]`) gives that displacement as `new` and names the instruction that
supplies the rest in its notes, `table via 0x<va>`, an instruction near it in the same code.

Plans patch code independently, so `overlaps` takes the TSVs of every plan that may apply together and fails when two
plans patch the same bytes on the KB build, or when a hooked span of one plan (the instructions the 5-byte jump of a
disp8, imm_wide or extension stub covers) holds another of its accessors. A `hook` row (va = the instruction a hook of
the plan starts at, its ready hook or one its finish installs; old and new blank) is not an accessor: check wants it to
decode in .xtls, emit and fsites skip it, and overlaps treats the bytes its jump covers as hooked. The core refuses a
plan the same way at run time on every build (`cap::hooked::overlap` in native/src/core/capacity/hooked_logic.hpp; a
finish registers its hooks with `cap::claim_hook`).

Function-scoped rows (lanes/COMMON.md "Shared mechanisms" item 7 in the GT3 repo): a KB row whose site is
`<FunctionBinding>+0x<offset>` (the instruction's offset in that function on the KB build) is placed through the
function's binding, and has one row per other build with field `fsite`: `va` = the KB row's va, `old` = the offset on
that build, `new` = the instruction's bytes there (hex), `site` = the build overlay (steam-26566308, ea, ea-1-0-145).
`fsites` makes them: it finds the function on each named image by its own bytes (rip displacements and branch targets
masked; copies of the same code are told apart by their order on the KB build), decodes it, lines its instructions up
with the KB's and takes the one at the same place, which must have the same bytes. `check --image NAME=PATH` checks
them again on that image: the offset starts an instruction of the function's decode and holds the bytes.

Rows a plan finds by scan (lanes/COMMON.md item 5, re/tools/ripscan.py) are listed but never registered or emitted:
`rip` rows whose evidence starts with scan: (the KB build's hits), `scan` rows (va the owner global on the KB build,
old the offset, new the count expected on the build that `site` names by its overlay, notes starting with the target
on that build), `data1` rows (.data1 instructions toward the owner, which nothing patches) and `write` rows (the
instructions that write the owner, with what keeps a moved owner's old copy current).

`census` reads `[census] <name> +0x<offset> <kind> at 0x<rip> (F1_25.exe+0x<rva>), <n> hits so far` lines. With --exe
naming the build the census ran on (1.0.145 on the test box) each instruction is found on the KB build by a unique
pattern made around it; without it the addresses are taken as KB addresses. KB_EXE defaults to $SWOFTY_STEAM_EXE.
"""
import argparse, csv, os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import bindverify

COLUMNS = ['va', 'field', 'old', 'new', 'site', 'section', 'evidence', 'notes']
FIELDS = ('disp', 'disp8', 'rip', 'imm', 'imm_wide', 'indirect', 'ext_count', 'ext_index', 'ext_scaled', 'ext_step')
WALK_START = re.compile(r'\bwalk start (0x[0-9a-f]+)\b')
WALK_REACH = 0x1000
TABLE_VIA = re.compile(r'\btable via (0x[0-9a-f]+)\b')
LISTED = ('scan', 'data1', 'write', 'hook')
HOOKED = ('disp8', 'imm_wide', 'ext_index', 'ext_scaled', 'ext_step')
JUMP = 5
OVERLAY_DIR = os.path.join(os.path.dirname(HERE), 'db', 'builds')
OVERLAYS = {'steam-26566308': 'steam_1_0_145', 'ea': 'ea', 'ea-1-0-145': 'ea_1_0_145'}
FN_SITE = re.compile(r'^([A-Za-z_][A-Za-z0-9_]*)\+0x([0-9a-f]+)$')
MAX_INSTRUCTION = 15
LINE = re.compile(r'\[census\] (\S+) \+0x([0-9a-f]+) (\S+) at 0x([0-9a-f]+) \(([^+]+)\+0x([0-9a-f]+)\), (\d+) hits')
EXE_NAME = 'F1_25.exe'


class Exe:
    """An exe as the game maps it, addressed by VA."""

    def __init__(self, path):
        self.path = path
        self.img = bindverify.Image(path)
        self.base = self.img.image_base

    def read(self, va, n):
        return self.img.read(va - self.base, n)

    def sec_of(self, va):
        s = self.img.section_of(va - self.base)
        return s.name if s else None


def kb_exe(path):
    path = path or os.environ.get('SWOFTY_STEAM_EXE')
    if not path:
        sys.exit('relocations.py: name the KB build with --kb or $SWOFTY_STEAM_EXE')
    return Exe(path)


def insn(exe, va):
    from capstone import Cs, CS_ARCH_X86, CS_MODE_64
    md = Cs(CS_ARCH_X86, CS_MODE_64)
    md.detail = True
    b = exe.read(va, 16)
    return next(md.disasm(b, va, count=1), None) if b else None


def mem_operands(i):
    """(disp, rip-relative, indexed, size) for each memory operand."""
    from capstone.x86 import X86_OP_MEM, X86_REG_RIP, X86_REG_INVALID
    return [(op.mem.disp, op.mem.base == X86_REG_RIP, op.mem.index != X86_REG_INVALID, op.size)
            for op in i.operands if op.type == X86_OP_MEM]


def disp_size(i):
    """The displacement's size in bytes. In 64-bit code it follows ModRM.mod alone, which capstone 5 does not do for
    some VEX forms with an implied 66 prefix (vmovd [rcx+rax+0x80], xmm0 comes back as a 2-byte displacement)."""
    if i.modrm is not None and i.modrm >> 6 == 1:
        return 1
    if i.modrm is not None and i.modrm >> 6 == 2:
        return 4
    return i.disp_size


def classify(i, offset):
    """(field, old) for an instruction the census saw touch owner+offset: a displacement that reaches the offset by
    itself, or as the start of an indexed table; anything else reaches it through a computed pointer."""
    mems = mem_operands(i)
    if any(rip for _, rip, _, _ in mems):
        return 'rip', offset
    for disp, _, indexed, size in mems:
        if disp <= offset < disp + max(size, 1) or (indexed and 0 < disp <= offset):
            return ('disp' if disp_size(i) == 4 else 'disp8'), disp
    return 'indirect', mems[0][0] if mems else 0


def to_kb(run, kb, va):
    """The KB address of the instruction at va on the run's build: a unique pattern around it, found once on the KB.
    Needs sigcheck's numpy and pefile."""
    import sigcheck
    cand = sigcheck.make(run, va, 'mid')
    if not cand:
        return None
    pat = sigcheck.parse_pattern(cand['pattern'])
    hits = []
    for name, sva, vs, ro, rs in kb.secs:
        if rs and name in ('.xtls', '.data1', '.text', '.tls$', '.trace'):
            hits += sigcheck.find_all(kb, name, pat, limit=2)
    if len(hits) != 1:
        return None
    return hits[0] + int(cand['anchor'], 16)


def fn_site(r):
    """(function binding, offset on the KB build) of a function-scoped row, else None."""
    m = FN_SITE.match(r.get('site') or '')
    return (m.group(1), int(m.group(2), 16)) if m else None


def disasm(exe, va, n):
    from capstone import Cs, CS_ARCH_X86, CS_MODE_64
    md = Cs(CS_ARCH_X86, CS_MODE_64)
    md.detail = True
    return list(md.disasm(exe.read(va, n) or b'', va))


def masked(i):
    """The instruction's bytes, its rip displacement and its branch or call target as None (they differ per build)."""
    b = list(i.bytes)
    if i.modrm is not None and i.disp_size == 4 and (i.modrm & 0xc7) == 0x05:
        b[i.disp_offset:i.disp_offset + 4] = [None] * 4
    if i.imm_size == 4 and (i.mnemonic.startswith('j') or i.mnemonic == 'call'):
        b[i.imm_offset:i.imm_offset + 4] = [None] * 4
    return tuple(b)


def code_hits(exe, xs, n):
    """Where the first n bytes of instructions xs, masked, stand in the exe's code section (its largest executable,
    not writable one: .xtls on the KB build, renamed on the others)."""
    pat, size = b'', 0
    for i in xs:
        pat += b''.join(b'.' if c is None else re.escape(bytes([c])) for c in masked(i))
        size += i.size
        if size >= n:
            break
    code = [sec for sec in exe.img.sections if sec.flags & bindverify.SCN_EXECUTE and not sec.flags & bindverify.SCN_WRITE]
    if not code:
        return []
    sec = max(code, key=lambda sec: sec.size)
    return [exe.base + m.start() for m in re.compile(pat, re.S).finditer(exe.img.mem, sec.va, sec.va + sec.size)]


class KbFunction:
    """A KB function as .pdata bounds it, decoded. A leaf function has no .pdata entry: a start outside every .pdata
    function runs to the next .pdata start, and is taken when that decode returns."""

    def __init__(self, kb, start):
        import bisect
        rva = start - kb.base
        starts, ends = kb.img.pdata()
        k = starts.index(rva) if rva in starts else -1
        end = kb.base + ends[k] if k >= 0 else start
        if k < 0:
            n = bisect.bisect_right(starts, rva)
            inside = n > 0 and starts[n - 1] <= rva < ends[n - 1]
            if not inside and n < len(starts):
                end = kb.base + starts[n]
        self.start, self.end = start, end
        self.insns = disasm(kb, start, end - start) if end > start else []
        self.ok = k >= 0 or any(i.mnemonic == 'ret' for i in self.insns)
        if not self.ok:
            self.insns = []
        self.index = {i.address: n for n, i in enumerate(self.insns)}


def kb_function(cache, kb, start):
    if start not in cache:
        cache[start] = KbFunction(kb, start)
    return cache[start]


def find_function(exe, kb, f):
    """The start of KB function f on another build's exe: its own masked bytes found once (or, for code the KB holds
    more than once, the copy at the same position in the order), or None."""
    hits = []
    for n in (32, 64, 128, 256):
        hits = code_hits(exe, f.insns, n)
        if len(hits) <= 1:
            break
    if len(hits) == 1:
        return hits[0]
    if hits:
        kb_hits = code_hits(kb, f.insns, 256)
        if len(kb_hits) == len(hits) and f.start in kb_hits:
            return hits[kb_hits.index(f.start)]
    return None


def line_up(f, ys):
    """KB instruction index -> index in ys, by the longest runs of equal masked instructions."""
    import difflib
    sm = difflib.SequenceMatcher(None, [masked(i) for i in f.insns], [masked(i) for i in ys], autojunk=False)
    m = {}
    for a, b, size in sm.get_matching_blocks():
        for j in range(size):
            m[a + j] = b + j
    return m


def images(specs):
    out = {}
    for spec in specs or []:
        name, _, path = spec.partition('=')
        if name not in OVERLAYS or not path:
            sys.exit(f'relocations.py: --image takes NAME=PATH with NAME one of {", ".join(OVERLAYS)}')
        out[name] = Exe(path)
    return out


def read_rows(path):
    with open(path, newline='') as f:
        rows = list(csv.DictReader(f, delimiter='\t'))
    for r in rows:
        for c in COLUMNS:
            r.setdefault(c, '')
    return rows


def write_rows(rows, out):
    w = csv.DictWriter(out, COLUMNS, delimiter='\t', lineterminator='\n', extrasaction='ignore')
    w.writeheader()
    for r in rows:
        w.writerow(r)


def cmd_census(a):
    kb = kb_exe(a.kb)
    if a.exe:
        import sigcheck
        run, kb_scan = sigcheck.Image(a.exe), sigcheck.Image(kb.path)
    seen, rows = {}, []
    for line in open(a.log, errors='replace'):
        m = LINE.search(line)
        if not m or (a.watch and m.group(1) != a.watch) or m.group(5) != EXE_NAME:
            continue
        name, offset, kind, rip, hits = m.group(1), int(m.group(2), 16), m.group(3), int(m.group(4), 16), int(m.group(7))
        key = (name, rip, offset)
        if key in seen:
            continue
        seen[key] = True
        va = to_kb(run, kb_scan, rip) if a.exe else rip
        if va is None:
            rows.append({'va': '', 'field': '', 'old': '', 'section': '', 'evidence': f'census:{a.run_id}',
                         'notes': f'{name} +0x{offset:x} {kind} at run 0x{rip:x}: no unique KB match'})
            continue
        i = insn(kb, va)
        if not i:
            continue
        field, old = classify(i, offset)
        rows.append({'va': f'0x{va:x}', 'field': field, 'old': f'0x{old:x}' if old >= 0 else f'-0x{-old:x}',
                     'section': kb.sec_of(va) or '', 'evidence': f'census:{a.run_id}',
                     'notes': f'{name} +0x{offset:x} {kind}, {i.mnemonic} {i.op_str}, {hits} hits'})
    rows.sort(key=lambda r: (r['va'] == '', int(r['va'], 16) if r['va'] else 0))
    write_rows(rows, sys.stdout)


def check_fsite(r, parents, seen, imgs, kb, funcs, starts):
    """Why an fsite row is wrong, or None."""
    parent = parents.get(r['va'])
    if not parent:
        return 'no function-scoped row of this va'
    if r['site'] not in OVERLAYS:
        return f'site {r["site"]!r} is not a build overlay ({", ".join(OVERLAYS)})'
    if (r['va'], r['site']) in seen:
        return f'a second row for {r["site"]}'
    seen.add((r['va'], r['site']))
    try:
        off = int(r['old'], 16)
        want = bytes.fromhex(r['new'])
    except ValueError:
        return 'old is not a hex offset or new is not hex bytes'
    if not 0 < len(want) <= MAX_INSTRUCTION:
        return f'{len(want)} bytes are not one instruction'
    exe = imgs.get(r['site'])
    if not exe or r['notes'].startswith('by hand'):
        return None
    va = int(r['va'], 16)
    f = kb_function(funcs, kb, va - fn_site(parent)[1])
    key = (r['site'], f.start)
    if key not in starts:
        s0 = find_function(exe, kb, f) if f.ok else None
        starts[key] = (s0, {i.address: i for i in disasm(exe, s0, f.end - f.start + 0x400)} if s0 else {})
    s0, at = starts[key]
    if s0 is None:
        return f'the function is not found on {r["site"]}'
    i = at.get(s0 + off)
    if not i:
        return f'+0x{off:x} does not start an instruction of the function on {r["site"]}'
    if i.bytes != want:
        return f'+0x{off:x} holds {i.bytes.hex()} on {r["site"]}'
    return None


def field_why(r, i, kb, va):
    """Why a KB row's field does not hold at its instruction, or None."""
    if r['field'] not in FIELDS or r['field'] == 'indirect':
        return f'field {r["field"]!r} cannot be patched'
    if not i:
        return 'does not decode'
    if kb.sec_of(va) != '.xtls':
        return f'in {kb.sec_of(va)}, which is never patched'
    if r['field'] in ('imm', 'imm_wide'):
        if i.imm_size == 0 or int(r['old'], 16) & ((1 << (8 * i.imm_size)) - 1) != int.from_bytes(
                kb.read(va + i.imm_offset, i.imm_size), 'little'):
            return f'immediate is not {r["old"]}'
    elif r['field'] in ('disp', 'disp8'):
        want = 4 if r['field'] == 'disp' else 1
        if disp_size(i) != want or int.from_bytes(kb.read(va + i.disp_offset, want), 'little', signed=True) != int(r['old'], 16):
            return f'not a disp{8 * want} of {r["old"]}'
    elif r['field'] == 'rip' and not any(m[1] for m in mem_operands(i)):
        return 'not rip-relative'
    elif r['field'].startswith('ext_'):
        return extension_why(r, i, kb, va)
    return None


def imm_is(i, kb, va, old):
    return i.imm_size != 0 and old & ((1 << (8 * i.imm_size)) - 1) == int.from_bytes(kb.read(va + i.imm_offset, i.imm_size), 'little')


def extension_why(r, i, kb, va):
    """Why an extension table row does not hold at its instruction, or None."""
    old = int(r['old'], 16)
    mems = mem_operands(i)
    if r['field'] == 'ext_count':
        if i.disp_size not in (1, 4) or int.from_bytes(kb.read(va + i.disp_offset, i.disp_size), 'little', signed=True) != old:
            return f'has no displacement of {r["old"]}'
    elif r['field'] == 'ext_index':
        if i.mnemonic != 'imul' or not imm_is(i, kb, va, old):
            return f'is not an imul by {r["old"]}'
    elif r['field'] == 'ext_scaled':
        disp = int(r['new'], 16) if r['new'].strip() else old
        if len(mems) != 1 or not mems[0][2] or mems[0][1] or mems[0][0] != disp:
            return f'has no indexed memory operand at {hex(disp)}'
        if disp != old:
            m = TABLE_VIA.search(r['notes'])
            if not m:
                return (f'its displacement {hex(disp)} is not the table offset {r["old"]}, so its notes name the '
                        'instruction that supplies the rest (table via 0x<va>)')
            via = int(m.group(1), 16)
            if not 0 < abs(va - via) <= WALK_REACH or not insn(kb, via) or kb.sec_of(via) != '.xtls':
                return f'table via {m.group(1)} is not an instruction near it in its code'
    elif r['field'] == 'ext_step':
        add = i.mnemonic == 'add' and not mems and imm_is(i, kb, va, old)
        lea = i.mnemonic == 'lea' and len(mems) == 1 and not mems[0][1] and not mems[0][2] and mems[0][0] == old
        if not add and not lea:
            return f'is not a step of {r["old"]}'
        m = WALK_START.search(r['notes'])
        if not m:
            return 'its notes do not name the walk start (walk start 0x<va>), the instruction that points it at its owner'
        start = int(m.group(1), 16)
        if not 0 < va - start <= WALK_REACH or not insn(kb, start) or kb.sec_of(start) != '.xtls':
            return f'walk start {m.group(1)} is not an instruction before the step in its code'
    return None


def cmd_check(a):
    kb = kb_exe(a.kb)
    imgs = images(getattr(a, 'image', None))
    rows = read_rows(a.tsv)
    parents = {r['va']: r for r in rows if r['field'] != 'fsite' and fn_site(r)}
    builds = {}
    for r in rows:
        if r['field'] == 'fsite':
            builds.setdefault(r['va'], set()).add(r['site'])
    seen, funcs, starts = set(), {}, {}
    bad = 0
    for r in rows:
        if not r['va']:
            print(f'FAIL row without va: {r["notes"]}')
            bad += 1
            continue
        va = int(r['va'], 16)
        if r['field'] == 'fsite':
            why = check_fsite(r, parents, seen, imgs, kb, funcs, starts)
            bad += 1 if why else 0
            print(f'{"FAIL" if why else "ok  "} {r["va"]} fsite {r["site"]} {r["old"]}' + (f': {why}' if why else ''))
            continue
        if r['field'] == 'scan':
            why = None
            if not os.path.exists(os.path.join(OVERLAY_DIR, f'{r["site"]}.json')):
                why = f'no build overlay {r["site"]!r}'
            elif not r['new'].isdigit():
                why = f'count {r["new"]!r} is not a number'
            bad += why is not None
            print(f'{"FAIL" if why else "ok  "} {r["va"]} scan +{r["old"]} on {r["site"]}: {r["new"]}' + (f': {why}' if why else ''))
            continue
        i = insn(kb, va)
        why = None
        fs = fn_site(r)
        if r['field'] in ('data1', 'write', 'hook'):
            want = '.data1' if r['field'] == 'data1' else '.xtls'
            if not i:
                why = 'does not decode'
            elif kb.sec_of(va) != want:
                why = f'in {kb.sec_of(va)}, not {want}'
        elif fs:
            f = kb_function(funcs, kb, va - fs[1])
            missing = sorted(set(OVERLAYS) - builds.get(r['va'], set()))
            if not f.ok:
                why = f'0x{va - fs[1]:x} does not start a KB function ({fs[0]})'
            elif va not in f.index:
                why = f'+0x{fs[1]:x} does not start an instruction of {fs[0]}'
            elif missing:
                why = f'no fsite row for {", ".join(missing)}'
        if not why and r['field'] not in ('data1', 'write', 'hook'):
            why = field_why(r, i, kb, va)
        if why:
            bad += 1
        print(f'{"FAIL" if why else "ok  "} {r["va"]} {r["field"]} {r["old"]} {i.mnemonic + " " + i.op_str if i else ""}'
              + (f': {why}' if why else ''))
    sys.exit(1 if bad else 0)


def scanned_rip(r):
    """A rip row the plan's scans find (evidence scan:, the KB build's hits): listed, never emitted."""
    return r['field'] == 'rip' and r['evidence'].startswith('scan:')


def extent(kb, va, field):
    """The KB bytes a row's patch takes: its instruction, or for a field the core hooks every instruction its 5-byte
    jump covers (as cap::hooked::span measures it). None when the code does not decode."""
    i = insn(kb, va)
    if not i:
        return None
    end = va + i.size
    while (field in HOOKED or field == 'hook') and end - va < JUMP:
        j = insn(kb, end)
        if not j:
            return None
        end += j.size
    return va, end


def cmd_overlaps(a):
    kb = kb_exe(a.kb)
    spans, bad = [], 0
    for path in a.tsv:
        plan = os.path.splitext(os.path.basename(path))[0]
        for r in read_rows(path):
            if r['field'] not in FIELDS + ('hook',) or r['field'] == 'indirect' or not r['va']:
                continue
            e = extent(kb, int(r['va'], 16), r['field'])
            if not e:
                print(f'FAIL {plan} {r["va"]} {r["field"]}: does not decode')
                bad += 1
                continue
            spans.append((e[0], e[1], plan, r))
    spans.sort(key=lambda s: (s[0], s[1]))
    live = []
    for s in spans:
        live = [t for t in live if t[1] > s[0]]
        for t in live:
            same = t[2] == s[2]
            if same and t[3]['field'] not in HOOKED + ('hook',) and s[3]['field'] not in HOOKED + ('hook',):
                continue
            why = 'a hooked span of one plan holds another accessor' if same else 'two plans patch the same bytes'
            print(f'FAIL {t[2]} {t[3]["va"]} {t[3]["field"]} [0x{t[0]:x}, 0x{t[1]:x}) and {s[2]} {s[3]["va"]} '
                  f'{s[3]["field"]} [0x{s[0]:x}, 0x{s[1]:x}): {why}')
            bad += 1
        live.append(s)
    plans = len(a.tsv)
    print(f'overlaps: {len(spans)} patched rows in {plans} plan(s), {bad} problem(s)')
    sys.exit(1 if bad else 0)


def cmd_emit(a):
    names = {f: f for f in ('disp', 'disp8', 'rip', 'imm', 'imm_wide', 'ext_count', 'ext_index', 'ext_scaled', 'ext_step')}
    rows = read_rows(a.tsv)
    builds = {}
    for r in rows:
        if r['field'] == 'fsite' and r['site'] in OVERLAYS:
            builds.setdefault(r['va'], []).append(r)
    scoped = [r for r in rows if r['field'] in names and fn_site(r) and not scanned_rip(r)]
    kb = kb_exe(getattr(a, 'kb', None)) if scoped else None
    for r in scoped:
        i = insn(kb, int(r['va'], 16))
        at = [f'{{cap::Build::kb, 0x{fn_site(r)[1]:x}, "{i.bytes.hex() if i else "?"}"}}']
        at += [f'{{cap::Build::{OVERLAYS[b["site"]]}, {b["old"]}, "{b["new"]}"}}'
               for b in sorted(builds.get(r['va'], []), key=lambda b: list(OVERLAYS).index(b['site']))]
        print(f'constexpr cap::FnAt AT_{int(r["va"], 16):X}[] = {{{", ".join(at)}}};')
        print(f'static_assert(cap::fn_table_ok(AT_{int(r["va"], 16):X}));')
    if scoped:
        print()
    scanned = 0
    for r in rows:
        if r['field'] in LISTED or scanned_rip(r):
            scanned += r['field'] == 'rip'
            continue
        if r['field'] == 'fsite':
            continue
        if r['field'] not in names:
            print(f'// {r["va"]}: {r["field"]} needs reading: {r["notes"]}')
            continue
        site = r['site'] or f'<site for {r["va"]}>'
        new = r['new'].strip()
        new = re.sub(r'\bVEHICLES\b', 'cap::VEHICLES', new) if new else ''
        fs = fn_site(r)
        if fs:
            value = f', .value = {new}' if new else ''
            print(f'    {{.site = "{site}", .field = cap::Field::{names[r["field"]]}, .old_value = {r["old"]}{value}, '
                  f'.fn = {{"{fs[0]}", AT_{int(r["va"], 16):X}}}}},')
            continue
        new = ', ' + new if new else ''
        print(f'    {{"{site}", cap::Field::{names[r["field"]]}, {r["old"]}{new}}},')
    if scanned:
        print(f'// {scanned} rip rows are found by the plan\'s scans (scan rows), not listed as accessors')


def cmd_fsites(a):
    kb = kb_exe(a.kb)
    imgs = images(a.image)
    if not imgs:
        sys.exit('relocations.py fsites: name each other build with --image NAME=PATH')
    rows = read_rows(a.tsv)
    hand = {(r['va'], r['site']) for r in rows if r['field'] == 'fsite' and r['notes'].startswith('by hand')}
    out, funcs, starts, bad = [], {}, {}, 0
    for r in rows:
        if r['field'] == 'fsite' and r['site'] in imgs and (r['va'], r['site']) not in hand:
            continue
        out.append(r)
        fs = fn_site(r)
        if r['field'] == 'fsite' or not fs:
            continue
        va = int(r['va'], 16)
        f = kb_function(funcs, kb, va - fs[1])
        if not f.ok or va not in f.index:
            print(f'FAIL {r["va"]} {r["site"]}: not an instruction of a KB function starting at 0x{va - fs[1]:x}',
                  file=sys.stderr)
            bad += 1
            continue
        k = f.index[va]
        for name, exe in imgs.items():
            if (r['va'], name) in hand:
                continue
            key = (name, f.start)
            if key not in starts:
                s0 = find_function(exe, kb, f)
                ys = disasm(exe, s0, f.end - f.start + 0x400) if s0 else []
                starts[key] = (s0, ys, line_up(f, ys) if s0 else {})
            s0, ys, m = starts[key]
            j = m.get(k)
            if s0 is None or j is None or ys[j].bytes != f.insns[k].bytes:
                why = 'the function is not found' if s0 is None else 'no instruction with the same bytes in its place'
                print(f'FAIL {r["va"]} {r["site"]} on {name}: {why}', file=sys.stderr)
                bad += 1
                continue
            out.append({'va': r['va'], 'field': 'fsite', 'old': f'0x{ys[j].address - s0:x}', 'new': ys[j].bytes.hex(),
                        'site': name, 'section': r['section'], 'evidence': f'scan:relocations.py fsites, start 0x{s0:x}',
                        'notes': ''})
    with open(a.tsv, 'w', newline='') as fh:
        write_rows(out, fh)
    print(f'{sum(r["field"] == "fsite" for r in out)} fsite rows, {bad} failed', file=sys.stderr)
    sys.exit(1 if bad else 0)


def cmd_register(a):
    rows = read_rows(a.tsv)
    for r in rows:
        if r['site'] or not r['va'] or r['field'] not in ('disp', 'rip', 'imm') or r['evidence'].startswith('scan:'):
            continue
        if r['section'] != '.xtls':
            print(f'skip {r["va"]}: {r["section"]} is never patched', file=sys.stderr)
            continue
        name = f'{a.prefix}_{int(r["va"], 16):x}'
        level = 'L3' if r['evidence'].startswith('census:') else 'L2'
        cmd = [sys.executable, os.path.join(HERE, 'sitereg.py'), '--agent', a.agent, 'site', name, r['va'],
               '--subsystem', a.subsystem, '--level', level, '--evidence', r['evidence'] or 'scan:relocations.py',
               '--notes', f'capacity relocation accessor ({r["field"]} {r["old"]}): {r["notes"]}']
        if a.used_by:
            cmd += ['--used-by', a.used_by]
        if a.dry_run:
            cmd.append('--dry-run')
        print(' '.join(cmd[1:]), file=sys.stderr)
        if subprocess.run(cmd).returncode == 0 and not a.dry_run:
            r['site'] = name
    if not a.dry_run:
        with open(a.tsv, 'w', newline='') as f:
            write_rows(rows, f)


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest='cmd', required=True)
    c = sub.add_parser('census')
    c.add_argument('log')
    c.add_argument('--exe')
    c.add_argument('--kb')
    c.add_argument('--watch')
    c.add_argument('--run-id', default='run')
    c.set_defaults(fn=cmd_census)
    k = sub.add_parser('check')
    k.add_argument('tsv')
    k.add_argument('--kb')
    k.add_argument('--image', action='append')
    k.set_defaults(fn=cmd_check)
    o = sub.add_parser('overlaps')
    o.add_argument('tsv', nargs='+')
    o.add_argument('--kb')
    o.set_defaults(fn=cmd_overlaps)
    e = sub.add_parser('emit')
    e.add_argument('tsv')
    e.add_argument('--kb')
    e.set_defaults(fn=cmd_emit)
    s = sub.add_parser('fsites')
    s.add_argument('tsv')
    s.add_argument('--kb')
    s.add_argument('--image', action='append', required=True)
    s.set_defaults(fn=cmd_fsites)
    g = sub.add_parser('register')
    g.add_argument('tsv')
    g.add_argument('--agent', required=True)
    g.add_argument('--subsystem', required=True)
    g.add_argument('--prefix', required=True)
    g.add_argument('--used-by')
    g.add_argument('--dry-run', action='store_true')
    g.set_defaults(fn=cmd_register)
    a = p.parse_args(argv)
    a.fn(a)


if __name__ == '__main__':
    main()
