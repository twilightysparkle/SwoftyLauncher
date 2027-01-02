"""plan_track.py <port-export out dir> <out dir> [--name Hanoi]: plans a port's LODs and texture caps for the UE
import of its track.glb. Host Python, no editor.

The import names every placed mesh with glb.py's mesh_names, so the names here are the imported assets' names.
Writes into <out dir>:
- lods.glb: the creator's unplaced LOD meshes (<mesh>_xN:lodN), each named <asset>_LOD<n> and placed once at the
  origin, with glb.meshes_only's materials (names alone, no textures) under the neutral names import_track.py gives
  its material instances and slots (MI_ + glb.neutral_material_name), so lods_track.py's slot matching holds.
- plan.json: per base mesh its LOD chain, the meshes to reduce in the engine, texture size caps (1024, 4096 for
  terrain, by default), the provenance-flagged models, and the budget before and after.
"""

import argparse
import collections
import copy
import json
import os
import re
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import glb  # noqa: E402

LOD = re.compile(r'^(.*)_x(\d+):lod(\d+)$')
REDUCE = [1.0, 0.5, 0.25, 0.12]
SCREEN = [1.0, 0.4, 0.15, 0.05]


def tris(doc, mesh):
    acc = doc['accessors']
    t = 0
    for p in mesh['primitives']:
        t += (acc[p['indices']]['count'] if 'indices' in p else acc[p['attributes']['POSITION']]['count']) // 3
    return t


def png_side(path):
    try:
        with open(path, 'rb') as f:
            h = f.read(24)
    except OSError:
        return None
    if h[:8] != b'\x89PNG\r\n\x1a\n':
        return None
    w, hh = struct.unpack('>II', h[16:24])
    return max(w, hh)


