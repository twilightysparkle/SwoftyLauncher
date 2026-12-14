"""Names a season car's imports and checks its folder. Runs in the editor after the lane's importer (car_import.py):

    UnrealEditor-Cmd.exe F1Manager24.uproject -run=pythonscript -unattended -nullrhi
        -script="<this file> --year 2021 --team RedBull"

The importer leaves the meshes at /Game/Swofty/Seasons/<year>/Cars/<team>/_imp_rig and _imp_body. They become SK_<team><year>
and SK_<team><year>_Body (the redirectors the move leaves are deleted), and the folder must then hold exactly the
rig, the body, MI_<team><year>_Livery and Textures/*, with nothing else and no _imp_ leftovers. The importer's stubs
at the game's own paths (Skeleton, m_car_bodywork) are outside the folder and are never shipped: run-car.ps1 cuts
only the folder out of the cook. Logs "f1m-ue: done" when the folder is right.
"""

import argparse

import unreal


def log(msg):
    unreal.log('f1m-ue: ' + msg)
    print('f1m-ue: ' + msg, flush=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--year', type=int, required=True)
    ap.add_argument('--team', required=True)
    a = ap.parse_args()
    lib = unreal.EditorAssetLibrary
    base = f'/Game/Swofty/Seasons/{a.year}/Cars/{a.team}'
    stem = f'SK_{a.team}{a.year}'
    unreal.AssetRegistryHelpers.get_asset_registry().scan_paths_synchronous([base], True)
    for old, new in (('_imp_rig', stem), ('_imp_body', stem + '_Body')):
        if not lib.does_asset_exist(f'{base}/{old}'):
            if lib.does_asset_exist(f'{base}/{new}'):
                continue
            raise SystemExit(f'{base}/{old} was not imported')
        if lib.does_asset_exist(f'{base}/{new}'):
            lib.delete_asset(f'{base}/{new}')
        if not lib.rename_asset(f'{base}/{old}', f'{base}/{new}'):
            raise SystemExit(f'renaming {old} to {new} failed')
        log(f'{old} -> {new}')
    for p in lib.list_assets(base, recursive=True, include_folder=False):
        obj = lib.load_asset(p)
        if obj is not None and obj.get_class().get_name() == 'ObjectRedirector':
            lib.delete_asset(p)
    want = {
        f'{base}/{stem}': 'SkeletalMesh',
        f'{base}/{stem}_Body': 'SkeletalMesh',
        f'{base}/MI_{a.team}{a.year}_Livery': 'MaterialInstanceConstant',
    }
    found = {}
    for p in lib.list_assets(base, recursive=True, include_folder=False):
        name = p.split('.')[0]
        found[name] = lib.load_asset(name).get_class().get_name()
    problems = []
    for name, cls in want.items():
        if found.get(name) != cls:
            problems.append(f'{name}: want {cls}, have {found.get(name)}')
    for name, cls in found.items():
        if name not in want and not name.startswith(base + '/Textures/'):
            problems.append(f'{name} ({cls}) is not part of a season car')
    if not any(n.startswith(base + '/Textures/') for n in found):
        problems.append(f'{base}/Textures/ is empty')
    for name in want:
        if found.get(name) == 'SkeletalMesh':
            mesh = lib.load_asset(name)
            skel = mesh.get_editor_property('skeleton')
            if skel is None:
                problems.append(f'{name}: no skeleton')
            else:
                log(f'{name} skeleton {skel.get_path_name()}')
    for p in problems:
        log('problem: ' + p)
    if problems:
        raise SystemExit(1)
    lib.save_directory(base, only_if_is_dirty=False, recursive=True)
    log(f'{len(found)} assets in {base}')
    log('done')


main()
