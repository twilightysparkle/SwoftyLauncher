"""bind_rvas.py <bindings.json> <rva.tsv> <bind.log> <name>: did the core resolve every binding to its KB rva?

rva.tsv is what bind_harness.cpp writes: one row for each binding, with "-" for one that did not resolve. A binding the
set marks unresolvable must have no address.
"""

import json
import sys


def judge(bindings, rows):
    """(checked, right, the lines for the wrong ones, those marked unresolvable, those of them that resolved)"""
    got = {k: v for k, v in (r.split('\t') for r in rows) if v != '-'}
    left = [b['id'] for b in bindings if b['status'] == 'unresolvable']
    kb = {b['id']: hex(int(str(b['rva']), 0)) for b in bindings if b['status'] != 'unresolvable'}
    wrong = [f'{k}: {got.get(k, "not resolved")}, the KB has {v}' for k, v in kb.items() if got.get(k) != v]
    return len(kb), len(kb) - len(wrong), wrong, left, [k for k in left if k in got]


def main(bindings, tsv, log, name):
    with open(bindings) as f, open(tsv) as t:
        checked, right, wrong, left, resolved = judge(json.load(f)['bindings'], t.read().splitlines())
    for line in wrong:
        print(f'      {line}')
    print(f'      {checked} binding(s) checked, {len(left)} not, which the set marks unresolvable: {", ".join(left)}')
    if resolved:
        print(f'FAIL: {name}: marked unresolvable and resolved all the same: {", ".join(resolved)}')
    good = right == checked > 0
    print(f'{"ok  " if good else "FAIL"}: {name}: {right} of {checked} binding(s) resolve to their KB rva')
    if name.endswith('cache'):
        with open(log, errors='replace') as f:
            hits = f.read().count('the address cached for this exe')
        print(f'      the second run took {hits} address(es) from the scan cache')
    return not good or bool(resolved)


if __name__ == '__main__':
    sys.exit(main(*sys.argv[1:]))
