"""Builds a track's scenery level in the F1Manager24 cook project from port-export's output. Runs in the editor:

    UnrealEditor-Cmd.exe F1Manager24.uproject -run=pythonscript -unattended -nullrhi
        -script="<this file> --name Jerez --glb <track.glb> [--substitutions <json> --substitutes <json>
                 --catalog <json>] [--work <dir>] [--report <json>]"

Everything it makes goes under /Game/SwoftyTracks/<name>/: Meshes, Textures, Materials, the level Lvl_<name> and the
label that puts the folder in its own cook chunk.

- Axes: it first imports a calibration box (glb.calibration) and reads back its bounds, which gives the matrix M the
  engine's glTF importer maps glTF to UE with. Every actor then gets K * P * M^-1, so the level matches the
  pipeline's fixed mapping glb.K whatever the importer does (P is a node's or a substitution's glTF placement).
- Meshes come from the engine's glTF importer, into a staging folder; then they move to Meshes/. The importer
  names a mesh asset after a node and bakes that node's transform in, and leaves out meshes on no node, so it gets a
  copy of the glb (glb.meshes_only, in --work) with each placed mesh once, under a node of its own short unique name
  (glb.mesh_names) with no transform and no textures. Every asset then matches its glb mesh by name, holds the mesh
  in its own space, and gets one actor per node of the glb that places it. The creator's unplaced LOD meshes are
  left out.
- Materials are always our own MaterialInstanceConstants of the glTF masters the game itself ships
  (/Interchange/gltf/..., cooked into the game's pakchunk0), so no material of ours needs shaders compiled to match
  the game's: base colour, metallic-roughness, normal, occlusion and emissive textures and factors from the glb.
  Textures are extracted from the glb and imported with their colour space and compression set by use. M_Opaque is
  masked (alphaCutoff), and two-sided materials take the masters' _TS instances, so no material overrides a base
  property.
- Substitutions (port-export's substitutions.json: a stock F1 25 asset's kind and glTF placement) become
  StaticMeshActors of the game's own asset that the substitutes table maps them to. That asset is referenced by its
  path in the game's paks and never cooked by us: editor/placeholders.py makes a stand-in at the same path first.
  The substitutes table maps a stock id (or a kind) to {"asset": game package path, "yaw": deg, "scale": number or
  "fit", "offset": [x, y, z] cm}; "fit" scales the game asset's size (from the table or --catalog, catalog.py's
  output from the game's asset registry) to the placement's. A glb image that is a stock texture (extras.stock or
  uri "stock:<id>") becomes a reference to the game texture its table entry names, the same way.
- Actors: StaticMeshActor, static. Surface meshes (asphalt, kerbs, grass, gravel...) collide and carry the game's
  physical materials (editor/surfaces.py); everything else has no collision.
"""

import argparse
import json
import math
import os
import sys
import traceback

import unreal

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import glb  # noqa: E402

sys.path.insert(0, HERE)
import surfaces  # noqa: E402

ROOT = '/Game/SwoftyTracks'
GLTF_MI = '/Interchange/gltf/MaterialInstances_MR/'
PARENTS = {
    'OPAQUE': GLTF_MI + 'MI_Opaque',
    'MASK': GLTF_MI + 'MI_Opaque',
    'BLEND': GLTF_MI + 'MI_Translucent',
    'UNLIT': GLTF_MI + 'MI_Opaque_Unlit',
}
WARNINGS = []


def log(msg):
    unreal.log('f1m-ue: ' + msg)
    print('f1m-ue: ' + msg, flush=True)


def warn(msg):
    WARNINGS.append(msg)
    unreal.log_warning('f1m-ue: ' + msg)
    print('f1m-ue: warning: ' + msg, flush=True)


def asset_tools():
    return unreal.AssetToolsHelpers.get_asset_tools()


def safe(name):
    out = ''.join(c if c.isalnum() or c == '_' else '_' for c in name)
    return out.strip('_') or 'Unnamed'


