"""Picks F1 Manager's own asset for each stock F1 25 asset a track places, from port-export's substitutions.json.

    substitutes.py <substitutions.json> <catalog.json> <out dir> [--overrides <json>] [--rules <json>]

The rules (--rules, by default substitute-rules.json beside the catalog) name the game's own folders and textures,
so like the catalog they are the game's data: they stay in the working folders and the cook box's lane folders, never
in the repo or an addon. {"meshes": [[regex on kind or id, [package path prefixes], optional regex on the asset
name], ...], "textures": [[regex on a stock texture's role, the game's base colour texture], ...]}.

For each stock id it takes the kind's folders of the game (the first mesh rule that matches), and among their static
meshes (catalog.py's output) the
one whose size is closest to the stock asset's, axis by axis, as placed or turned 90 degrees about Z (a prefix not
starting with /Game/ matches anywhere in the path). The scale brings the sizes together (the geometric mean of the
three ratios, held to 0.5-2). --overrides ({stock id: rule}) wins over the pick. Writes
<out>/substitutes.json (stock id -> {asset, yaw, scale, offset, kind, size, score}) for editor/import_track.py and
<out>/game-assets.json ([{path, class}]) for editor/placeholders.py, and prints what it could not place.
Both pivots are taken to be at the base centre; a rule's offset (cm, the game asset's axes) fixes one that isn't.

Stock textures (substitutions.json textures[], which the addon's own materials use and track.glb carries without
pixels) get a game texture of the same role by the texture rules: an albedo the role's base colour texture, a
tangent-space normal the normal map beside it. Other channels (cavity, masks, macro, info maps) and roles with no
rule (blank, detail, decals, wear) stay out, so the material keeps its factors there. The game's textures are
referenced, never shipped, like its meshes.
"""

import argparse
import json
import math
import os
import re
import sys

BASE_COLOR = re.compile(r'base_?colou?r$', re.I)


def channel(texture):
    c = texture.get('channels', '')
    if c.startswith('rgb albedo') and 'macro tint' not in c:
        return 'color'
    if 'tangent space normal' in c:
        return 'normal'
    return None


def normal_beside(path, catalog):
    for name in ('normal', 'Normal', 'NRM', 'N'):
        q = BASE_COLOR.sub(name, path)
        if q != path and catalog.get(q, {}).get('class') == 'Texture2D':
            return q
    return None


def pick_textures(textures, catalog, rules):
    table, skipped = {}, {}
    for t in textures:
        sid, role, use = t.get('stock'), t.get('role', ''), channel(t)
        if not sid:
            continue
        rule = next((r for r in rules if re.search(r[0], role)), None)
        asset = None
        if rule and use == 'color':
            asset = rule[1] if catalog.get(rule[1], {}).get('class') == 'Texture2D' else None
        elif rule and use == 'normal':
            asset = normal_beside(rule[1], catalog)
        if asset:
            table[sid] = dict(asset=asset, kind='texture', role=role, use=use)
        else:
            skipped[sid] = f'{role or "no role"}, {t.get("channels", "unknown channels").split(" (")[0]}'
    return table, skipped


def under(path, prefixes):
    return any(path.startswith(pre) if pre.startswith('/Game/') else pre in path for pre in prefixes)


def ue_size(size_m):
    """Stock size in glTF axes (m) to UE axes (cm): UE x = glTF z, UE y = glTF x, UE z = glTF y."""
    x, y, z = size_m
    return [abs(z) * 100.0, abs(x) * 100.0, abs(y) * 100.0]


def fit(want, have):
    logs = [math.log(max(w, 1.0) / max(h, 1.0)) for w, h in zip(want, have)]
    mean = sum(logs) / 3
    score = sum(abs(v - mean) for v in logs) + 0.25 * abs(mean)
    return score, math.exp(mean)


def best(want, candidates, lo=0.5, hi=2.0):
    inside = outside = None
    for path, info in candidates:
        have = info['size']
        for yaw, h in ((0.0, have), (90.0, [have[1], have[0], have[2]])):
            score, scale = fit(want, h)
            found = (score, path, yaw, scale)
            if lo <= scale <= hi:
                if inside is None or score < inside[0]:
                    inside = found
            elif outside is None or score < outside[0]:
                outside = found
    return inside or outside


