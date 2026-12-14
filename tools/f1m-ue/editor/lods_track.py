"""Applies plan_track.py's plan.json to a track import_track.py has built from port-export's track.glb. Runs in the
editor, as a cook job's post (`uelane <lane> cook <Name> in/<x>/track.glb --post tools/lods_track.py --plan
in/<x>/plan.json --lods in/<x>/lods.glb`), or by hand:

    UnrealEditor-Cmd.exe F1Manager24.uproject -run=pythonscript -unattended -nullrhi
        -script="<this file> --plan <plan.json> --lods <lods.glb> [--report <json>]"

- Imports lods.glb into /Game/SwoftyTracks/<name>/_Lods, sets each LOD mesh as the next LOD of its base mesh in
  Meshes/ (the material slots are matched by name, so the base mesh's materials carry over: plan_track.py writes lods.glb's
  materials under the neutral names import_track.py gives the base meshes' slots), then deletes _Lods.
- Gives the meshes plan.json lists under "reduce" engine-reduced LODs instead (their source chains stop too early).
- Caps the textures plan.json lists under "texture_caps" at their max_texture_size.
"""

import argparse
import json
import os
import sys
import traceback

import unreal

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import glb  # noqa: E402

ROOT = '/Game/SwoftyTracks'
WARNINGS = []


def log(msg):
    unreal.log('f1m-ue: ' + msg)
    print('f1m-ue: ' + msg, flush=True)


def warn(msg):
    WARNINGS.append(msg)
    unreal.log_warning('f1m-ue: ' + msg)
    print('f1m-ue: warning: ' + msg, flush=True)


def safe(name):
    return glb.safe_name(name)


def meshes_lib():
    if getattr(unreal, 'StaticMeshEditorSubsystem', None) is None:
        unreal.load_module('StaticMeshEditor')
    sub = getattr(unreal, 'StaticMeshEditorSubsystem', None)
    lib = unreal.get_editor_subsystem(sub) if sub is not None else None
    if lib is None:
        raise RuntimeError('StaticMeshEditorSubsystem is not available in this editor, so no LOD can be set')
    return lib


def import_glb(path, dest):
    manager = unreal.InterchangeManager.get_interchange_manager_scripted()
    params = unreal.ImportAssetParameters()
    params.set_editor_property('is_automated', True)
    if not manager.import_asset(dest, unreal.InterchangeManager.create_source_data(path), params):
        warn(f'interchange reported a failed import of {path}')
    unreal.EditorAssetLibrary.save_directory(dest, only_if_is_dirty=True, recursive=True)
    return [str(p) for p in unreal.EditorAssetLibrary.list_assets(dest, recursive=True)]


def by_name(paths, cls):
    out = {}
    for p in paths:
        a = unreal.load_asset(p)
        if isinstance(a, cls):
            out[safe(str(a.get_name())).lower()] = a
    return out


def find(index, name):
    n = safe(name).lower()
    return index.get(n) or index.get('sm_' + n)


def attach(plan, lods_glb, root, lib, report):
    staging = f'{root}/_Lods'
    if unreal.EditorAssetLibrary.does_directory_exist(staging):
        unreal.EditorAssetLibrary.delete_directory(staging)
    lod_meshes = by_name(import_glb(lods_glb, staging), unreal.StaticMesh)
    base = by_name(unreal.EditorAssetLibrary.list_assets(f'{root}/Meshes', recursive=True), unreal.StaticMesh)
    log(f'{len(lod_meshes)} LOD meshes imported, {len(base)} meshes in {root}/Meshes')
    reduced = {r['mesh'] for r in plan.get('reduce', [])}
    done = 0
    for mesh_name, chain in plan.get('lods', {}).items():
        if mesh_name in reduced:
            continue
        mesh = find(base, mesh_name)
        if mesh is None:
            if chain:
                warn(f'{mesh_name}: not in Meshes/, its {len(chain)} LODs are left out')
            continue
        dest = 1
        for row in chain:
            src = find(lod_meshes, row['mesh'])
            if src is None:
                warn(f'{row["mesh"]}: the LOD mesh did not import')
                break
            got = lib.set_lod_from_static_mesh(mesh, dest, src, 0, True)
            if got != dest:
                warn(f'{mesh_name}: LOD {dest} from {row["mesh"]} failed ({got})')
                break
            dest += 1
        if dest > 1:
            unreal.EditorAssetLibrary.save_loaded_asset(mesh)
            done += 1
            report['lods'][mesh_name] = dest
    unreal.EditorAssetLibrary.delete_directory(staging)
    log(f'source LODs set on {done} meshes')
    for r in plan.get('reduce', []):
        mesh = find(base, r['mesh'])
        if mesh is None:
            warn(f'{r["mesh"]}: not in Meshes/, not reduced')
            continue
        options = unreal.EditorScriptingMeshReductionOptions()
        options.set_editor_property('auto_compute_lod_screen_size', False)
        options.set_editor_property('reduction_settings', [
            unreal.EditorScriptingMeshReductionSettings(percent_triangles=p, screen_size=s)
            for p, s in zip(r['percent_triangles'], r['screen_size'])])
        got = lib.set_lods(mesh, options)
        if got != len(r['percent_triangles']):
            warn(f'{r["mesh"]}: reduction made {got} LODs, not {len(r["percent_triangles"])}')
        unreal.EditorAssetLibrary.save_loaded_asset(mesh)
        report['reduced'][r['mesh']] = got


def cap(plan, root, report):
    textures = {}
    for p in unreal.EditorAssetLibrary.list_assets(f'{root}/Textures', recursive=True):
        textures[p.rsplit('/', 1)[-1].split('.')[0]] = p
    for uri, c in plan.get('texture_caps', {}).items():
        names = [n for n in textures for a in c['assets'] if n == a or n.startswith(a + '_')]
        if not names:
            warn(f'{uri}: no texture asset named {c["assets"]}')
            continue
        for n in names:
            t = unreal.load_asset(textures[n])
            t.set_editor_property('max_texture_size', int(c['max_texture_size']))
            unreal.EditorAssetLibrary.save_loaded_asset(t)
            report['capped'][n] = c['max_texture_size']


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--plan', required=True)
    ap.add_argument('--lods', required=True)
    ap.add_argument('--report')
    a = ap.parse_args()
    report = dict(lods={}, reduced={}, capped={}, warnings=WARNINGS)
    ok = True
    try:
        plan = json.load(open(a.plan))
        root = f'{ROOT}/{safe(plan["name"])}'
        if not unreal.EditorAssetLibrary.does_directory_exist(f'{root}/Meshes'):
            raise RuntimeError(f'{root}/Meshes is missing: run editor/import_track.py on the track first')
        attach(plan, a.lods, root, meshes_lib(), report)
        cap(plan, root, report)
    except Exception as e:
        traceback.print_exc()
        report['error'] = str(e)
        ok = False
    if a.report:
        os.makedirs(os.path.dirname(os.path.abspath(a.report)), exist_ok=True)
        json.dump(report, open(a.report, 'w'), indent=1)
    log('done' if ok else 'FAILED: ' + report['error'])


main()