def listed(dest):
    if not unreal.EditorAssetLibrary.does_directory_exist(dest):
        return set()
    return {str(p).split('.')[0] for p in unreal.EditorAssetLibrary.list_assets(dest, recursive=True)}


def import_files(files, dest):
    manager = unreal.InterchangeManager.get_interchange_manager_scripted()
    out = []
    for f in files:
        before = listed(dest)
        params = unreal.ImportAssetParameters()
        params.set_editor_property('is_automated', True)
        if not manager.import_asset(dest, unreal.InterchangeManager.create_source_data(f), params):
            warn(f'interchange reported a failed import of {f}')
        after = listed(dest)
        new = sorted(after - before)
        if not new:
            stem = safe(os.path.splitext(os.path.basename(f))[0]).lower()
            new = sorted(p for p in after if p.rsplit('/', 1)[-1].lower().startswith(stem))
        out += new
    unreal.EditorAssetLibrary.save_directory(dest, only_if_is_dirty=True, recursive=True)
    return out


def loaded(paths, cls):
    out = []
    for p in paths:
        a = unreal.load_asset(p)
        if isinstance(a, cls):
            out.append(a)
    return out


def calibrate(work):
    path = os.path.join(work, 'calibration.glb')
    lo, hi = glb.calibration(path)
    dest = ROOT + '/_Calibration'
    meshes = loaded(import_files([path], dest), unreal.StaticMesh)
    if not meshes:
        raise RuntimeError('the engine imported no static mesh from the calibration glb: is a glTF importer '
                           '(Interchange) enabled?')
    box = meshes[0].get_bounding_box()
    mn = (box.min.x, box.min.y, box.min.z)
    mx = (box.max.x, box.max.y, box.max.z)
    for i in range(3):
        if abs(mn[i] + mx[i]) < 1e-3 * max(1.0, mx[i] - mn[i]):
            raise RuntimeError(f'the glTF importer recentred the calibration box (bounds {mn} {mx}); turn off '
                               'pivot recentring so vertex positions stay as in the glb')
    m = glb.solve_axes(lo, hi, mn, mx)
    log(f'glTF importer axes: UE = {m} * gltf (bounds {mn} .. {mx})')
    unreal.EditorAssetLibrary.delete_directory(dest)
    return m


def transform_of(m4):
    t, q, s = glb.decompose(m4)
    rot = unreal.Quat(q[0], q[1], q[2], q[3]).rotator()
    return unreal.Transform(unreal.Vector(*t), rot, unreal.Vector(*s))


def correction4(m):
    c = glb.correction(m)
    return [list(c[0]) + [0.0], list(c[1]) + [0.0], list(c[2]) + [0.0], [0.0, 0.0, 0.0, 1.0]]


class Textures:
    def __init__(self, doc, binary, work, dest, table):
        self.doc, self.bin, self.work, self.dest, self.table = doc, binary, work, dest, table
        self.done = {}

    def stock(self, image):
        img = self.doc['images'][image]
        sid = (img.get('extras') or {}).get('stock')
        if not sid and str(img.get('uri', '')).startswith('stock:'):
            sid = img['uri'][len('stock:'):]
        if not sid:
            return None, None
        rule = self.table.get(sid) or self.table.get('texture')
        if not rule:
            warn(f'image {image} is the stock texture {sid}, which has no substitute in the table; left out')
            return sid, None
        t = unreal.load_asset(rule['asset'])
        if t is None:
            warn(f'substitute {rule["asset"]} has no stand-in in the project: run editor/placeholders.py')
        return sid, t

    def get(self, texture_index, use):
        key = (texture_index, use)
        if key in self.done:
            return self.done[key]
        tex = self.doc['textures'][texture_index]
        image = tex.get('source')
        if image is None:
            warn(f'texture {texture_index} has no image source')
            self.done[key] = None
            return None
        sid, sub = self.stock(image)
        if sid:
            self.done[key] = sub
            return sub
        data, mime = glb.image_bytes(self.doc, self.bin, image)
        img = self.doc['images'][image]
        name = glb.neutral_texture_name(img.get('name') or tex.get('name') or f'Image{image}') + (
            '' if use == 'color' else f'_{use}')
        if data is None:
            src = os.path.join(os.path.dirname(self.doc.get('_path', self.work)), mime or '')
            if not mime or not os.path.exists(src):
                warn(f'image {image} is neither embedded nor next to the glb')
                self.done[key] = None
                return None
            data = open(src, 'rb').read()
            mime = 'image/png' if src.lower().endswith('.png') else 'image/jpeg'
        ext = '.png' if 'png' in (mime or '') else '.jpg'
        path = os.path.join(self.work, 'textures', name + ext)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        open(path, 'wb').write(data)
        assets = loaded(import_files([path], self.dest), unreal.Texture2D)
        if not assets:
            warn(f'{path} did not import as a texture')
            self.done[key] = None
            return None
        t = assets[0]
        if use == 'normal':
            t.set_editor_property('srgb', False)
            t.set_editor_property('compression_settings', unreal.TextureCompressionSettings.TC_NORMALMAP)
            t.set_editor_property('flip_green_channel', True)
        elif use == 'orm':
            t.set_editor_property('srgb', False)
            t.set_editor_property('compression_settings', unreal.TextureCompressionSettings.TC_MASKS)
        unreal.EditorAssetLibrary.save_loaded_asset(t)
        self.done[key] = t
        return t


