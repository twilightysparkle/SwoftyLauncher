"""The game's own assets a track can reference instead of shipping copies, read from its asset registry.

    retoc asset-registry AssetRegistry.bin > ar.txt     (AssetRegistry.bin from pakchunk0-Windows.pak: repak get)
    catalog.py ar.txt <out.json> [--prefix /Game/] [--classes StaticMesh,Texture2D,MaterialInstanceConstant,Material]

Writes {package path: {class, ...}} with what a substitution needs: a StaticMesh's size in cm (the registry's
ApproxSize, full extents x y z), triangles, LODs and Nanite; a texture's dimensions, sRGB and compression; a material
instance's parent; a material's blend mode. The game's registry keeps these tags in its cooked build. The output is
the game's data: it stays in the working folders, never in the repo or an addon. editor/placeholders.py takes its
entries ({"path", "class"}) to make stand-ins at those paths.
"""

import argparse
import json
import re
import math

CLASSES = ['StaticMesh', 'Texture2D', 'MaterialInstanceConstant', 'Material']
FIELD = re.compile(r'^    (package_name|asset_name|asset_class): "(.*)",$')
TAG_NAME = re.compile(r'^\s+name: "(.*)",$')
TAG_VALUE = re.compile(r'^\s+value: "(.*)",$')
PARENT = re.compile(r"'([^']+)'")


def entries(lines):
    cur = None
    tag = None
    for line in lines:
        line = line.rstrip('\n')
        if line == 'AssetData {':
            cur = {'tags': {}}
            continue
        if cur is None:
            continue
        if line == '}':
            yield cur
            cur = None
            continue
        m = FIELD.match(line)
        if m:
            cur[m.group(1)] = m.group(2)
            continue
        m = TAG_NAME.match(line)
        if m and line.startswith(' ' * 12) and not line.startswith(' ' * 13):
            tag = m.group(1)
            continue
        m = TAG_VALUE.match(line)
        if m and tag and line.startswith(' ' * 12) and not line.startswith(' ' * 13):
            cur['tags'][tag] = m.group(1)
            tag = None


def number(s):
    try:
        return int(s)
    except (TypeError, ValueError):
        try:
            value = float(s)
            return value if math.isfinite(value) else None
        except (TypeError, ValueError):
            return None


def describe(cls, tags):
    out = {'class': cls}
    if cls == 'StaticMesh':
        size = tags.get('ApproxSize', '')
        parts = [number(p) for p in size.split('x')] if size else []
        if len(parts) == 3 and None not in parts:
            out['size'] = parts
        for key, tag in (('triangles', 'Triangles'), ('lods', 'LODs'), ('materials', 'Materials')):
            if number(tags.get(tag)) is not None:
                out[key] = number(tags[tag])
        if tags.get('NaniteEnabled') == 'True':
            out['nanite'] = True
    elif cls == 'Texture2D':
        dims = tags.get('Dimensions', '')
        parts = [number(p) for p in dims.split('x')] if dims else []
        if len(parts) == 2 and None not in parts:
            out['dimensions'] = parts
        if 'SRGB' in tags:
            out['srgb'] = tags['SRGB'] == 'True'
        if 'CompressionSettings' in tags:
            out['compression'] = tags['CompressionSettings']
    elif cls == 'MaterialInstanceConstant':
        m = PARENT.search(tags.get('Parent', ''))
        if m:
            out['parent'] = m.group(1).split('.')[0]
    elif cls == 'Material':
        if 'BlendMode' in tags:
            out['blend'] = tags['BlendMode']
    return out


def catalog(lines, prefix='/Game/', classes=CLASSES):
    out = {}
    for e in entries(lines):
        cls = e.get('asset_class')
        path = e.get('package_name', '')
        if cls not in classes or not path.startswith(prefix):
            continue
        if e.get('asset_name') != path.rsplit('/', 1)[-1]:
            continue
        out[path] = describe(cls, e['tags'])
    return dict(sorted(out.items()))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('dump')
    ap.add_argument('out')
    ap.add_argument('--prefix', default='/Game/')
    ap.add_argument('--classes', default=','.join(CLASSES))
    a = ap.parse_args()
    with open(a.dump, encoding='utf-8', errors='replace') as f:
        out = catalog(f, a.prefix, a.classes.split(','))
    with open(a.out, 'w') as f:
        json.dump(out, f, indent=0, separators=(',', ':'))
    counts = {}
    for v in out.values():
        counts[v['class']] = counts.get(v['class'], 0) + 1
    print(f'{a.out}: ' + ', '.join(f'{n} {c}' for c, n in sorted(counts.items())))


if __name__ == '__main__':
    main()
