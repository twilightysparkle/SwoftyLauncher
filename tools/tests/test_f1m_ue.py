import os
import struct
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'f1m-ue'))

import catalog
import gen_project
import glb
import iostore
import substitutes
from cityhash import name_id
from usmap import Usmap


def imported_bounds(lo, hi, m):
    corners = [(x, y, z) for x in (lo[0], hi[0]) for y in (lo[1], hi[1]) for z in (lo[2], hi[2])]
    pts = [tuple(sum(m[r][c] * p[c] for c in range(3)) for r in range(3)) for p in corners]
    return [min(p[i] for p in pts) for i in range(3)], [max(p[i] for p in pts) for i in range(3)]


def matmul3(a, b):
    return [[sum(a[r][k] * b[k][c] for k in range(3)) for c in range(3)] for r in range(3)]


class Axes(unittest.TestCase):
    def test_the_calibration_box_reads_back(self):
        with tempfile.TemporaryDirectory() as d:
            lo, hi = glb.calibration(os.path.join(d, 'c.glb'))
            doc, binary = glb.read(os.path.join(d, 'c.glb'))
        a = doc['accessors'][doc['meshes'][0]['primitives'][0]['attributes']['POSITION']]
        self.assertEqual((a['min'], a['max']), (list(lo), list(hi)))
        self.assertEqual(len(glb.accessor(doc, binary, 0)), 8)

    def test_any_importer_mapping_is_corrected_to_k(self):
        lo, hi = (1.0, 3.0, -12.0), (2.0, 7.0, -10.0)
        for m in (glb.K, ((0, 0, 100), (100, 0, 0), (0, 100, 0)), ((0, 0, -1), (1, 0, 0), (0, 1, 0)),
                  ((100, 0, 0), (0, 0, 100), (0, 100, 0))):
            solved = glb.solve_axes(lo, hi, *imported_bounds(lo, hi, m))
            self.assertEqual([[float(v) for v in r] for r in m], solved)
            k = matmul3(glb.correction(solved), solved)
            self.assertEqual([[round(v, 9) for v in r] for r in k], [list(r) for r in glb.K])

    def test_a_gltf_placement_moves_in_ue_axes(self):
        m = glb.gltf_to_ue_matrix(glb.node_matrix({'translation': [1, 2, 3], 'rotation': [0, 0.7071068, 0, 0.7071068]}))
        t, q, s = glb.decompose(m)
        self.assertEqual([round(v, 3) for v in t], [300.0, -100.0, 200.0])
        self.assertEqual([round(v, 4) for v in q], [0.0, 0.0, -0.7071, 0.7071])
        self.assertEqual([round(v, 4) for v in s], [1.0, 1.0, 1.0])
        self.assertEqual(glb.to_ue(glb.from_ue((10.0, -20.0, 30.0))), (10.0, -20.0, 30.0))


def zen(versioned):
    head = struct.pack('<IIIIIIiiiii', 1 if versioned else 0, 64, 0, 0, 0x80000200 if versioned else 0x80002200,
                       64, 44, 44, 44, 44, 44)
    return head + b'\0' * 20


def chunk(path, kind=iostore.KIND_PACKAGE):
    pid = name_id(iostore.package_name(path))
    return struct.pack('<QHBB', pid, 0, 0, kind)


