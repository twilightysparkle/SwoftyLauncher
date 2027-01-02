"""map_check.py on a made-up game, build and track package: python3 tools/tests/test_map_check.py"""
import json, os, subprocess, sys, tempfile, unittest

TOOLS = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
sys.path.insert(0, TOOLS)
import gamedb, rtassets  # noqa: E402

UI = 'eaid://ui_package/'
MENU = '2025_asset_groups/ui_package/persistent.erp'
OTHER = '2025_asset_groups/ui_package/flow_options.erp'
TRACK = '2025_asset_groups/environment_package/tracks/testring/testring.erp'
AI = '2025_asset_groups/environment_package/tracks/testring/ai/f1_2025_vehicle_package/haas/haas.erp'
GVDB = 'game_package/gamedatabases/gamedatabases.2025.bin'
ROOT = 'asset_groups/environment_package/tracks/testring/'
SLOT = '2025_asset_groups/ui_package/texture_arrays/invitational_events/event_images/invitational_image_2.erp'
WORLD = 'eaid://environment_package/tracks/testring/wep/testring_common.wep'
AI_LINES = 'eaid://environment_package/tracks/testring/ai/f1_2025_vehicle_package/haas/haas.lines'

OUR_ROW = UI + 'art/components/options/options_spawned/swofty_o_row.idf'

STOCK = {UI + 'flows.ui': b'flows', UI + 'screens/other.ui': b'other'}


def erp(path, resources):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    rtassets.erp_write(path, [{'uri': n, 'type': 'Test', 'frags': [{'data': d}]} for n, d in resources.items()])


def write_json(path, value):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, 'w') as f:
        json.dump(value, f)


class Build:
    def __init__(self, root):
        self.root = root
        self.game, self.overlay, self.maps = (os.path.join(root, n) for n in ('game', 'overlay', 'maps'))
        self.menu = dict(STOCK)
        self.menu[UI + 'flows.ui'] = b'flows with the menus'
        self.menu[OUR_ROW] = b'our row'
        self.menu[UI + 'art/toggle.idf'] = b'the game toggle'
        self.other = {**STOCK, UI + 'art/toggle.idf': b'the game toggle'}
        self.package = {WORLD: b'world', AI_LINES: b'lines'}
        self.track = {WORLD: b'world'}
        self.ai = {AI_LINES: b'lines'}
        self.world_group = ROOT + 'wep/testring_common.assetgroup'
        self.groups = [ROOT + 'testring.assetgroup', ROOT + 'wep/testring_common.assetgroup']
        self.tracks = [{'code': 'testring', 'addon': 'mod.testring'}]
        self.recorded = []
        self.slot = False
        self.slot_drop = None

    def db(self):
        rows = {
            'tracks._Track_instancecount_': '1',
            'tracks.Track_0.instanceName': 'testring',
            'tracks.Track_0.track_resource': 'swofty_testring',
            'tracks.track_resource._TrackResource_instancecount_': '1',
            'tracks.track_resource.TrackResource_0._metadata_': 'swofty_testring',
            'tracks.track_resource.TrackResource_0.worldAssetGroup': self.world_group,
            'test.available_tracks': 'melbourne,testring',
        }
        path = os.path.join(self.overlay, 'db.bin')
        with open(path, 'wb') as f:
            f.write(gamedb.write([gamedb.Record(gamedb.fnv1a64(k.encode()), 1, v.encode()) for k, v in rows.items()]))
        return path

    def check(self):
        erp(os.path.join(self.game, MENU), STOCK)
        erp(os.path.join(self.game, OTHER), {**STOCK, UI + 'art/toggle.idf': b'the game toggle'})
        built = {MENU: self.menu, OTHER: self.other, TRACK: self.track, AI: self.ai}
        for rel, resources in built.items():
            erp(os.path.join(self.overlay, rel), resources)
        erp(os.path.join(self.maps, 'mod.testring/track/testring.erp'), self.package)
        write_json(os.path.join(self.maps, 'mod.testring/track/manifest.json'),
                   {'track_code': 'testring', 'erp': 'testring.erp'})
        assets = os.path.join(self.overlay, 'assets.json')
        write_json(assets, {'asset_groups': [{'group': g, 'erps': [TRACK]} for g in self.groups]})
        replace = {MENU: os.path.join(self.overlay, MENU), OTHER: os.path.join(self.overlay, OTHER), GVDB: self.db()}
        add = {TRACK: os.path.join(self.overlay, TRACK), AI: os.path.join(self.overlay, AI)}
        if self.slot:
            picture = {UI + 'picture.tif': b'picture'}
            erp(os.path.join(self.game, SLOT), picture)
            content = {**picture, **self.package}
            if self.slot_drop:
                content.pop(self.slot_drop, None)
            erp(os.path.join(self.overlay, SLOT), content)
            replace[SLOT], add = os.path.join(self.overlay, SLOT), {}
        write_json(os.path.join(self.overlay, 'plan.json'), {
            'tracks': self.tracks, 'recorded': self.recorded, 'replace': replace, 'add': add,
            'loader': {'swofty/assets.json': assets},
        })
        run = subprocess.run([sys.executable, os.path.join(TOOLS, 'map_check.py'), self.overlay, '--game', self.game,
                              '--maps', self.maps, '--exe', os.path.join(self.root, 'none')],
                             capture_output=True, text=True)
        fails = [line[5:] for line in run.stdout.splitlines() if line.startswith('FAIL ')]
        assert run.returncode == bool(fails), run.stdout + run.stderr
        return fails, run.stdout


