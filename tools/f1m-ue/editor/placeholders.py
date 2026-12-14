"""Stand-ins at the game's own asset paths, so a level can reference the game's meshes and materials without copying
them. Runs in the editor:

    UnrealEditor-Cmd.exe F1Manager24.uproject -run=pythonscript -unattended -nullrhi
        -script="<this file> --assets <game-assets.json>"

game-assets.json lists the game assets a level uses: [{"path": "/Game/Environment/Props/SM_Garage", "class":
"StaticMesh"}, ...], class one of StaticMesh, Material, MaterialInstanceConstant, Texture2D. Each becomes a copy of an
engine basic asset at that path and name (a cube, the basic shape material, the default texture), tagged
swofty.placeholder (an earlier run's stand-ins are found after a scan of /Game, which a commandlet doesn't do by
itself). A cooked level then imports the game's package by the same path and object name, and the game
loads its own asset; the stand-ins are cooked into the project's chunk 0 and never shipped (iostore.py check refuses a
container holding anything outside /Game/SwoftyTracks/). A stand-in's geometry and bounds don't reach the game, so
substitutions use plain StaticMeshActors, never instanced or merged meshes whose cooked data would bake them in.
"""

import argparse
import json

import unreal

SOURCES = {
    'StaticMesh': '/Engine/BasicShapes/Cube',
    'Material': '/Engine/BasicShapes/BasicShapeMaterial',
    'Texture2D': '/Engine/EngineResources/DefaultTexture',
}
TAG = 'swofty.placeholder'


def log(msg):
    unreal.log('f1m-ue: ' + msg)
    print('f1m-ue: ' + msg, flush=True)


def make(path, cls):
    lib = unreal.EditorAssetLibrary
    if path.startswith(('/Game/SwoftyTracks/', '/Game/Swofty/')):
        raise ValueError(f'{path}: stand-ins never go under /Game/SwoftyTracks/ or /Game/Swofty/, which ship')
    if lib.does_asset_exist(path):
        existing = lib.load_asset(path)
        if lib.get_metadata_tag(existing, TAG) != '1':
            raise ValueError(f'{path} exists and is not a stand-in')
        return False
    folder, name = path.rsplit('/', 1)
    if cls == 'MaterialInstanceConstant':
        tools = unreal.AssetToolsHelpers.get_asset_tools()
        asset = tools.create_asset(name, folder, unreal.MaterialInstanceConstant,
                                   unreal.MaterialInstanceConstantFactoryNew())
        unreal.MaterialEditingLibrary.set_material_instance_parent(asset, lib.load_asset(SOURCES['Material']))
    elif cls in SOURCES:
        asset = lib.duplicate_asset(SOURCES[cls], path)
    else:
        raise ValueError(f'{path}: no stand-in for class {cls}')
    lib.set_metadata_tag(asset, TAG, '1')
    lib.save_loaded_asset(asset)
    return True


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--assets', required=True)
    a = ap.parse_args()
    made = kept = 0
    unreal.AssetRegistryHelpers.get_asset_registry().scan_paths_synchronous(['/Game'], True)
    for entry in json.load(open(a.assets)):
        if make(entry['path'], entry.get('class', 'StaticMesh')):
            made += 1
        else:
            kept += 1
    log(f'stand-ins: {made} made, {kept} already there')


main()