class Containers(unittest.TestCase):
    def write(self, d, files):
        chunks, entries = [], {}
        for path, data, kind in files:
            c = chunk(path, kind)
            chunks.append((c, data, path, None))
            if kind == iostore.KIND_PACKAGE:
                entries[struct.unpack_from('<Q', c, 0)[0]] = dict(export_count=1, export_bundle_count=1,
                                                                   imports=[name_id('/Game/Stock/SM_Garage')],
                                                                   shaders=[])
        return iostore.write_container(d, 'src', chunks, entries)[0]

    def test_a_subset_keeps_only_the_prefix_and_checks(self):
        ours = 'F1Manager24/Content/SwoftyTracks/Test/Lvl_Test.umap'
        files = [(ours, zen(True), 1),
                 ('F1Manager24/Content/SwoftyTracks/Test/Meshes/SM_Road.uasset', zen(True), 1),
                 ('F1Manager24/Content/SwoftyTracks/Test/Meshes/SM_Road.ubulk', b'bulk' * 40000, 2),
                 ('F1Manager24/Content/Stock/SM_Garage.uasset', zen(False), 1)]
        with tempfile.TemporaryDirectory() as d:
            src = self.write(d, files)
            c = iostore.Container(src)
            self.assertEqual(sorted(c.paths), sorted(f[0] for f in files))
            self.assertEqual(c.read(c.paths[files[2][0]]), files[2][1])
            self.assertFalse(iostore.check(src, '/Game/SwoftyTracks/Test/'))
            out, n, packages = iostore.subset(src, 'F1Manager24/Content/SwoftyTracks/Test/', os.path.join(d, 'o'),
                                              'Test')
            self.assertEqual((n, packages), (3, 2))
            self.assertTrue(iostore.check(out[0], '/Game/SwoftyTracks/Test/'))
            sub = iostore.Container(out[0])
            self.assertEqual(sub.container_id, name_id('Test'))
            entry = sub.store_entries()[name_id('/Game/SwoftyTracks/Test/Lvl_Test')]
            self.assertEqual(entry['imports'], [name_id('/Game/Stock/SM_Garage')])
            self.assertTrue(os.path.getsize(out[2]) > 0)

    def test_an_unversioned_package_fails_the_check(self):
        with tempfile.TemporaryDirectory() as d:
            src = self.write(d, [('F1Manager24/Content/SwoftyTracks/Test/Lvl_Test.umap', zen(False), 1)])
            self.assertFalse(iostore.check(src, '/Game/SwoftyTracks/Test/'))

    def test_package_names(self):
        self.assertEqual(iostore.package_name('../../../F1Manager24/Content/A/B.umap'), '/Game/A/B')
        self.assertEqual(iostore.package_name('F1Manager24/Content/A/B.m.ubulk'), '/Game/A/B')
        self.assertIsNone(iostore.package_name('F1Manager24/Config/DefaultEngine.ini'))


TYPES = {t: i for i, t in enumerate(['Byte', 'Bool', 'Int', 'Float', 'Object', 'Name', 'Delegate', 'Double',
                                     'Array', 'Struct', 'Str', 'Text', 'Interface', 'MulticastDelegate',
                                     'WeakObject', 'LazyObject', 'AssetObject', 'SoftObject', 'UInt64', 'UInt32',
                                     'UInt16', 'Int64', 'Int16', 'Int8', 'Map', 'Set', 'Enum'])}


def usmap(path, enums, structs):
    names = []

    def n(s):
        if s not in names:
            names.append(s)
        return names.index(s)

    def typ(t):
        out = struct.pack('<B', TYPES[t[0]])
        if t[0] == 'Struct':
            out += struct.pack('<i', n(t[1]))
        elif t[0] in ('Array', 'Set'):
            out += typ(t[1])
        elif t[0] == 'Enum':
            out += typ(t[1]) + struct.pack('<i', n(t[2]))
        return out

    body = struct.pack('<I', len(enums))
    for name, values in enums.items():
        body += struct.pack('<iB', n(name), len(values)) + b''.join(struct.pack('<I', n(v)) for v in values)
    body += struct.pack('<I', len(structs))
    for name, (sup, props) in structs.items():
        body += struct.pack('<iiHH', n(name), n(sup) if sup else -1, len(props), len(props))
        for k, (pname, t) in enumerate(props):
            body += struct.pack('<HBi', k, 1, n(pname)) + typ(t)
    head = struct.pack('<i', len(names)) + b''.join(struct.pack('<B', len(s)) + s.encode() for s in names)
    payload = head + body
    open(path, 'wb').write(struct.pack('<HBBII', 0x30C4, 0, 0, len(payload), len(payload)) + payload)