def texture_uses(doc, meshes):
    uses = collections.defaultdict(set)
    slots = {'baseColorTexture': 'base', 'metallicRoughnessTexture': 'orm'}
    used = {p['material'] for i in meshes for p in doc['meshes'][i]['primitives'] if 'material' in p}
    for k in sorted(used):
        m = doc['materials'][k]
        pbr = m.get('pbrMetallicRoughness', {})
        for key, use in slots.items():
            if key in pbr:
                uses[doc['textures'][pbr[key]['index']]['source']].add(use)
        for key, use in (('normalTexture', 'normal'), ('occlusionTexture', 'orm'), ('emissiveTexture', 'emissive')):
            if key in m:
                uses[doc['textures'][m[key]['index']]['source']].add(use)
    return uses


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument('src')
    ap.add_argument('out')
    ap.add_argument('--name')
    ap.add_argument('--instance-min', type=int, default=10)
    ap.add_argument('--reduce-min-tris', type=int, default=20000)
    ap.add_argument('--reduce-min-placed', type=int, default=200000)
    ap.add_argument('--cap', type=int, default=1024)
    ap.add_argument('--terrain-cap', type=int, default=4096)
    a = ap.parse_args(argv)
    os.makedirs(a.out, exist_ok=True)
    doc, binary = glb.read(os.path.join(a.src, 'track.glb'))
    meshes = doc['meshes']
    names = [m.get('name') or f'Mesh{i}' for i, m in enumerate(meshes)]
    mt = [tris(doc, m) for m in meshes]
    uses = collections.Counter(doc['nodes'][n]['mesh'] for n, _ in glb.world_nodes(doc)
                               if 'mesh' in doc['nodes'][n])
    by_name = collections.defaultdict(list)
    for i, n in enumerate(names):
        by_name[n].append(i)

    chains = collections.defaultdict(dict)
    lod_of = {}
    for i, n in enumerate(names):
        m = LOD.match(n)
        if m and not uses.get(i):
            for b in by_name.get(m.group(1), []):
                chains[b][int(m.group(3))] = i
            lod_of[i] = m.group(1)

    new_name = glb.mesh_names(doc)
    keep = sorted(new_name)
    stray = sorted(set(keep) & set(lod_of))
    if stray:
        print(f'warning: {len(stray)} LOD meshes are placed or kept by the import: {names[stray[0]]}...')

    lods = glb.meshes_only(doc, {})
    for k, m in enumerate(lods['materials']):
        m['name'] = 'MI_' + glb.neutral_material_name(doc['materials'][k].get('name') or f'Material{k}')
    lod_rows = {}
    for b, chain in sorted(chains.items()):
        if b not in new_name or not uses.get(b):
            continue
        row = []
        for level, i in sorted(chain.items()):
            m = copy.deepcopy(meshes[i])
            m['name'] = f'{new_name[b]}_LOD{level}'
            m.setdefault('extras', {})['source_name'] = names[i]
            lods['nodes'].append({'name': m['name'], 'mesh': len(lods['meshes'])})
            lods['meshes'].append(m)
            row.append({'lod': level, 'mesh': m['name'], 'triangles': mt[i]})
        lod_rows[new_name[b]] = row
    lods['scenes'] = [{'nodes': list(range(len(lods['nodes'])))}]
    lods['scene'] = 0
    glb.write(os.path.join(a.out, 'lods.glb'), lods, binary)

    manifest = json.load(open(os.path.join(a.src, 'manifest.json')))
    flagged = {}
    for f in manifest.get('provenance', {}).get('flagged_models', []):
        model = f.get('model', '')
        stem = re.sub(r'\.idf.*$', '', model.rsplit('/', 1)[-1])
        flagged[stem] = f.get('flag')

    reduce = []
    instanced = []
    rows = []
    lod0 = far = 0
    for i in keep:
        c = uses.get(i, 0)
        if not c:
            continue
        n = new_name[i]
        chain = lod_rows.get(n, [])
        last = chain[-1]['triangles'] if chain else mt[i]
        terrain = 'terrain' in names[i].lower()
        gen = (not chain or last > 0.3 * mt[i]) and not terrain and (
            mt[i] >= a.reduce_min_tris or mt[i] * c >= a.reduce_min_placed)
        if gen:
            reduce.append({'mesh': n, 'triangles': mt[i], 'placed': c, 'source_lods': len(chain),
                           'percent_triangles': REDUCE, 'screen_size': SCREEN})
            last = mt[i] * REDUCE[-1]
        if c >= a.instance_min:
            instanced.append({'mesh': n, 'placed': c})
        lod0 += mt[i] * c
        far += last * c
        stem = glb.short_name(names[i])
        rows.append((mt[i] * c, n, mt[i], c, len(chain), flagged.get(stem)))

    uses_t = texture_uses(doc, set(new_name) & set(glb.placed_meshes(doc)))
    caps = {}
    sides = collections.Counter()
    for k, im in enumerate(doc.get('images', [])):
        uri = im.get('uri')
        if not uri:
            continue
        side = png_side(os.path.join(a.src, uri))
        if side is None:
            continue
        cap = a.terrain_cap if '/terrain/' in uri else a.cap
        sides[side] += 1
        if side > cap and k in uses_t:
            assets = sorted({glb.neutral_texture_name(im.get('name') or t.get('name') or f'Image{k}')
                             for t in doc['textures'] if t.get('source') == k})
            caps[uri] = {'image': k, 'assets': assets, 'side': side, 'max_texture_size': cap,
                         'uses': sorted(uses_t[k])}

    def texels(limit=None):
        t = 0
        for k, im in enumerate(doc.get('images', [])):
            uri = im.get('uri')
            side = uri and png_side(os.path.join(a.src, uri))
            if not side or k not in uses_t:
                continue
            s = min(side, limit(uri)) if limit else side
            t += s * s * 4 / 3
        return t

    flagged_placed = sum(r[0] for r in rows if r[5])
    plan = {
        'name': a.name or os.path.basename(os.path.abspath(a.src)).split('.')[-1].capitalize(),
        'source': os.path.abspath(os.path.join(a.src, 'track.glb')),
        'budget': {
            'meshes_placed': len(rows), 'nodes': sum(r[3] for r in rows),
            'placed_triangles_lod0': lod0, 'placed_triangles_last_lod': int(far),
            'flagged_models_placed_triangles': flagged_placed,
            'materials': len(doc.get('materials', [])),
            'images_used': len(uses_t), 'texture_sides': dict(sorted(sides.items())),
            'texels_used_mips': int(texels()),
            'texels_used_mips_capped': int(texels(lambda u: a.terrain_cap if '/terrain/' in u else a.cap)),
        },
        'lods': lod_rows,
        'reduce': reduce,
        'instance_candidates': sorted(instanced, key=lambda r: -r['placed']),
        'texture_caps': caps,
        'flagged_models': [{'mesh': r[1], 'flag': r[5], 'triangles': r[2], 'placed': r[3]}
                           for r in sorted(rows, reverse=True) if r[5]],
        'heaviest': [{'mesh': r[1], 'placed_triangles': r[0], 'triangles': r[2], 'placed': r[3],
                      'source_lods': r[4], 'flag': r[5]} for r in sorted(rows, reverse=True)[:25]],
    }
    json.dump(plan, open(os.path.join(a.out, 'plan.json'), 'w'), indent=1)
    b = plan['budget']
    print(f"{plan['name']}: {b['meshes_placed']} meshes on {b['nodes']} nodes, {b['placed_triangles_lod0']:,} placed "
          f"triangles at LOD0, {b['placed_triangles_last_lod']:,} at the last LOD; {len(lod_rows)} source chains "
          f"({sum(len(r) for r in lod_rows.values())} LOD meshes), {len(reduce)} to reduce, {len(instanced)} instance "
          f"candidates, {len(caps)} textures capped; texels {b['texels_used_mips']:,} -> "
          f"{b['texels_used_mips_capped']:,}; flagged models carry {flagged_placed:,} placed triangles")


if __name__ == '__main__':
    main()