def parameter_names(parent):
    lib = unreal.MaterialEditingLibrary
    return ([str(n) for n in lib.get_texture_parameter_names(parent)],
            [str(n) for n in lib.get_scalar_parameter_names(parent)],
            [str(n) for n in lib.get_vector_parameter_names(parent)])


def pick(names, *wanted):
    low = {n.lower().replace('_', ''): n for n in names}
    for w in wanted:
        for k, n in low.items():
            if k == w:
                return n
    for w in wanted:
        for k, n in low.items():
            if w in k:
                return n
    return None


class Materials:
    def __init__(self, doc, textures, dest):
        self.doc, self.textures, self.dest = doc, textures, dest
        self.made = {}
        self.parents = {}

    def parent(self, path):
        if path not in self.parents:
            p = unreal.load_asset(path)
            if p is None:
                raise RuntimeError(f'{path} is missing: enable the Interchange plugin, whose glTF materials the '
                                   'game ships')
            self.parents[path] = (p, parameter_names(p))
        return self.parents[path]

    def get(self, index):
        if index in self.made:
            return self.made[index]
        m = self.doc['materials'][index] if index is not None else {'name': 'Default'}
        kind = 'UNLIT' if 'KHR_materials_unlit' in m.get('extensions', {}) else m.get('alphaMode', 'OPAQUE')
        parent_path = PARENTS[kind] + ('_TS' if m.get('doubleSided') else '')
        parent, (tex_names, scalar_names, vector_names) = self.parent(parent_path)
        name = 'MI_' + glb.neutral_material_name(m.get('name') or f'Material{index}')
        if kind == 'UNLIT' and m.get('alphaMode', 'OPAQUE') == 'BLEND':
            warn(f'{name}: unlit and blended; the glTF masters have no unlit translucent instance, so it is opaque')
        path = f'{self.dest}/{name}'
        if unreal.EditorAssetLibrary.does_asset_exist(path):
            unreal.EditorAssetLibrary.delete_asset(path)
        mic = asset_tools().create_asset(name, self.dest, unreal.MaterialInstanceConstant,
                                         unreal.MaterialInstanceConstantFactoryNew())
        lib = unreal.MaterialEditingLibrary
        lib.set_material_instance_parent(mic, parent)
        pbr = m.get('pbrMetallicRoughness', {})
        slots = [
            (pbr.get('baseColorTexture'), 'color', ('basecolortexture', 'basecolormap', 'basecolor')),
            (pbr.get('metallicRoughnessTexture'), 'orm', ('metallicroughnesstexture', 'metallicroughness')),
            (m.get('normalTexture'), 'normal', ('normaltexture', 'normalmap', 'normal')),
            (m.get('occlusionTexture'), 'orm', ('occlusiontexture', 'occlusion')),
            (m.get('emissiveTexture'), 'color', ('emissivetexture', 'emissive')),
        ]
        for ref, use, wanted in slots:
            if not ref:
                continue
            param = pick(tex_names, *wanted)
            tex = self.textures.get(ref['index'], use)
            if param and tex:
                lib.set_material_instance_texture_parameter_value(mic, param, tex)
            elif tex:
                warn(f'{name}: {parent_path} has no texture parameter for {wanted[0]} ({tex_names})')
            if ref.get('texCoord', 0):
                warn(f'{name}: {wanted[0]} uses TEXCOORD_{ref["texCoord"]}; the glTF masters read UV 0')
        scalars = [(pbr.get('metallicFactor', 1.0), ('metallicfactor', 'metallic')),
                   (pbr.get('roughnessFactor', 1.0), ('roughnessfactor', 'roughness')),
                   ((m.get('normalTexture') or {}).get('scale', 1.0), ('normalscale',)),
                   ((m.get('occlusionTexture') or {}).get('strength', 1.0), ('occlusionstrength',)),
                   (m.get('alphaCutoff', 0.5) if kind == 'MASK' else 0.0, ('alphacutoff',))]
        for value, wanted in scalars:
            param = pick(scalar_names, *wanted)
            if param:
                lib.set_material_instance_scalar_parameter_value(mic, param, float(value))
        vectors = [(pbr.get('baseColorFactor', [1, 1, 1, 1]), ('basecolorfactor',)),
                   (list(m.get('emissiveFactor', [0, 0, 0])) + [1.0], ('emissivefactor',))]
        for value, wanted in vectors:
            param = pick(vector_names, *wanted)
            if param:
                lib.set_material_instance_vector_parameter_value(mic, param, unreal.LinearColor(*value[:4]))
        lib.update_material_instance(mic)
        unreal.EditorAssetLibrary.save_loaded_asset(mic)
        self.made[index] = mic
        return mic


