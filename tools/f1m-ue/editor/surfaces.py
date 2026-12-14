"""Drivable ground for a track level: collision and the game's physical materials on its surface meshes. Runs in the
editor on a level import_track.py built (import_track.py also calls apply() itself):

    UnrealEditor-Cmd.exe F1Manager24.uproject -run=pythonscript -unattended -nullrhi
        -script="<this file> --name Jerez"

The race needs ground under the line: a race run on a level without any (milestone 1's test loop, its road off the
line and no collision) lost 5 of 20 cars in 8 laps and had a lap 1 red flag, like the Jerez line run over Bahrain's
scenery. A mesh with any surface material (the material's own name, after its folders: asphalt, road, marking, pit
lane, Sviter's track_lt/grid_lt/line_lt and line decals, kerb, rumble, gravel, sand, grass, concrete) gets
complex-as-simple collision and its actors block all; each of those materials gets the game's physical material
for it, /Game/Data/PhysicalMaterials/PM_* (pakchunk1_s5). Those are referenced by path like every game asset (a
stand-in at the same path in the project, never shipped).
"""

import argparse
import os
import sys

import unreal

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import glb  # noqa: E402

PM_DIR = '/Game/Data/PhysicalMaterials'
SURFACES = [(pattern, pm) for pattern, pm, _ in glb.SURFACES]
TAG = 'swofty.placeholder'


def log(msg):
    unreal.log('f1m-ue: ' + msg)
    print('f1m-ue: ' + msg, flush=True)


def surface_of(material):
    if material is None:
        return None
    return glb.surface_pm(str(material.get_name()))


def physical_material(name, made):
    if name in made:
        return made[name]
    path = f'{PM_DIR}/{name}'
    lib = unreal.EditorAssetLibrary
    if lib.does_asset_exist(path):
        pm = lib.load_asset(path)
    else:
        pm = unreal.AssetToolsHelpers.get_asset_tools().create_asset(name, PM_DIR, unreal.PhysicalMaterial,
                                                                     unreal.PhysicalMaterialFactoryNew())
        lib.set_metadata_tag(pm, TAG, '1')
        lib.save_loaded_asset(pm)
    made[name] = pm
    return pm


def bounds(actors):
    lo, hi = [float('inf')] * 3, [float('-inf')] * 3
    for actor in actors:
        if not isinstance(actor, unreal.StaticMeshActor):
            continue
        origin, extent = actor.get_actor_bounds(False)
        for k, (o, e) in enumerate(((origin.x, extent.x), (origin.y, extent.y), (origin.z, extent.z))):
            lo[k], hi[k] = min(lo[k], o - e), max(hi[k], o + e)
    return [lo, hi] if lo[0] <= hi[0] else None


def apply(actors):
    unreal.AssetRegistryHelpers.get_asset_registry().scan_paths_synchronous([PM_DIR], True)
    made, meshes, mics, solid_actors = {}, {}, {}, []
    for actor in actors:
        if not isinstance(actor, unreal.StaticMeshActor):
            continue
        comp = actor.static_mesh_component
        mesh = comp.static_mesh
        if mesh is None or not str(mesh.get_path_name()).startswith('/Game/SwoftyTracks/'):
            continue
        key = str(mesh.get_path_name())
        if key not in meshes:
            found = False
            for slot in mesh.get_editor_property('static_materials'):
                mi = slot.get_editor_property('material_interface')
                pm = surface_of(mi)
                if pm:
                    found = True
                    mics[str(mi.get_path_name())] = (mi, pm)
            meshes[key] = (mesh, found)
        if not meshes[key][1]:
            continue
        comp.set_collision_profile_name('BlockAll')
        comp.set_collision_enabled(unreal.CollisionEnabled.QUERY_AND_PHYSICS)
        solid_actors.append(actor)
    for mesh, found in meshes.values():
        if found:
            body = mesh.get_editor_property('body_setup')
            body.set_editor_property('collision_trace_flag', unreal.CollisionTraceFlag.CTF_USE_COMPLEX_AS_SIMPLE)
            mesh.modify()
            unreal.EditorAssetLibrary.save_loaded_asset(mesh)
    for mi, pm in mics.values():
        mi.set_editor_property('phys_material', physical_material(pm, made))
        unreal.EditorAssetLibrary.save_loaded_asset(mi)
    counts = {}
    for _, pm in mics.values():
        counts[pm] = counts.get(pm, 0) + 1
    solid = sum(1 for _, found in meshes.values() if found)
    box = bounds(solid_actors)
    log(f'surfaces: {solid} of {len(meshes)} meshes collide ({len(solid_actors)} actors, bounds {box}); '
        f'materials {counts}')
    return dict(meshes=solid, actors=len(solid_actors), materials=counts, bounds=box)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--name', required=True)
    a = ap.parse_args()
    level = f'/Game/SwoftyTracks/{a.name}/Lvl_{a.name}'
    les = unreal.get_editor_subsystem(unreal.LevelEditorSubsystem)
    if not les.load_level(level):
        raise RuntimeError(f'could not open {level}')
    apply(unreal.get_editor_subsystem(unreal.EditorActorSubsystem).get_all_level_actors())
    les.save_current_level()
    log('done')


if __name__ == '__main__':
    main()