class Project(unittest.TestCase):
    def test_the_project_copies_the_games_render_settings(self):
        with tempfile.TemporaryDirectory() as d:
            cfg = os.path.join(d, 'cfg')
            os.makedirs(os.path.join(cfg, 'Windows'))
            open(os.path.join(cfg, 'DefaultEngine.ini'), 'w').write(
                '[/Script/HardwareTargeting.HardwareTargetingSettings]\nTargetedHardwareClass=Desktop\n'
                '[/Script/Engine.RendererSettings]\nr.VirtualTextures=True\n[Audio]\nUseAudioMixer=false\n'
                '[/Script/WindowsTargetPlatform.WindowsTargetSettings]\n+D3D12TargetedShaderFormats=PCD3D_SM6\n'
                '[ConsoleVariables]\nr.A=1\n[ConsoleVariables]\nr.B=2\n')
            open(os.path.join(cfg, 'Windows', 'WindowsEngine.ini'), 'w').write('[ConsoleVariables]\nr.PreferSM5=1\n')
            argv = sys.argv
            sys.argv = ['gen_project.py', os.path.join(d, 'p'), '--game-config', cfg]
            try:
                gen_project.main()
            finally:
                sys.argv = argv
            engine = open(os.path.join(d, 'p', 'Config', 'DefaultEngine.ini'), newline='').read()
            game = open(os.path.join(d, 'p', 'Config', 'DefaultGame.ini')).read()
            self.assertIn('r.VirtualTextures=True', engine)
            self.assertIn('+D3D12TargetedShaderFormats=PCD3D_SM6', engine)
            self.assertIn('r.A=1\r\nr.B=2', engine)
            self.assertNotIn('UseAudioMixer', engine)
            self.assertIn('bShareMaterialShaderCode=False', game)
            self.assertIn('ProjectName=F1Manager24', game)
            self.assertNotIn('AssetManagerSettings', engine)
            self.assertIn('!PrimaryAssetTypesToScan=ClearArray', game)
            self.assertTrue(os.path.exists(os.path.join(d, 'p', 'F1Manager24.uproject')))
            self.assertTrue(os.path.exists(os.path.join(d, 'p', 'Config', 'Windows', 'WindowsEngine.ini')))

    def test_stubs_follow_the_usmap(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, 'm.usmap')
            usmap(path, {'ENodeType': ['ENodeType::Corner', 'ENodeType::Straight', 'ENodeType::ENodeType_MAX']}, {
                'Object': (None, []),
                'ActorComponent': ('Object', []),
                'SceneComponent': ('ActorComponent', []),
                'Vector': (None, []),
                'TrackNode': (None, [('m_pos', ('Struct', 'Vector')), ('m_nodeType', ('Enum', ('Byte',), 'ENodeType')),
                                     ('m_maxSpeed', ('Float',))]),
                'RaceSimTrackComponent': ('SceneComponent', [('m_trackNodes', ('Array', ('Struct', 'TrackNode'))),
                                                             ('m_cornerCount', ('Byte',)),
                                                             ('OnChanged', ('MulticastDelegate',))]),
            })
            u = Usmap(path)
            self.assertEqual(u.structs['TrackNode']['props'][1]['type'], ('Enum', ('Byte',), 'ENodeType'))
            paths = ['/Script/RaceSim.RaceSimTrackComponent', '/Script/RaceSim.TrackNode', '/Script/RaceSim.ENodeType',
                     '/Script/Engine.SceneComponent', '/Script/CoreUObject.Vector']
            stubs = gen_project.Stubs(u, paths, ['RaceSimTrackComponent'])
            self.assertEqual(stubs.write(d), ['RaceSim'])
            header = open(os.path.join(d, 'Source', 'RaceSim', 'Public', 'RaceSimStubs.h')).read()
            self.assertIn('class RACESIM_API URaceSimTrackComponent : public USceneComponent', header)
            self.assertIn('TArray<FTrackNode> m_trackNodes;', header)
            self.assertIn('ENodeType m_nodeType;', header)
            self.assertIn('FVector m_pos;', header)
            self.assertNotIn('ENodeType_MAX', header)
            self.assertLess(header.index('enum class ENodeType'), header.index('struct FTrackNode'))
            self.assertLess(header.index('struct FTrackNode'), header.index('class RACESIM_API'))
            self.assertTrue(any('OnChanged' in w for w in stubs.warnings))
            self.assertIn('IMPLEMENT_PRIMARY_GAME_MODULE',
                          open(os.path.join(d, 'Source', 'RaceSim', 'Private', 'RaceSimModule.cpp')).read())