def primitive_materials(doc, mesh_index):
    return [p.get('material') for p in doc['meshes'][mesh_index].get('primitives', [])]


def rename_slots(mesh):
    """The importer names a slot after its glTF material, a path of the source game; the cooked slot takes its
    instance's neutral name instead (the instance's name, MI_<surface>_<hash>)."""
    slots = mesh.get_editor_property('static_materials')
    for k, slot in enumerate(slots):
        mi = slot.get_editor_property('material_interface')
        name = unreal.Name(str(mi.get_name()) if mi else f'slot_{k}')
        slot.set_editor_property('material_slot_name', name)
    mesh.set_editor_property('static_materials', slots)
    now = [str(s.get_editor_property('material_slot_name')) for s in mesh.get_editor_property('static_materials')]
    if any('eaid' in n or '/' in n for n in now):
        warn(f'{mesh.get_name()}: slot names still carry source paths: {now}')


def assign_materials(doc, mesh, materials, mesh_index):
    slots = mesh.get_editor_property('static_materials')
    wanted = primitive_materials(doc, mesh_index) if mesh_index is not None else []
    by_name = {safe(m.get('name') or '').lower(): i for i, m in enumerate(doc.get('materials', []))}
    for k, slot in enumerate(slots):
        slot_name = safe(str(slot.get_editor_property('material_slot_name'))).lower()
        index = by_name.get(slot_name)
        if index is None:
            index = by_name.get(slot_name.replace('mi_', '').replace('m_', ''))
        if index is None and k < len(wanted):
            index = wanted[k]
        mesh.set_material(k, materials.get(index))
    rename_slots(mesh)
    unreal.EditorAssetLibrary.save_loaded_asset(mesh)


def spawn(mesh, m4, label, cast_shadow=True):
    eas = unreal.get_editor_subsystem(unreal.EditorActorSubsystem)
    actor = eas.spawn_actor_from_class(unreal.StaticMeshActor, unreal.Vector(0, 0, 0), unreal.Rotator(0, 0, 0))
    comp = actor.static_mesh_component
    comp.set_static_mesh(mesh)
    comp.set_mobility(unreal.ComponentMobility.STATIC)
    comp.set_collision_profile_name('NoCollision')
    comp.set_collision_enabled(unreal.CollisionEnabled.NO_COLLISION)
    comp.set_editor_property('cast_shadow', cast_shadow)
    actor.set_actor_transform(transform_of(m4), False, True)
    actor.set_actor_label(label)
    return actor


