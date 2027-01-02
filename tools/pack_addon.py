#!/usr/bin/env python3
"""Package an addon folder as <out>/<id>.swoftyaddon with swofty.json at the zip root.

  pack_addon.py [--zip] [--with <file>]... <addon dir> <out dir>

--zip writes <out>/<id>.zip instead; the launcher installs either. --with adds a file the addon's code names
(swofty dev pack passes the paths its SWOFTY_REGISTER records name).

Only swofty.json, LICENSE, README.md, the icon, the shaders beside postfx passes and shader pack looks,
their image textures, shader configs and effects with the shaders and image textures beside them, the launcher plugin's programs, the standard library's
registry.json, registry.lock.json and registry/ data files, and the files the manifest's operations name go in,
plus every file inside the addon that a HUD operations file names (sprite images), plus every
file an operation file names in a "source" or "sources" field (texture fragments, VTFs, UI files). Entries are
sorted with a fixed timestamp and mode, so the same inputs give the same bytes. A string in a registry/*.json
data file that names a file or folder inside the addon (a Path field such as an engine sound's bundle or a
garage's textures folder) goes in too, a folder with every file under it.

A large .erp that compressing would hardly make smaller goes in as it is: the launcher can then update it by the
parts that changed, where it downloads a compressed one whole.
"""
import json, os, shutil, sys, zipfile, zlib

from contextlib import contextmanager
from tempfile import TemporaryDirectory

# The launcher fetches a smaller archive whole (MIN_SIZE in packages/core/src/catalog/delta/parts.rs).
IN_PARTS_MIN = 4 << 20

OPTIONAL = ('LICENSE', 'README.md', 'registry.json', 'registry.lock.json', 'registry')


def wanted(m):
    ops = m.get('operations', {})
    out = ['swofty.json', *OPTIONAL, m.get('icon')]
    for key in ('database', 'erp', 'ui', 'assets', 'hud'):
        out += ops.get(key, [])
    out += [f['source'] for f in ops.get('files', [])]
    out += [s['file'] for s in ops.get('screens', [])]
    for n in ops.get('native', []):
        out += [n['dll'], *n.get('files', [])]
    program = m.get('launcher', {}).get('program')
    out += list(program.values()) if isinstance(program, dict) else [program]
    out += [t['file'] for t in m.get('postfx_textures', []) if t.get('file')]
    out += [s['config'] for s in m.get('shaders', []) if s.get('config')]
    out += m.get('effects', [])
    return [r.rstrip('/') for r in out if r]


def shader_files(addon, m):
    """Every .hlsl and .hlsli beside a postfx pass, which the pass may include, and every .cube beside a
    shader pack's look, whose name can come from an option."""
    dirs = {os.path.dirname(p['shader']) for p in m.get('postfx', []) if p.get('shader')}
    lut = (m.get('shader') or {}).get('lut')
    dirs.update(os.path.dirname(rel) for rel in m.get('effects', []))
    exts = {d: ('.hlsl', '.hlsli') for d in dirs}
    if lut:
        folder = os.path.dirname(lut)
        exts[folder] = exts.get(folder, ()) + ('.cube',)
    out = []
    for d, ext in exts.items():
        full = os.path.join(addon, d)
        if os.path.isdir(full):
            out += [os.path.join(d, f) for f in sorted(os.listdir(full)) if f.lower().endswith(ext)]
    for rel in m.get('effects', []):
        try:
            effect = json.load(open(os.path.join(addon, rel), encoding='utf-8'))
        except (OSError, ValueError):
            continue
        d = os.path.dirname(rel)
        out += [os.path.join(d, t['file']) for t in effect.get('textures', []) if t.get('file')]
    return out


def sources(addon, rel):
    out = []

    def walk(o):
        if isinstance(o, dict):
            for k, v in o.items():
                refs = [v] if k == 'source' and isinstance(v, str) else v if k == 'sources' and isinstance(v, list) else None
                if refs is None:
                    walk(v)
                    continue
                out.extend(r for r in refs if inside(addon, r, folders=True))
        elif isinstance(o, list):
            for v in o:
                walk(v)

    path = os.path.join(addon, rel)
    if rel.endswith('.json') and os.path.isfile(path):
        walk(json.load(open(path)))
    return out


def inside(addon, rel, folders=False):
    if not isinstance(rel, str) or not rel or os.path.isabs(rel) or rel.startswith(('/', '\\')):
        return False
    parts = rel.replace('\\', '/').split('/')
    if '..' in parts or ':' in parts[0]:
        return False
    path = os.path.join(addon, rel)
    return os.path.isfile(path) or (folders and os.path.isdir(path))