def pick(placements, catalog, rules, overrides=None):
    overrides = overrides or {}
    meshes = [(p, v) for p, v in catalog.items() if v.get('class') == 'StaticMesh' and v.get('size')]
    by_rule = {}
    table = {}
    unplaced = {}
    seen = {}
    for p in placements:
        if p.get('kind') == 'texture':
            continue
        sid = p.get('stock') or p.get('kind')
        if sid and sid not in seen and p.get('size'):
            seen[sid] = p
    for sid, p in sorted(seen.items()):
        if sid in overrides:
            table[sid] = dict(overrides[sid])
            continue
        key = f'{p.get("kind", "")} {sid}'.lower()
        rule = next((r for r in rules if re.search(r[0], key)), None)
        if not rule:
            unplaced[sid] = 'no rule'
            continue
        prefixes, name_rx = rule[1], rule[2] if len(rule) > 2 else None
        k = (tuple(prefixes), name_rx)
        if k not in by_rule:
            by_rule[k] = [(path, v) for path, v in meshes if under(path, prefixes)
                          and (not name_rx or re.search(name_rx, path.rsplit('/', 1)[1]))]
        want = ue_size(p['size'])
        found = best(want, by_rule[k])
        if not found:
            unplaced[sid] = f'nothing under {", ".join(prefixes)}'
            continue
        score, path, yaw, scale = found
        if not 0.5 <= scale <= 2.0:
            unplaced[sid] = f'closest {path} needs scale {scale:.2f}'
            continue
        table[sid] = dict(asset=path, yaw=yaw, scale=round(scale, 4), offset=[0.0, 0.0, 0.0],
                          kind=p.get('kind'), size=catalog[path]['size'], score=round(score, 3))
    for sid, rule in overrides.items():
        table.setdefault(sid, dict(rule))
    return table, unplaced


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('substitutions')
    ap.add_argument('catalog')
    ap.add_argument('out')
    ap.add_argument('--overrides')
    ap.add_argument('--rules')
    a = ap.parse_args()
    with open(a.substitutions, encoding='utf-8') as f:
        placements = json.load(f)
    textures = []
    if isinstance(placements, dict):
        textures = placements.get('textures', [])
        placements = placements.get('placements', [])
    with open(a.catalog, encoding='utf-8') as f:
        catalog = json.load(f)
    overrides = {}
    if a.overrides:
        with open(a.overrides, encoding='utf-8') as f:
            overrides = json.load(f)
    rules_path = a.rules or os.path.join(os.path.dirname(os.path.abspath(a.catalog)), 'substitute-rules.json')
    if not os.path.isfile(rules_path):
        sys.exit(f'no rules at {rules_path}: put substitute-rules.json beside the catalog or pass --rules')
    with open(rules_path, encoding='utf-8') as f:
        rules = json.load(f)
    if isinstance(rules, list):
        rules = {'meshes': rules}
    mesh_rules = [tuple(r) for r in rules.get('meshes', [])]
    texture_rules = [tuple(r) for r in rules.get('textures', [])]
    table, unplaced = pick(placements, catalog, mesh_rules, overrides)
    texture_table, skipped = pick_textures(textures, catalog, texture_rules)
    for sid, rule in texture_table.items():
        table.setdefault(sid, rule)
    os.makedirs(a.out, exist_ok=True)
    with open(os.path.join(a.out, 'substitutes.json'), 'w', encoding='utf-8') as f:
        json.dump(table, f, indent=1, sort_keys=True)
    assets = sorted({r['asset'] for r in table.values() if r.get('asset')})
    classes = {p: catalog.get(p, {}).get('class', 'StaticMesh') for p in assets}
    with open(os.path.join(a.out, 'game-assets.json'), 'w', encoding='utf-8') as f:
        json.dump([{'path': p, 'class': classes[p]} for p in assets], f, indent=1)
    print(f'{len(table) - len(texture_table)} stock assets placed and {len(texture_table)} stock textures matched with '
          f'{len(assets)} game assets; {len(unplaced)} not placed, {len(skipped)} textures left out')
    for sid, why in sorted(unplaced.items()):
        print(f'  {sid}: {why}')
    for sid, why in sorted(skipped.items()):
        print(f'  texture {sid}: {why}')


if __name__ == '__main__':
    main()
