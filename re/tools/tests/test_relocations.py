import contextlib, io, os, struct, sys, tempfile, unittest
from types import SimpleNamespace

TOOLS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, TOOLS)
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
try:
    import capstone  # noqa: F401
except ImportError:
    raise unittest.SkipTest('capstone is required')
import relocations  # noqa: E402
from test_bindverify import CODE, DATA, RWX, page, pe  # noqa: E402

BASE = 0x140000000
SIZE = 0x1000          # mov edx, 0x290
STORE = 0x1010         # mov [rsi+rcx*8+0xb0], rax
COUNT = 0x1020         # mov eax, [rbx+0x180]
BOUND = 0x1030         # cmp dl, 0x1a
SMALL = 0x1040         # mov rax, [rbx+0x68]
GLOBAL = 0x1050        # mov rax, [rip+...] -> 0x3010
INDIRECT = 0x1060      # mov eax, [rcx]
DATA1 = 0x2000         # mov eax, [rbx+0x180] in writable code


def image():
    rip = struct.pack('<i', 0x3010 - (GLOBAL + 7))
    xtls = page((SIZE - 0x1000, bytes.fromhex('ba90020000')),
                (STORE - 0x1000, bytes.fromhex('488984ceb0000000')),
                (COUNT - 0x1000, bytes.fromhex('8b8380010000')),
                (BOUND - 0x1000, bytes.fromhex('80fa1a')),
                (SMALL - 0x1000, bytes.fromhex('488b4368')),
                (GLOBAL - 0x1000, bytes.fromhex('488b05') + rip),
                (INDIRECT - 0x1000, bytes.fromhex('8b01')))
    data1 = page((0, bytes.fromhex('8b8380010000')))
    return pe({'.xtls': (0x1000, CODE, xtls), '.data1': (0x2000, RWX, data1), '.rdata': (0x3000, DATA, page())})


def tsv(rows):
    head = '\t'.join(relocations.COLUMNS)
    return head + '\n' + ''.join('\t'.join(r) + '\n' for r in rows)