def load_table(path, catalog_path):
    table = json.load(open(path)) if path else {}
    catalog = json.load(open(catalog_path)) if catalog_path else {}
    for rule in table.values():
        found = catalog.get(rule.get('asset', '').split('.')[0])
        if found and 'size' in found and 'size' not in rule:
            rule['size'] = found['size']
    return table


def substitutions(path, table):
    if not path:
        return 0
    placements = json.load(open(path))
    placements = placements.get('placements', placements) if isinstance(placements, dict) else placements
    placements = [p for p in placements if p.get('kind') != 'texture']
    count = 0
    missing = {}
    for k, p in enumerate(placements):
        rule = table.get(p.get('stock', '')) or table.get(p.get('kind', ''))
        if not rule:
            missing[p.get('stock') or p.get('kind')] = missing.get(p.get('stock') or p.get('kind'), 0) + 1
            continue
        mesh = unreal.load_asset(rule['asset'])
        if mesh is None:
            warn(f'substitute {rule["asset"]} has no stand-in in the project: run editor/placeholders.py')
            continue
        m = p['matrix']
        placement = [[m[c * 4 + r] for c in range(4)] for r in range(4)]
        local = substitute_local(rule, p)
        world = glb.matmul(glb.gltf_to_ue_matrix(placement), local)
        spawn(mesh, world, f'Sub_{safe(p.get("kind", "asset"))}_{k}')
        count += 1
    for what, n in sorted(missing.items()):
        warn(f'{n} placements of {what} have no substitute in the table; left out')
    return count


def substitute_local(rule, placement):
    """The game asset's own frame (UE axes, cm) to the stock asset's frame: a turn about Z, a scale, an offset."""
    yaw = math.radians(rule.get('yaw', 0.0))
    scale = rule.get('scale', 1.0)
    if scale == 'fit' and placement.get('size') and rule.get('size'):
        want = max(placement['size']) * 100.0
        scale = want / max(rule['size'])
    scale = float(scale)
    off = rule.get('offset', [0.0, 0.0, 0.0])
    c, s = math.cos(yaw) * scale, math.sin(yaw) * scale
    return [[c, -s, 0.0, off[0]], [s, c, 0.0, off[1]], [0.0, 0.0, scale, off[2]], [0.0, 0.0, 0.0, 1.0]]


def label(root, name):
    path = f'{root}/PAL_{name}'
    if unreal.EditorAssetLibrary.does_asset_exist(path):
        unreal.EditorAssetLibrary.delete_asset(path)
    factory = unreal.DataAssetFactory()
    factory.set_editor_property('data_asset_class', unreal.PrimaryAssetLabel)
    pal = asset_tools().create_asset(f'PAL_{name}', root, unreal.PrimaryAssetLabel, factory)
    rules = unreal.PrimaryAssetRules()
    rules.set_editor_property('priority', 1)
    rules.set_editor_property('chunk_id', 1)
    rules.set_editor_property('apply_recursively', False)
    rules.set_editor_property('cook_rule', unreal.PrimaryAssetCookRule.ALWAYS_COOK)
    pal.set_editor_property('rules', rules)
    pal.set_editor_property('label_assets_in_my_directory', True)
    unreal.EditorAssetLibrary.save_loaded_asset(pal)