DUMP = """Asset Registry
  Assets: 3

AssetData {
    object_path: "/Game/Environment/Props/FencingWalls/Barrier_Safer_S01/Models",
    package_path: "/Script/Engine",
    asset_class: "StaticMesh",
    package_name: "/Game/Environment/Props/FencingWalls/Barrier_Safer_S01/Models/SM_Barrier_Safer_C001",
    asset_name: "SM_Barrier_Safer_C001",
    tags: [
        Pair {
            name: "ApproxSize",
            type: AnsiString,
            value: "400x20x102",
        },
        Pair {
            name: "Triangles",
            type: AnsiString,
            value: "52",
        },
    ],
    chunk_ids: [
        0,
    ],
}

AssetData {
    object_path: "/Game/Actors",
    package_path: "/Script/Engine",
    asset_class: "MaterialInstanceConstant",
    package_name: "/Game/Actors/MI_SplineIndicator",
    asset_name: "MI_SplineIndicator",
    tags: [
        Pair {
            name: "GeneratedClass",
            type: NumberlessExportPath,
            value: ExportPath {
                object_path: "X_C",
                package_path: "/Game/X",
                asset_class: TopLevelAssetPath(
                    FTopLevelAssetPath {
                        package_name: "/Script/Engine",
                        asset_name: "BlueprintGeneratedClass",
                    },
                ),
            },
        },
        Pair {
            name: "Parent",
            type: AnsiString,
            value: "/Script/Engine.Material'/Game/MasterMaterials/Materials/M_Opaque_Tint.M_Opaque_Tint'",
        },
    ],
}

AssetData {
    object_path: "/Engine/BasicShapes",
    package_path: "/Script/Engine",
    asset_class: "StaticMesh",
    package_name: "/Engine/BasicShapes/Cube",
    asset_name: "Cube",
    tags: [],
}
"""


class Catalog(unittest.TestCase):
    def test_the_registry_dump_gives_sizes_and_parents(self):
        out = catalog.catalog(DUMP.splitlines(True))
        self.assertEqual(out, {
            '/Game/Actors/MI_SplineIndicator': {'class': 'MaterialInstanceConstant',
                                                'parent': '/Game/MasterMaterials/Materials/M_Opaque_Tint'},
            '/Game/Environment/Props/FencingWalls/Barrier_Safer_S01/Models/SM_Barrier_Safer_C001': {
                'class': 'StaticMesh', 'size': [400, 20, 102], 'triangles': 52},
        })



class Substitutes(unittest.TestCase):
    CATALOG = {
        '/Game/Environment/Props/FencingWalls/B/SM_Barrier_4m': {'class': 'StaticMesh', 'size': [400, 20, 100]},
        '/Game/Environment/Props/FencingWalls/B/SM_Barrier_2m': {'class': 'StaticMesh', 'size': [200, 20, 100]},
        '/Game/SharedAssets/Foliage/Trees/P/SM_Pine': {'class': 'StaticMesh', 'size': [600, 600, 1200]},
        '/Game/SharedAssets/Foliage/Trees/P/T_Pine': {'class': 'Texture2D', 'dimensions': [1024, 1024]},
    }

    def test_the_closest_size_in_the_kinds_folders_wins(self):
        placements = [{'stock': 'f1_25/barrier_a', 'kind': 'barrier', 'size': [0.2, 1.0, 4.0]},
                      {'stock': 'f1_25/barrier_b', 'kind': 'barrier', 'size': [2.1, 1.0, 0.2]},
                      {'stock': 'f1_25/barrier_a', 'kind': 'barrier', 'size': [0.2, 1.0, 4.0]},
                      {'stock': 'f1_25/tree', 'kind': 'tree', 'size': [60.0, 120.0, 60.0]},
                      {'stock': 'f1_25/grass_tex', 'kind': 'texture'},
                      {'stock': 'f1_25/sign', 'kind': 'sign', 'size': [3.0, 1.0, 0.1]}]
        rules = [(r'^barrier ', ['/Game/Environment/Props/FencingWalls/']),
                 (r'^tree ', ['/Game/SharedAssets/Foliage/Trees/'])]
        table, unplaced = substitutes.pick(placements, self.CATALOG, rules,
                                           overrides={'f1_25/sign': {'asset': '/Game/X/SM_Board', 'yaw': 0.0}})
        a = table['f1_25/barrier_a']
        self.assertEqual((a['asset'].rsplit('/', 1)[1], a['yaw'], a['scale']), ('SM_Barrier_4m', 0.0, 1.0))
        b = table['f1_25/barrier_b']
        self.assertEqual((b['asset'].rsplit('/', 1)[1], b['yaw']), ('SM_Barrier_2m', 90.0))
        self.assertAlmostEqual(b['scale'], 1.0164, places=3)
        self.assertEqual(table['f1_25/sign'], {'asset': '/Game/X/SM_Board', 'yaw': 0.0})
        self.assertIn('needs scale 10.00', unplaced['f1_25/tree'])
        self.assertNotIn('f1_25/grass_tex', table)

    def test_placements_map_to_ue_axes(self):
        self.assertEqual(substitutes.ue_size([1.0, 2.0, 3.0]), [300.0, 100.0, 200.0])


if __name__ == '__main__':
    unittest.main()