class Relocations(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.exe = os.path.join(self.dir.name, 'F1_25.exe')
        with open(self.exe, 'wb') as f:
            f.write(image())

    def tearDown(self):
        self.dir.cleanup()

    def write(self, name, text):
        path = os.path.join(self.dir.name, name)
        with open(path, 'w') as f:
            f.write(text)
        return path

    def run_cmd(self, fn, **kw):
        out = io.StringIO()
        code = 0
        with contextlib.redirect_stdout(out):
            try:
                fn(SimpleNamespace(**kw))
            except SystemExit as e:
                code = e.code or 0
        return code, out.getvalue()

    def test_check_passes_rows_that_match_the_build(self):
        path = self.write('plan.tsv', tsv([
            [hex(BASE + SIZE), 'imm', '0x290', '', '', '.xtls', 'scan', 'allocation size'],
            [hex(BASE + COUNT), 'disp', '0x180', '', '', '.xtls', 'scan', 'count'],
            [hex(BASE + BOUND), 'imm', '0x1a', 'VEHICLES - 1', '', '.xtls', 'scan', 'bound'],
            [hex(BASE + GLOBAL), 'rip', '0x10', '', '', '.xtls', 'scan', 'global'],
        ]))
        code, out = self.run_cmd(relocations.cmd_check, tsv=path, kb=self.exe)
        self.assertEqual(code, 0, out)
        self.assertEqual(out.count('ok  '), 4)

    def test_check_refuses_wrong_values_writable_code_and_indirect_rows(self):
        path = self.write('plan.tsv', tsv([
            [hex(BASE + COUNT), 'disp', '0x188', '', '', '.xtls', 'scan', 'wrong displacement'],
            [hex(BASE + SMALL), 'disp', '0x68', '', '', '.xtls', 'scan', 'a disp8 listed as disp'],
            [hex(BASE + BOUND), 'imm', '0x1b', '', '', '.xtls', 'scan', 'wrong bound'],
            [hex(BASE + DATA1), 'disp', '0x180', '', '', '.data1', 'scan', 'writable code'],
            [hex(BASE + INDIRECT), 'indirect', '0x0', '', '', '.xtls', 'census:x', 'through a pointer'],
            [hex(BASE + STORE), 'rip', '0x0', '', '', '.xtls', 'scan', 'not rip-relative'],
        ]))
        code, out = self.run_cmd(relocations.cmd_check, tsv=path, kb=self.exe)
        self.assertEqual(code, 1)
        self.assertEqual(out.count('FAIL'), 6, out)
        self.assertIn('never patched', out)
        self.assertIn('not a disp32 of 0x68', out)

    def test_emit_writes_the_accessor_table(self):
        path = self.write('plan.tsv', tsv([
            [hex(BASE + SIZE), 'imm', '0x290', '', 'site_Game_VehicleSystem_AllocSize', '.xtls', 'scan', ''],
            [hex(BASE + BOUND), 'imm', '0x1a', 'VEHICLES - 1', '', '.xtls', 'scan', ''],
            [hex(BASE + INDIRECT), 'indirect', '0x0', '', '', '.xtls', 'census:x', 'through a pointer'],
        ]))
        code, out = self.run_cmd(relocations.cmd_emit, tsv=path)
        lines = out.splitlines()
        self.assertEqual(lines[0], '    {"site_Game_VehicleSystem_AllocSize", cap::Field::imm, 0x290},')
        self.assertEqual(lines[1], f'    {{"<site for {hex(BASE + BOUND)}>", cap::Field::imm, 0x1a, cap::VEHICLES - 1}},')
        self.assertTrue(lines[2].startswith('// '))

    def test_census_rows_from_a_loader_log(self):
        log = self.write('loader.log', ''.join([
            f'[census] vehsys +0x180 read at 0x{BASE + COUNT:x} (F1_25.exe+0x{COUNT:x}), 3 hits so far\n',
            f'[census] vehsys +0x180 read at 0x{BASE + COUNT:x} (F1_25.exe+0x{COUNT:x}), 9 hits so far\n',
            f'[census] vehsys +0xb8 write at 0x{BASE + STORE:x} (F1_25.exe+0x{STORE:x}), 1 hits so far\n',
            f'[census] vehsys +0x68 read at 0x{BASE + SMALL:x} (F1_25.exe+0x{SMALL:x}), 1 hits so far\n',
            f'[census] vehsys +0x1c0 read at 0x{BASE + INDIRECT:x} (F1_25.exe+0x{INDIRECT:x}), 2 hits so far\n',
            '[census] vehsys +0x10 read at 0x7ff812340000 (ntdll.dll+0x40000), 1 hits so far\n',
        ]))
        code, out = self.run_cmd(relocations.cmd_census, log=log, exe=None, kb=self.exe, watch='vehsys', run_id='t1')
        rows = [line.split('\t') for line in out.splitlines()[1:]]
        got = {int(r[0], 16): (r[1], r[2]) for r in rows}
        self.assertEqual(got, {BASE + STORE: ('disp', '0xb0'), BASE + COUNT: ('disp', '0x180'),
                               BASE + SMALL: ('disp8', '0x68'), BASE + INDIRECT: ('indirect', '0x0')})
        self.assertTrue(all(r[6] == 'census:t1' and r[5] == '.xtls' for r in rows))


if __name__ == '__main__':
    unittest.main()


FN = 0x1100
PROLOGUE = bytes.fromhex('56' '57' '4883ec28' '4889ce' '488b8138090000' '488b8940090000')
EPILOGUE = bytes.fromhex('4883c428' '5f' '5e' 'c3')
STORE_210 = bytes.fromhex('8b9610020000')        # mov edx, [rsi+0x210]
NOP = bytes.fromhex('90')


def function(rip, call, extra=b''):
    """The test function: a prologue past the 32 bytes its start is found by, a rip read and a call whose targets
    differ per build, then the accessor (with `extra` code before it on a later build)."""
    return PROLOGUE + bytes.fromhex('488b05') + struct.pack('<i', rip) + b'\xe8' + struct.pack('<i', call) + extra + \
        STORE_210 + EPILOGUE


ACCESSOR_KB = FN + len(PROLOGUE) + 12


def fn_image(at, code, pdata=True):
    sections = {'.xtls': (0x1000, CODE, page((at - 0x1000, code)))}
    if pdata:
        sections['.pdata'] = (0x3000, DATA, page((0, struct.pack('<III', at, at + len(code), 0))))
    return pe(sections, exception=(0x3000, 12) if pdata else (0, 0))


class DisplacementSize(unittest.TestCase):
    def test_the_size_follows_modrm_for_vex_forms(self):
        from capstone import Cs, CS_ARCH_X86, CS_MODE_64
        md = Cs(CS_ARCH_X86, CS_MODE_64)
        md.detail = True
        for hexed, size in (('c5f97e840180000000', 4), ('c5fa11840180000000', 4), ('488b4368', 1), ('8b8380010000', 4)):
            i = next(md.disasm(bytes.fromhex(hexed), BASE))
            self.assertEqual(relocations.disp_size(i), size, hexed)


class FunctionScoped(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.kb = self.file('kb.exe', fn_image(FN, function(0x100, 0x200)))
        self.later = self.file('later.exe', fn_image(FN + 0x40, function(0x300, 0x400, NOP), pdata=False))
        self.same = self.file('same.mem', fn_image(FN, function(0x500, 0x600), pdata=False))
        self.images = [f'steam-26566308={self.later}', f'ea={self.same}', f'ea-1-0-145={self.later}']

    def tearDown(self):
        self.dir.cleanup()

    def file(self, name, data):
        path = os.path.join(self.dir.name, name)
        with open(path, 'wb') as f:
            f.write(data)
        return path

    def plan(self, rows):
        path = os.path.join(self.dir.name, 'plan.tsv')
        with open(path, 'w') as f:
            f.write(tsv(rows))
        return path

    def run_cmd(self, fn, **kw):
        out, err = io.StringIO(), io.StringIO()
        code = 0
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            try:
                fn(SimpleNamespace(**kw))
            except SystemExit as e:
                code = e.code or 0
        return code, out.getvalue() + err.getvalue()

    def kb_row(self):
        off = ACCESSOR_KB - FN
        return [hex(BASE + ACCESSOR_KB), 'disp', '0x210', '', f'Game_Test_Fn+0x{off:x}', '.xtls', 'scan', 'garage state']

    def test_fsites_finds_each_build_and_check_and_emit_take_them(self):
        path = self.plan([self.kb_row()])
        code, out = self.run_cmd(relocations.cmd_fsites, tsv=path, kb=self.kb, image=self.images)
        self.assertEqual(code, 0, out)
        rows = relocations.read_rows(path)
        got = {r['site']: (r['old'], r['new']) for r in rows if r['field'] == 'fsite'}
        off = ACCESSOR_KB - FN
        self.assertEqual(got, {'steam-26566308': (hex(off + 1), STORE_210.hex()), 'ea': (hex(off), STORE_210.hex()),
                               'ea-1-0-145': (hex(off + 1), STORE_210.hex())})
        code, out = self.run_cmd(relocations.cmd_check, tsv=path, kb=self.kb, image=self.images)
        self.assertEqual(code, 0, out)
        self.assertEqual(out.count('ok  '), 4, out)
        code, out = self.run_cmd(relocations.cmd_emit, tsv=path, kb=self.kb)
        lines = out.splitlines()
        name = f'AT_{BASE + ACCESSOR_KB:X}'
        self.assertEqual(lines[0], f'constexpr cap::FnAt {name}[] = {{{{cap::Build::kb, {hex(off)}, "{STORE_210.hex()}"}}, '
                         f'{{cap::Build::steam_1_0_145, {hex(off + 1)}, "{STORE_210.hex()}"}}, '
                         f'{{cap::Build::ea, {hex(off)}, "{STORE_210.hex()}"}}, '
                         f'{{cap::Build::ea_1_0_145, {hex(off + 1)}, "{STORE_210.hex()}"}}}};')
        self.assertEqual(lines[1], f'static_assert(cap::fn_table_ok({name}));')
        self.assertEqual(lines[2], '')
        self.assertEqual(lines[3], f'    {{.site = "Game_Test_Fn+{hex(off)}", .field = cap::Field::disp, .old_value = 0x210, '
                         f'.fn = {{"Game_Test_Fn", {name}}}}},')

    def test_check_refuses_missing_builds_wrong_offsets_and_wrong_bytes(self):
        off = ACCESSOR_KB - FN
        path = self.plan([
            self.kb_row(),
            [hex(BASE + ACCESSOR_KB), 'fsite', hex(off + 2), STORE_210.hex(), 'steam-26566308', '.xtls', 'scan', ''],
            [hex(BASE + ACCESSOR_KB), 'fsite', hex(off), '8b9618020000', 'ea', '.xtls', 'scan', ''],
            [hex(BASE + ACCESSOR_KB), 'fsite', hex(off), STORE_210.hex(), 'steam', '.xtls', 'scan', ''],
        ])
        code, out = self.run_cmd(relocations.cmd_check, tsv=path, kb=self.kb, image=self.images)
        self.assertEqual(code, 1)
        self.assertIn('no fsite row for ea-1-0-145', out)
        self.assertIn('does not start an instruction of the function on steam-26566308', out)
        self.assertIn(f'holds {STORE_210.hex()} on ea', out)
        self.assertIn("site 'steam' is not a build overlay", out)

    def test_a_leaf_function_runs_to_the_next_pdata_start(self):
        leaf = STORE_210 + bytes.fromhex('c3') + b'\xcc' * 9
        code = leaf + function(0x100, 0x200)
        sections = {'.xtls': (0x1000, CODE, page((FN - 0x1000, code)))}
        sections['.pdata'] = (0x3000, DATA, page((0, struct.pack('<III', FN + len(leaf), FN + len(code), 0))))
        kb = relocations.Exe(self.file('leaf.exe', pe(sections, exception=(0x3000, 12))))
        f = relocations.KbFunction(kb, BASE + FN)
        self.assertTrue(f.ok)
        self.assertEqual(f.end, BASE + FN + len(leaf))
        self.assertIn(BASE + FN, f.index)
        self.assertFalse(relocations.KbFunction(kb, BASE + FN + len(leaf) + 1).ok, 'a start inside a .pdata function')
        self.assertTrue(relocations.KbFunction(kb, BASE + FN + len(leaf)).ok)

    def test_a_site_off_the_kb_function_is_refused(self):
        row = self.kb_row()
        row[4] = 'Game_Test_Fn+0x2'
        path = self.plan([row])
        code, out = self.run_cmd(relocations.cmd_fsites, tsv=path, kb=self.kb, image=self.images)
        self.assertEqual(code, 1)
        self.assertIn('not an instruction of a KB function', out)


EXT_COUNT = 0x1000     # cmp [rcx+0xc20], rbx
EXT_INDEX = 0x1010     # imul r14, rbx, 0x70
EXT_SCALED = 0x1020    # mov r9, [rcx+r8+0xb0]
WALK = 0x1030          # lea rbx, [rsi+0x50]
EXT_STEP = 0x1040      # add rbx, 0x70
OTHER_STEP = 0x1050    # add rbx, 0x10
EXT_VIA = 0x1060       # mov rdx, [rbx+rcx]


def extension_image():
    xtls = page((EXT_COUNT - 0x1000, bytes.fromhex('483999200c0000')),
                (EXT_INDEX - 0x1000, bytes.fromhex('4c6bf370')),
                (EXT_SCALED - 0x1000, bytes.fromhex('4e8b8c01b0000000')),
                (WALK - 0x1000, bytes.fromhex('488d5e50')),
                (EXT_STEP - 0x1000, bytes.fromhex('4883c370')),
                (OTHER_STEP - 0x1000, bytes.fromhex('4883c310')),
                (EXT_VIA - 0x1000, bytes.fromhex('488b140b')))
    return pe({'.xtls': (0x1000, CODE, xtls), '.rdata': (0x3000, DATA, page())})


class Extensions(unittest.TestCase):
    write = Relocations.write
    run_cmd = Relocations.run_cmd
    tearDown = Relocations.tearDown

    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.exe = os.path.join(self.dir.name, 'F1_25.exe')
        with open(self.exe, 'wb') as f:
            f.write(extension_image())

    def test_check_passes_extension_rows(self):
        path = self.write('plan.tsv', tsv([
            [hex(BASE + EXT_COUNT), 'ext_count', '0xc20', '', '', '.xtls', 'scan', 'count'],
            [hex(BASE + EXT_INDEX), 'ext_index', '0x70', '', '', '.xtls', 'scan', 'record offset'],
            [hex(BASE + EXT_SCALED), 'ext_scaled', '0xb0', '', '', '.xtls', 'scan', 'byte offset read'],
            [hex(BASE + EXT_STEP), 'ext_step', '0x70', '', '', '.xtls', 'scan', f'walk start {hex(BASE + WALK)}: rbx = rsi+0x50'],
        ]))
        code, out = self.run_cmd(relocations.cmd_check, tsv=path, kb=self.exe)
        self.assertEqual(code, 0, out)
        self.assertEqual(out.count('ok  '), 4)

    def test_check_refuses_extension_rows_that_do_not_hold(self):
        path = self.write('plan.tsv', tsv([
            [hex(BASE + EXT_COUNT), 'ext_count', '0xc28', '', '', '.xtls', 'scan', 'wrong count offset'],
            [hex(BASE + EXT_STEP), 'ext_index', '0x70', '', '', '.xtls', 'scan', 'not an imul'],
            [hex(BASE + EXT_COUNT), 'ext_scaled', '0xc20', '', '', '.xtls', 'scan', 'not indexed'],
            [hex(BASE + OTHER_STEP), 'ext_step', '0x70', '', '', '.xtls', 'scan', f'walk start {hex(BASE + WALK)}'],
            [hex(BASE + EXT_STEP), 'ext_step', '0x70', '', '', '.xtls', 'scan', 'no walk start'],
            [hex(BASE + EXT_STEP), 'ext_step', '0x70', '', '', '.xtls', 'scan', f'walk start {hex(BASE + OTHER_STEP)}'],
        ]))
        code, out = self.run_cmd(relocations.cmd_check, tsv=path, kb=self.exe)
        self.assertEqual(code, 1)
        self.assertEqual(out.count('FAIL'), 6, out)
        self.assertIn('has no displacement of 0xc28', out)
        self.assertIn('is not an imul by 0x70', out)
        self.assertIn('has no indexed memory operand at 0xc20', out)
        self.assertIn('is not a step of 0x70', out)
        self.assertIn('do not name the walk start', out)
        self.assertIn('is not an instruction before the step', out)

    def test_overlaps_refuses_rows_of_two_plans_on_the_same_bytes(self):
        mine = self.write('mine.tsv', tsv([
            [hex(BASE + EXT_COUNT), 'ext_count', '0xc20', '', '', '.xtls', 'scan', 'count'],
            [hex(BASE + EXT_INDEX), 'ext_index', '0x70', '', '', '.xtls', 'scan', 'record offset, hooked to +0x6'],
        ]))
        apart = self.write('apart.tsv', tsv([
            [hex(BASE + EXT_SCALED), 'ext_scaled', '0xb0', '', '', '.xtls', 'scan', 'another table'],
        ]))
        code, out = self.run_cmd(relocations.cmd_overlaps, tsv=[mine, apart], kb=self.exe)
        self.assertEqual(code, 0, out)
        self.assertIn('3 patched rows in 2 plan(s), 0 problem(s)', out)
        same = self.write('same.tsv', tsv([
            [hex(BASE + EXT_COUNT), 'ext_count', '0xc20', '', '', '.xtls', 'scan', 'the same count'],
            [hex(BASE + EXT_INDEX + 4), 'disp', '0x0', '', '', '.xtls', 'scan', 'inside the other plan\'s hooked span'],
        ]))
        code, out = self.run_cmd(relocations.cmd_overlaps, tsv=[mine, same], kb=self.exe)
        self.assertEqual(code, 1)
        self.assertEqual(out.count('two plans patch the same bytes'), 2, out)

    def test_overlaps_takes_a_plan_s_hooks(self):
        hooks = self.write('hooks.tsv', tsv([
            [hex(BASE + EXT_COUNT), 'hook', '', '', 'Some_Function', '.xtls', 'scan', 'a finish hook at its entry'],
        ]))
        code, out = self.run_cmd(relocations.cmd_check, tsv=hooks, kb=self.exe)
        self.assertEqual(code, 0, out)
        code, out = self.run_cmd(relocations.cmd_emit, tsv=hooks)
        self.assertEqual(out.strip(), '', out)
        other = self.write('other.tsv', tsv([
            [hex(BASE + EXT_COUNT + 4), 'disp', '0x0', '', '', '.xtls', 'scan', 'inside the hook of another plan'],
        ]))
        code, out = self.run_cmd(relocations.cmd_overlaps, tsv=[hooks, other], kb=self.exe)
        self.assertEqual(code, 1)
        self.assertIn('two plans patch the same bytes', out)

    def test_overlaps_lets_one_plan_share_an_instruction_but_not_a_hooked_span(self):
        path = self.write('plan.tsv', tsv([
            [hex(BASE + EXT_COUNT), 'ext_count', '0xc20', '', '', '.xtls', 'scan', 'count'],
            [hex(BASE + EXT_COUNT), 'disp', '0xc20', '', '', '.xtls', 'scan', 'in place, the same instruction'],
            [hex(BASE + EXT_INDEX), 'ext_index', '0x70', '', '', '.xtls', 'scan', 'hooked'],
            [hex(BASE + EXT_INDEX + 4), 'disp', '0x0', '', '', '.xtls', 'scan', 'inside the hooked span'],
        ]))
        code, out = self.run_cmd(relocations.cmd_overlaps, tsv=[path], kb=self.exe)
        self.assertEqual(code, 1)
        self.assertEqual(out.count('FAIL'), 1, out)
        self.assertIn('a hooked span of one plan holds another accessor', out)

    def test_emit_writes_extension_rows(self):
        path = self.write('plan.tsv', tsv([
            [hex(BASE + EXT_COUNT), 'ext_count', '0xc20', '', 'site_Count', '.xtls', 'scan', ''],
            [hex(BASE + EXT_STEP), 'ext_step', '0x70', '', 'site_Step', '.xtls', 'scan', f'walk start {hex(BASE + WALK)}'],
        ]))
        code, out = self.run_cmd(relocations.cmd_emit, tsv=path)
        self.assertEqual(out.splitlines(), ['    {"site_Count", cap::Field::ext_count, 0xc20},',
                                            '    {"site_Step", cap::Field::ext_step, 0x70},'])

    def test_a_scaled_row_through_a_table_pointer_names_its_displacement_and_base(self):
        via = f'table via {hex(BASE + WALK)}: rbx = rsi+0x50'
        path = self.write('plan.tsv', tsv([
            [hex(BASE + EXT_VIA), 'ext_scaled', '0x50', '0x0', 'site_Via', '.xtls', 'scan', via],
        ]))
        code, out = self.run_cmd(relocations.cmd_check, tsv=path, kb=self.exe)
        self.assertEqual(code, 0, out)
        code, out = self.run_cmd(relocations.cmd_emit, tsv=path)
        self.assertEqual(out.splitlines(), ['    {"site_Via", cap::Field::ext_scaled, 0x50, 0x0},'])
        path = self.write('plan.tsv', tsv([
            [hex(BASE + EXT_VIA), 'ext_scaled', '0x50', '', '', '.xtls', 'scan', via],
            [hex(BASE + EXT_VIA), 'ext_scaled', '0x50', '0x0', '', '.xtls', 'scan', 'no base named'],
            [hex(BASE + EXT_VIA), 'ext_scaled', '0x50', '0x0', '', '.xtls', 'scan', 'table via 0x140000000'],
        ]))
        code, out = self.run_cmd(relocations.cmd_check, tsv=path, kb=self.exe)
        self.assertEqual(code, 1)
        self.assertEqual(out.count('FAIL'), 3, out)
        self.assertIn('has no indexed memory operand at 0x50', out)
        self.assertIn('so its notes name the instruction that supplies the rest', out)
        self.assertIn('is not an instruction near it in its code', out)