def data_paths(addon):
    out = []
    folder = os.path.join(addon, 'registry')
    if not os.path.isdir(folder):
        return out

    def walk(o):
        if isinstance(o, dict):
            for v in o.values():
                walk(v)
        elif isinstance(o, list):
            for v in o:
                walk(v)
        elif inside(addon, o, folders=True):
            out.append(o.replace('\\', '/').rstrip('/'))

    for parent, dirs, files in os.walk(folder):
        dirs[:] = sorted(d for d in dirs if not d.startswith('.'))
        for name in sorted(files):
            if name.startswith('.') or not name.endswith('.json'):
                continue
            try:
                with open(os.path.join(parent, name), encoding='utf-8') as f:
                    walk(json.load(f))
            except ValueError:
                pass
    return out


def named_files(addon, rel):
    """Every string in an operations file that names a file inside the addon, such as a HUD sprite's png."""
    out = []

    def walk(o):
        if isinstance(o, dict):
            for v in o.values():
                walk(v)
        elif isinstance(o, list):
            for v in o:
                walk(v)
        elif inside(addon, o):
            out.append(o.replace('\\', '/'))

    path = os.path.join(addon, rel)
    if rel.endswith('.json') and os.path.isfile(path):
        try:
            walk(json.load(open(path, encoding='utf-8')))
        except ValueError:
            pass
    return out


def collect(addon, rels):
    names = set()
    for rel in rels:
        rel = os.path.normpath(rel.replace('\\', '/')).replace(os.sep, '/')
        if (not rel or rel == '.' or rel == '..' or rel.startswith('../') or rel.startswith('/')
                or ':' in rel.split('/', 1)[0]):
            sys.exit(f'pack_addon.py: {addon}: {rel} is outside the addon')
        path = os.path.join(addon, rel)
        if os.path.isdir(path):
            for d, dirs, files in os.walk(path):
                dirs[:] = [x for x in dirs if not x.startswith('.')]
                names |= {os.path.relpath(os.path.join(d, f), addon).replace(os.sep, '/')
                          for f in files if not f.startswith('.')}
        elif os.path.isfile(path):
            names.add(rel)
        elif rel not in OPTIONAL:
            sys.exit(f'pack_addon.py: {addon}: {rel} is missing')
    return sorted(names)


def method(name, data):
    """How the zip holds the file `name`: an .erp the launcher can update in parts is stored, unless compressing it
    saves a tenth or more. Its pieces are compressed already, so that is rare."""
    if name.lower().endswith('.erp') and len(data) >= IN_PARTS_MIN and len(zlib.compress(data)) * 10 > len(data) * 9:
        return zipfile.ZIP_STORED
    return zipfile.ZIP_DEFLATED


@contextmanager
def staged_zip(pkg):
    """Publish a finished ZIP only after all entries and the central directory are written."""
    with TemporaryDirectory(dir=os.path.dirname(pkg)) as stage:
        pending = os.path.join(stage, 'package.zip')
        with zipfile.ZipFile(pending, 'w') as archive:
            yield archive
        os.replace(pending, pkg)


def main():
    args = sys.argv[1:]
    ext = 'zip' if '--zip' in args else 'swoftyaddon'
    args = [a for a in args if a != '--zip']
    extra = []
    while '--with' in args:
        at = args.index('--with')
        if at + 1 >= len(args):
            sys.exit(__doc__)
        extra.append(args[at + 1])
        del args[at:at + 2]
    if len(args) != 2:
        sys.exit(__doc__)
    addon, out = args
    m = json.load(open(os.path.join(addon, 'swofty.json')))
    rels = wanted(m)
    ops = m.get('operations', {})
    for key in ('database', 'erp', 'ui', 'assets'):
        for rel in ops.get(key, []):
            rels += sources(addon, rel)
    for rel in ops.get('hud', []):
        rels += named_files(addon, rel)
    rels += data_paths(addon)
    rels += shader_files(addon, m)
    for rel in extra:
        if not inside(addon, rel):
            sys.exit(f'pack_addon.py: {addon}: {rel} is missing')
        rels.append(rel.replace('\\', '/'))
    names = collect(addon, rels)
    os.makedirs(out, exist_ok=True)
    pkg = os.path.join(out, f"{m['id']}.{ext}")
    with staged_zip(pkg) as z:
        for name in names:
            info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            info.external_attr = 0o644 << 16
            with open(os.path.join(addon, name), 'rb') as f:
                info.file_size = os.fstat(f.fileno()).st_size
                if name.lower().endswith('.erp') and info.file_size >= IN_PARTS_MIN:
                    data = f.read()
                    info.compress_type = method(name, data)
                    z.writestr(info, data)
                    del data
                else:
                    info.compress_type = zipfile.ZIP_DEFLATED
                    with z.open(info, 'w') as target:
                        shutil.copyfileobj(f, target, length=1 << 20)
    print(f"packaged {pkg}: {', '.join(names)}")


if __name__ == '__main__':
    main()
