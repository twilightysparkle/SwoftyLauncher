# Checks the game's own car setup scene (garage_monitor_car_settings.ui in flow_car_monitor.erp) for what the setup
# layout's row text relies on (native/src/core/hooks/setup_row_text.hpp): each of the list's row slots (entry,
# entry_2 ...) shows its entry's value_str, one number formatter per slot (UIVF value_format) writes value_str from the
# entry's value whenever the value changes or the slot is bound to another entry, and the slot's other formatters write
# other leaves. Reads the game folder F1_25_DIR names; skips without it.

import os
import shutil
import subprocess
import sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..')
sys.path.insert(0, os.path.join(ROOT, 'tools'))
from erp import parse
from pkg import Pkg, fourcc, to_py

SCENE = 'eaid://ui_package/screens/garage_monitor_car_settings.ui'
LIST = 'garage_monitor_panel_car_settings.garage_monitor_car_settings.setup.setup_data.'


def djb2(s):
    h = 5381
    for c in s.encode():
        h = (h * 33 + c) & 0xffffffff
    return h


def scene_bytes(game):
    ui = os.path.join(game, '2025_asset_groups', 'ui_package')
    for erp in ['flow_car_monitor.erp'] + sorted(os.listdir(ui)):
        path = os.path.join(ui, erp)
        if not erp.endswith('.erp') or not os.path.isfile(path):
            continue
        meta, res = parse(path)
        for name, _, _, frags, _ in res:
            if name != SCENE:
                continue
            fname, off, size, flags, comp, packed = frags[0]
            with open(path, 'rb') as f:
                f.seek(meta['data_off'] + off)
                raw = f.read(packed)
            if comp == 0x11:
                raw = subprocess.run(['zstd', '-dc'], input=raw, capture_output=True, check=True).stdout
            return erp, raw
    return None, None


def nodes(tree):
    if isinstance(tree, dict):
        yield tree
        for v in tree.values():
            yield from nodes(v)
    elif isinstance(tree, list):
        for v in tree:
            yield from nodes(v)


def entry_of(prop):
    return prop.get('dbentry') if isinstance(prop, dict) else None


def main():
    game = os.environ.get('F1_25_DIR')
    if not game or not os.path.isdir(os.path.join(game, '2025_asset_groups', 'ui_package')):
        print('skip: F1_25_DIR does not name a game folder')
        return 0
    if not shutil.which('zstd'):
        print('skip: no zstd')
        return 0
    erp, raw = scene_bytes(game)
    fails = 0

    def expect(ok, what):
        nonlocal fails
        print(('ok   ' if ok else 'FAIL ') + what)
        fails += not ok

    expect(raw is not None, f'{SCENE} is in the game files ({erp})')
    if raw is None:
        return 1
    tree = to_py(Pkg(raw).root)
    all_nodes = list(nodes(tree))
    kind = lambda n: fourcc(n['type']) if isinstance(n.get('type'), int) else None
    formatters = [n for n in all_nodes if kind(n) == 'UIVF']
    writers = [n for n in formatters if entry_of(n.get('database_output')) == 'value_str']
    labels = [n for n in all_nodes if kind(n) == 'UILB' and n.get('name') == 'value' and entry_of(n.get('text')) == 'value_str']
    fires = {}
    for n in all_nodes:
        for sig in n.get('signals', []) if isinstance(n.get('signals'), list) else []:
            to = sig.get('to_object_name', '') if isinstance(sig, dict) else ''
            if to.startswith(LIST) and to.endswith('.slider.value_format') and sig.get('to_pin_name') == 'formatValue':
                fires.setdefault(to[len(LIST):].split('.')[0], set()).add(n.get('commandName'))
    expect(len(writers) >= 1 and len(writers) == len(labels) == len(fires),
           f'each row slot has one formatter writing value_str and one label showing it '
           f'({len(fires)} slot(s): {len(writers)} formatter(s), {len(labels)} label(s))')
    expect(all(w.get('name') == 'value_format' for w in writers), 'every value_str formatter is a slot\'s value_format')
    outs = {entry_of(w.get('database_output')) for w in writers}
    expect(outs == {'value_str'} and djb2('value_str') == 0xba4138da,
           'their output is the single relative name value_str, djb2 0xba4138da')
    expect(all(entry_of(w.get('value_to_format')) == 'value' and entry_of(w.get('unit_type')) == 'value_format' for w in writers),
           'they format the entry\'s value in the entry\'s value_format unit')
    others = {entry_of(n.get('database_output')) or '' for n in formatters if entry_of(n.get('database_output')) != 'value_str'}
    expect({'min_value_str', 'max_value_str', 'extra_value_formatted'} <= others,
           'the slots\' other formatters write ' + ', '.join(sorted(others)))
    expect(fires and all({'on_value_changed', 'command_vmContextValid'} <= f for f in fires.values()),
           'every slot formats value_str again when its value changes and when it is bound to an entry: ' +
           ', '.join(sorted(fires)))
    print('FAILED' if fails else 'all passed')
    return 1 if fails else 0


if __name__ == '__main__':
    sys.exit(main())