def build(a):
    name = safe(a.name)
    root = f'{ROOT}/{name}'
    work = a.work or os.path.join(os.path.dirname(os.path.abspath(a.glb)), '_ue_work')
    os.makedirs(work, exist_ok=True)
    report = dict(name=name, root=root, level=f'{root}/Lvl_{name}', warnings=WARNINGS)
    unreal.AssetRegistryHelpers.get_asset_registry().scan_paths_synchronous(['/Game'], True)
    if unreal.EditorAssetLibrary.does_directory_exist(root):
        unreal.EditorAssetLibrary.delete_directory(root)
    m = calibrate(work)
    corr = correction4(m)
    report['importer_axes'] = m
    doc, binary = glb.read(a.glb)
    doc['_path'] = a.glb
    on_nodes = set(glb.placed_meshes(doc))
    names = {i: n for i, n in glb.mesh_names(doc).items() if i in on_nodes}
    source = os.path.join(work, f'{name}.meshes.glb')
    glb.write(source, glb.meshes_only(doc, names), binary)
    staging = f'{root}/_Import'
    imported = import_files([source], staging)
    meshes = loaded(imported, unreal.StaticMesh)
    if not meshes:
        raise RuntimeError(f'the glTF importer made no static mesh from {source}')
    log(f'{len(meshes)} static meshes for the {len(names)} placed meshes of {a.glb}')
    table = load_table(a.substitutes, a.catalog)
    textures = Textures(doc, binary, work, f'{root}/Textures', table)
    materials = Materials(doc, textures, f'{root}/Materials')
    index = {n.lower(): i for i, n in names.items()}
    placed = []
    for mesh in meshes:
        key = safe(str(mesh.get_name())).lower()
        i = index.get(key, index.get(key[3:]) if key.startswith('sm_') else None)
        if i is None:
            warn(f'{mesh.get_name()} is none of the placed meshes; left out')
            continue
        assign_materials(doc, mesh, materials, i)
        new = f'{root}/Meshes/{mesh.get_name()}'
        old = mesh.get_path_name().split('.')[0]
        if not unreal.EditorAssetLibrary.rename_asset(old, new):
            warn(f'could not move {old} to {new}')
        placed.append((unreal.load_asset(new) or mesh, i))
    unreal.EditorAssetLibrary.delete_directory(staging)
    missing = sorted(set(names) - {i for _, i in placed})
    if missing:
        warn(f'{len(missing)} placed meshes did not import: ' + ', '.join(names[i] for i in missing[:8]))
    level = report['level']
    les = unreal.get_editor_subsystem(unreal.LevelEditorSubsystem)
    if not les.new_level(level):
        raise RuntimeError(f'could not make the level {level}')
    nodes = {}
    for n, world in glb.world_nodes(doc):
        mi = doc['nodes'][n].get('mesh')
        if mi is not None:
            nodes.setdefault(mi, []).append((n, world))
    actors = 0
    for mesh, i in placed:
        for n, world in nodes[i]:
            node_name = doc['nodes'][n].get('name') or f'Node{n}'
            spawn(mesh, glb.matmul(glb.gltf_to_ue_matrix(world), corr), safe(node_name))
            actors += 1
    report['actors'] = actors
    report['substitutions'] = substitutions(a.substitutions, table)
    eas = unreal.get_editor_subsystem(unreal.EditorActorSubsystem)
    report['bounds'] = surfaces.bounds(eas.get_all_level_actors())
    report['surfaces'] = surfaces.apply(eas.get_all_level_actors())
    les.save_current_level()
    label(root, name)
    unreal.EditorAssetLibrary.save_directory(root)
    report['meshes'] = [str(mesh.get_path_name()) for mesh, _ in placed]
    report['materials'] = [str(mi.get_path_name()) for mi in materials.made.values()]
    report['textures'] = [str(t.get_path_name()) for t in textures.done.values() if t]
    return report


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--name', required=True)
    ap.add_argument('--glb', required=True)
    ap.add_argument('--substitutions')
    ap.add_argument('--substitutes')
    ap.add_argument('--catalog')
    ap.add_argument('--work')
    ap.add_argument('--report')
    a = ap.parse_args()
    try:
        report = build(a)
        ok = True
    except Exception as e:
        traceback.print_exc()
        report = dict(error=str(e), warnings=WARNINGS)
        ok = False
    if a.report:
        os.makedirs(os.path.dirname(os.path.abspath(a.report)), exist_ok=True)
        json.dump(report, open(a.report, 'w'), indent=1)
    log('done' if ok else 'FAILED: ' + report['error'])


main()