class MapCheck(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.build = Build(self.dir.name)

    def fails(self, *expected):
        fails, out = self.build.check()
        self.assertEqual(len(fails), len(expected), out)
        for line, part in zip(fails, expected):
            self.assertIn(part, line)

    def test_a_track_on_its_own_path_and_the_menus_pass(self):
        fails, out = self.build.check()
        self.assertEqual(fails, [], out)
        self.assertIn('testring -> its own path', out)
        self.assertIn('not judged: 1 screens the launcher rewrites: flows.ui\n', out)

    def test_a_track_in_an_event_slot_still_passes(self):
        self.build.slot = True
        self.build.world_group = 'asset_groups/events/invitational_image_2.assetgroup'
        fails, out = self.build.check()
        self.assertEqual(fails, [], out)
        self.assertIn("testring -> ['invitational_image_2']", out)

    def test_a_slot_archive_missing_a_package_resource_is_named(self):
        self.build.slot = True
        self.build.world_group = 'asset_groups/events/invitational_image_2.assetgroup'
        self.build.slot_drop = AI_LINES
        fails, out = self.build.check()
        self.assertEqual(len(fails), 1, out)
        self.assertIn('holds all 2 testring resources', fails[0])
        self.assertIn('failures 1', out)

    def test_a_screen_the_menus_leave_alone_may_not_change(self):
        self.build.menu[UI + 'screens/other.ui'] = b'changed'
        self.fails('rewrites only textures')

    def test_a_resource_of_neither_the_game_nor_the_launcher_may_not_be_added(self):
        self.build.other[UI + 'art/stranger.idf'] = b'stranger'
        self.fails('copies of the game')

    def test_a_swofty_name_the_launcher_does_not_add_may_not_be_added(self):
        self.build.other[UI + 'art/swofty_hud.idf'] = b'an addon'
        self.fails('copies of the game')

    def test_a_changed_copy_of_a_game_resource_may_not_be_added(self):
        self.build.menu[UI + 'art/toggle.idf'] = b'not the game toggle'
        self.fails('copies of the game')

    def test_the_game_resources_keep_their_order(self):
        self.build.other = dict(reversed(list(self.build.other.items())))
        self.fails('in their order')

    def test_a_package_resource_left_out_is_named(self):
        self.build.ai = {}
        self.fails('holds all 2 package resources')

    def test_a_group_the_core_is_not_told_of_fails(self):
        self.build.groups.pop()
        self.fails('wep/testring_common.assetgroup')

    def test_a_resource_row_of_another_world_fails(self):
        self.build.world_group = 'asset_groups/somewhere_else.assetgroup'
        self.fails('world asset group')

    def test_a_track_of_the_build_without_a_package_is_said(self):
        self.build.tracks.append({'code': 'ghost', 'addon': 'mod.ghost'})
        self.fails('ghost: not checked')

    def test_a_track_record_has_no_rows_to_check(self):
        self.build.recorded = ['mod.testring']
        self.build.world_group = 'elsewhere'
        fails, out = self.build.check()
        self.assertEqual(fails, [], out)
        self.assertIn('skip testring', out)


if __name__ == '__main__':
    unittest.main()
