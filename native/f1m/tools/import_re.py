#!/usr/bin/env python3
"""Brings the RE lane's site database into native/f1m/re/db, then writes native/f1m/core/sites.h and
native/f1m/common/loader_rows.h from it.

The RE pipeline (run_all.sh in the RE lane's folder, run on the f1m box) makes signatures.json, functions.tsv,
globals.tsv, verify.tsv, builds/*.json and structs/*.h from the exe itself. They are copied here as they are and never
edited by hand, so running the pipeline and then this script again updates them. capabilities.tsv, methods.tsv and
pending.tsv are the core's own (sites.py says what they hold) and stay as they are.

usage: import_re.py [<the RE lane's db folder>]
"""

import os
import shutil
import sys

import sites

HERE = os.path.dirname(os.path.abspath(__file__))
DB = os.path.join(HERE, '..', 're', 'db')
OUT = os.path.join(HERE, '..', 'core', 'sites.h')
LOADER_OUT = os.path.join(HERE, '..', 'common', 'loader_rows.h')
FILES = ['signatures.json', 'functions.tsv', 'globals.tsv', 'verify.tsv']
DIRS = {'builds': '.json', 'structs': '.h'}


def main():
    if len(sys.argv) != 2:
        sys.exit('usage: import_re.py <re/db folder>')
    src = sys.argv[1]
    for name in FILES:
        if not os.path.isfile(os.path.join(src, name)):
            sys.exit(f'import_re.py: {src} has no {name}')
    for name in FILES:
        shutil.copyfile(os.path.join(src, name), os.path.join(DB, name))
    for sub, ext in DIRS.items():
        dst = os.path.join(DB, sub)
        os.makedirs(dst, exist_ok=True)
        for old in os.listdir(dst):
            if old.endswith(ext):
                os.remove(os.path.join(dst, old))
        here = os.path.join(src, sub)
        for name in sorted(os.listdir(here)) if os.path.isdir(here) else []:
            if name.endswith(ext):
                shutil.copyfile(os.path.join(here, name), os.path.join(dst, name))
    rows = sites.write(DB, OUT, LOADER_OUT)
    print(f'import_re.py: {rows} rows from {src}; wrote {os.path.relpath(OUT)} and {os.path.relpath(LOADER_OUT)}')


if __name__ == '__main__':
    main()
