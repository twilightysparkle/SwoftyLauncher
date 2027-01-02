import argparse, glob, hashlib, json, os, struct, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import erp, gamedb, vtf

ZSTD_MAGIC = b'\x28\xb5\x2f\xfd'
UI_DIR = '2025_asset_groups/ui_package/'
TRACKS_DIR = '2025_asset_groups/environment_package/tracks/'
SLOT_DIR = 'ui_package/texture_arrays/invitational_events/event_images/'
ASSETS = 'swofty/assets.json'
TEXTURE_RESOURCES = ('.uidb', '.uidta', '.texarray', '.texarray.image')
# The game's own screens the launcher's menus rewrite, with or without addons that have settings, an MFD page or
# pit graphics (packages/core/src/games/f1_25/ui). A menu that starts rewriting another one adds it here.
MENU_RESOURCES = frozenset(f'eaid://ui_package/{n}' for n in '''
    flows.ui region_loading.uiconfig mfd/mfd.ui_mfd_metadata templates/hud_dynamic_templates.ui
    routes/routes.uir routes/routes_frontend_general.uir routes/routes_f1_world.uir
    routes/routes_customisation_and_store.uir routes/routes_career_wizard.uir
    routes/routes_career_customisation.uir
    message_data/hud_messages.uimsg message_data/onlineservices_messages.uimsg
    screens/f1_world_activity_container.ui screens/f1_world_container.ui screens/fe_career.ui
    screens/fe_career_dlc_select.ui screens/fe_home.ui screens/frontend_transition.ui screens/home_solo.ui
    screens/laptop_overview.ui screens/leaderboard_container.ui screens/pause.ui screens/persistent.ui
    screens/playercard.ui screens/track_select.ui
    art/screens/frontend/fe_career.idf art/screens/frontend/fe_home.idf
    art/screens/modular_menu/mm_mp_gp_create.idf art/screens/track_select/track_select.idf
    art/screens/vehicle_type/vehicle_type.idf art/osd/components/dial/mfd_car_settings_row.idf
    art/osd/components/pit_stop/pit_lane_open.idf art/osd/components/pit_stop/pit_lane_time.idf
'''.split())
LIST_SCENES = 'art/components/leaderboards/custom_track_select/swofty_'
# What the launcher's menus add under a name of its own; anything else they add is a copy of a game resource.
LAUNCHER_RESOURCES = frozenset(f'eaid://ui_package/{n}' for n in [
    'art/components/options/options_spawned/swofty_o_row.idf',
    'art/components/options/options_spawned/swofty_o_career_row.idf',
    f'{LIST_SCENES}gp_track_stack.idf', f'{LIST_SCENES}gp_track_pill.idf',
    f'{LIST_SCENES}tt_track_stack.idf', f'{LIST_SCENES}tt_track_pill.idf', f'{LIST_SCENES}tt_track_header.idf',
    'art/screens/lobby/swofty_gp_track_select.idf', 'art/screens/team_select/swofty_team_select.idf',
    'art/textures/swofty/era_rows/row_fade.tif', 'art/textures/swofty/era_rows/row_fade.tif.image',
    'art/texture_arrays/overrides.uidb/overrides.settings.swofty_addons.texarray',
    'art/texture_arrays/overrides.uidb/overrides.settings.swofty_addons.texarray.image',
])

try:
    import zstandard
    _dz = zstandard.ZstdDecompressor()

    def unzstd(b, size):
        return _dz.decompress(b, max_output_size=size)
except ImportError:
    def unzstd(b, size):
        return subprocess.run(['zstd', '-dc'], input=b, capture_output=True, check=True).stdout


class Archive:
    def __init__(self, path):
        self.path = path
        self.meta, self.res = erp.parse(path)
        self.by = {r[0]: r for r in self.res}

    def names(self):
        return [r[0] for r in self.res]

    def raw(self, r):
        out = []
        with open(self.path, 'rb') as f:
            for fn, off, size, flags, comp, packed in r[3]:
                f.seek(self.meta['data_off'] + off)
                out.append((f.read(packed), size))
        return out

    def packed(self, name):
        return [b for b, _ in self.raw(self.by[name])]

    def data(self, r):
        return [unzstd(b, size) if b[:4] == ZSTD_MAGIC else b for b, size in self.raw(r)]

    def md5_ok(self, r):
        return hashlib.md5(b''.join(self.data(r))).hexdigest() == r[4]


class Report:
    def __init__(self):
        self.fails = 0
        self.not_judged = set()

    def check(self, ok, msg):
        print(('ok   ' if ok else 'FAIL ') + msg)
        if not ok:
            self.fails += 1


def fnv(path, h=None):
    return gamedb.fnv1a64(path.encode()) if h is None else gamedb.fnv1a64(path.encode(), h)


def check_db(rep, path, codes, groups):
    data = open(path, 'rb').read()
    recs = gamedb.read(data)
    rep.check(gamedb.write(recs) == data, f'database re-serialises byte-identically ({len(recs)} records)')
    db = {r.key: r.value.decode('utf-8', 'replace') for r in recs}
    n = int(db[fnv('tracks._Track_instancecount_')])
    tracks = {db.get(fnv(f'tracks.Track_{i}.instanceName')): i for i in range(n)}
    res_n = int(db[fnv('tracks.track_resource._TrackResource_instancecount_')])
    resources = {db.get(fnv(f'tracks.track_resource.TrackResource_{i}._metadata_')): i for i in range(res_n)}
    for code in codes:
        i = tracks.get(code)
        rep.check(i is not None, f'{code}: has a track row inside the {n}-row count')
        if i is None:
            continue
        label = db.get(fnv(f'tracks.Track_{i}.track_resource'))
        j = resources.get(label)
        rep.check(j is not None, f'{code}: track resource {label} exists inside the {res_n}-row count')
        if j is not None:
            group = db.get(fnv(f'tracks.track_resource.TrackResource_{j}.worldAssetGroup'))
            rep.check(any(g in group for g in groups[code]),
                      f'{code}: world asset group {group} is the one the build fills')
        listed = [v for k, v in db.items() if ',' in v and code in v.split(',') and 'melbourne' in v.split(',')]
        rep.check(len(listed) > 0, f'{code}: listed in {len(listed)} available_tracks list(s)')
    return db


def load_db(path):
    return {r.key: r.value.decode('utf-8', 'replace') for r in gamedb.read(open(path, 'rb').read())}


def check_reader_keys(rep, exe, original, built, manifests, codes):
    try:
        import track_keys as tk
        names = tk.exe_names(exe)
    except ImportError as e:
        print(f'skip reader keys: {e}; they need numpy, pefile and capstone')
        return
    reg = json.load(open(tk.REGISTRY))
    old, new = load_db(original), built
    print(f'reader keys: {len(names)} game-DB names from {exe}')
    cache = {}

    def need(label, src_db, src, dst):
        if (id(src_db), src) not in cache:
            cache[(id(src_db), src)] = tk.row_keys(src_db, src, names)
        keys = cache[(id(src_db), src)]
        gone = [k for k in keys if tk.fnv('.' + k, dst) not in new]
        rep.check(not gone, f'{label}: all {len(keys)} keys the game reads on the source row exist {gone[:4]}')

    track_base, track_count = tk.fnv('tracks.Track_'), tk.fnv('tracks._Track_instancecount_')
    res_base = tk.fnv('tracks.track_resource.TrackResource_')
    res_count = tk.fnv('tracks.track_resource._TrackResource_instancecount_')
    old_tracks = tk.table_rows(old, track_base, track_count, 'instanceName')
    new_tracks = tk.table_rows(new, track_base, track_count, 'instanceName')
    old_res = tk.table_rows(old, res_base, res_count, '_metadata_')
    new_res = tk.table_rows(new, res_base, res_count, '_metadata_')
    ds_base, ds_count = int(reg['datasets']['base'], 16), int(reg['datasets']['count'], 16)
    for code in codes:
        act = manifests[code].get('activation', {})
        base = act.get('copy_from_track') or act.get('copy_slot')
        slot = act.get('copy_slot') or code
        if code not in new_tracks:
            rep.check(False, f'{code}: has a track row')
            continue
        row = new_tracks[code]
        if code not in old_tracks:
            need(f'{code}: tracks.Track from {slot}', old, old_tracks[slot], row)
        src_res = old.get(tk.fnv('.track_resource', old_tracks.get(code, old_tracks.get(slot))))
        mine = new.get(tk.fnv('.track_resource', row))
        if src_res in old_res and mine in new_res:
            need(f'{code}: track resource {mine} from {src_res}', old, old_res[src_res], new_res[mine])
        for t in reg['per_track']:
            o = tk.table_rows(old, int(t['base'], 16), int(t['count'], 16), t['labels'][0])
            n = tk.table_rows(new, int(t['base'], 16), int(t['count'], 16), t['labels'][0])
            src = slot if slot in o else base
            if code in o or src not in o:
                continue
            if code not in n:
                rep.check(False, f'{code}: {t["id"]} has a row')
                continue
            need(f'{code}: {t["id"]} from {src}', old, o[src], n[code])
        for i in range(int(old.get(ds_count, '0'))):
            ds = tk.fnv(str(i), ds_base)
            label = old.get(tk.fnv('._metadata_', ds))
            o = tk.table_rows(old, tk.fnv('.TrackData_', ds), tk.fnv('._TrackData_instancecount_', ds), 'track')
            n = tk.table_rows(new, tk.fnv('.TrackData_', ds), tk.fnv('._TrackData_instancecount_', ds), 'track')
            if base not in o:
                continue
            if code not in n:
                rep.check(False, f'{code}: TrackData in {label} has a row')
                continue
            need(f'{code}: TrackData {label} from {base}', old, o[base], n[code])


def check_same_layout(rep, label, original, mine, allowed):
    a, b = Archive(original), Archive(mine)
    rep.check(a.names() == b.names(), f'{label}: same {len(a.names())} resources in the same order')
    changed = [n for n in a.names() if n in b.by and a.packed(n) != b.packed(n)]
    bad = [n for n in changed if not b.md5_ok(b.by[n])]
    rep.check(not bad, f'{label}: {len(changed)} rewritten resource(s), all with a correct MD5')
    stray = [n for n in changed if not allowed(n, b.by[n])]
    rep.check(not stray, f'{label}: only the intended resources changed {stray[:3]}')
    return b, changed


class GameUi:
    def __init__(self, game):
        self.game = game
        self.index = None

    def holds(self, archive, name):
        if self.index is None:
            self.index = {}
            pattern = os.path.join(glob.escape(os.path.join(self.game, UI_DIR)), '**', '*.erp')
            for path in glob.glob(pattern, recursive=True):
                a = Archive(path)
                for n in a.names():
                    self.index.setdefault(n, []).append(a)
        mine = archive.packed(name)
        return any(a.packed(name) == mine for a in self.index.get(name, []))


def check_ui(rep, label, original, mine, game_ui):
    a, b = Archive(original), Archive(mine)
    names = a.names()
    rep.check(b.names()[:len(names)] == names, f'{label}: keeps the {len(names)} resources of the game in their order')
    changed = [n for n in names if n in b.by and a.packed(n) != b.packed(n)]
    added = [n for n in b.names() if n not in a.by]
    own = [n for n in added if n in LAUNCHER_RESOURCES]
    rep.not_judged.update(n for n in changed if n in MENU_RESOURCES)
    bad = [n for n in changed + own if not b.md5_ok(b.by[n])]
    rep.check(not bad, f'{label}: {len(changed)} rewritten and {len(added)} added resource(s), MD5 correct {bad[:3]}')
    stray = [n for n in changed if not (n.endswith(TEXTURE_RESOURCES) or n in MENU_RESOURCES)]
    rep.check(not stray, f'{label}: rewrites only textures and what the launcher\'s menus change {stray[:3]}')
    foreign = [n for n in added if n not in own and not game_ui.holds(b, n)]
    rep.check(not foreign, f'{label}: adds only the launcher\'s own resources and copies of the game\'s {foreign[:3]}')


def track_file(code):
    return f'{TRACKS_DIR}{code}/{code}.erp'


def track_packages(maps, planned):
    found = {}
    for folder in sorted(os.listdir(maps)):
        base = os.path.join(maps, folder)
        for pattern in ('track', '', '*', os.path.join('*', '*')):
            for path in sorted(glob.glob(os.path.join(glob.escape(base), pattern, 'manifest.json'))):
                m = json.load(open(path))
                code = m.get('track_code') or (folder if pattern in ('track', '') else None)
                if code and m.get('erp') and (code not in found or planned.get(code) == folder != found[code][2]):
                    found[code] = (os.path.dirname(path), m, folder)
    return {c: f[0] for c, f in found.items()}, {c: f[1] for c, f in found.items()}


def check_own_path(rep, code, files, package):
    rel = track_file(code)
    pkg, mine = Archive(package), Archive(files[rel])
    ai = [Archive(src) for r, src in sorted(files.items()) if r.startswith(f'{TRACKS_DIR}{code}/ai/')]
    held = set(mine.names()).union(*(a.names() for a in ai))
    missing = [n for n in pkg.names() if n not in held]
    rep.check(not missing, f'{rel}: with its {len(ai)} AI archive(s) holds all {len(pkg.names())} package '
                           f'resources {missing[:3]}')
    changed, bad = 0, []
    for a in [mine] + ai:
        for n in a.names():
            if n in pkg.by and a.packed(n) != pkg.packed(n) and a.data(a.by[n]) != pkg.data(pkg.by[n]):
                changed += 1
                if not a.md5_ok(a.by[n]):
                    bad.append(n)
    rep.check(not bad, f'{rel}: {changed} changed resource(s) carry a correct MD5 {bad[:3]}')


def check_groups(rep, codes, loader):
    groups = {}
    if ASSETS in loader:
        groups = {g['group']: g['erps'] for g in json.load(open(loader[ASSETS])).get('asset_groups', [])}
    for code in codes:
        root = f'asset_groups/environment_package/tracks/{code}/'
        for group in (f'{root}{code}.assetgroup', f'{root}wep/{code}_common.assetgroup'):
            rep.check(track_file(code) in groups.get(group, []), f'{code}: {ASSETS} loads it for {group}')


def main():
    ap = argparse.ArgumentParser(description='Check a profile built with swofty build against the game it came from')
    ap.add_argument('overlay', help='the overlay folder swofty build printed (holds plan.json)')
    ap.add_argument('--game', required=True, help='game folder or pristine copy the build read')
    data = os.environ.get('SWOFTY_DATA_DIR') or os.path.expanduser('~/.local/share/swofty')
    ap.add_argument('--maps', default=os.path.join(data, 'addon-data/teamsimplified.mods/library'),
                    help='the Team Simplified library, or a folder of track packages')
    ap.add_argument('--exe', help='F1_25.exe for the reader-key check (default: the game folder\'s)')
    a = ap.parse_args()
    exe = a.exe or os.path.join(a.game, 'F1_25.exe')
    plan = json.load(open(os.path.join(a.overlay, 'plan.json')))
    rep = Report()
    planned = {t['code']: t.get('addon') for t in plan.get('tracks', [])}
    recorded = set(plan.get('recorded', []))
    dirs, manifests = track_packages(a.maps, planned)
    files = {**plan['add'], **plan['replace']}
    slots = {}
    for rel, src in plan['replace'].items():
        if SLOT_DIR in rel and rel.endswith('.erp'):
            names = set(Archive(src).names())
            for c in dirs:
                if f'eaid://environment_package/tracks/{c}/wep/{c}_common.wep' in names:
                    slots.setdefault(c, []).append(os.path.basename(rel)[:-4])
    own_path = [c for c in dirs if c not in slots and track_file(c) in files]
    codes = list(slots) + own_path
    for code, addon in sorted(planned.items()):
        if code not in dirs:
            rep.check(False, f'{code}: not checked, no track package of {addon} under {a.maps}')
        elif code not in codes:
            rep.check(False, f'{code}: the build holds neither its archive nor an event slot with it')
    print('maps in this build:', ', '.join(
        f'{c} -> {slots[c]}' if c in slots else f'{c} -> its own path' for c in codes) or 'none this check knows')
    rowed = [c for c in codes if planned.get(c) not in recorded]
    for c in codes:
        if c not in rowed:
            print(f'skip {c}: database rows; its track record adds them in game')
    groups = {c: slots.get(c) or [f'environment_package/tracks/{c}/wep/{c}_common.assetgroup'] for c in rowed}
    if rowed:
        rep.check(any(r.endswith('gamedatabases.2025.bin') for r in plan['replace']), 'the build has a game database')
    for c in own_path:
        check_own_path(rep, c, files, os.path.join(dirs[c], manifests[c]['erp']))
    check_groups(rep, own_path, plan.get('loader', {}))
    game_ui = GameUi(a.game)
    for rel, src in sorted(plan['replace'].items()):
        orig = os.path.join(a.game, rel)
        if rel.endswith('gamedatabases.2025.bin'):
            built = check_db(rep, src, rowed, groups)
            if os.path.isfile(exe):
                check_reader_keys(rep, exe, orig, built, manifests, rowed)
            else:
                print(f'skip reader keys: no {exe}')
        elif any(rel.endswith(f'/{s[0]}.erp') for s in slots.values()):
            code = next(c for c, s in slots.items() if rel.endswith(f'/{s[0]}.erp'))
            mine, stock = Archive(src), Archive(orig)
            pkg = Archive(os.path.join(dirs[code], manifests[code]['erp']))
            names = set(mine.names())
            rep.check(set(pkg.names()) <= names, f'{rel}: holds all {len(pkg.names())} {code} resources')
            rep.check(set(stock.names()) <= names, f'{rel}: keeps its {len(stock.names())} stock resource(s)')
            rewritten = [n for n in pkg.names()
                         if n in mine.by and [x[0] for x in pkg.raw(pkg.by[n])] != [x[0] for x in mine.raw(mine.by[n])]]
            rep.check(all(mine.md5_ok(mine.by[n]) for n in rewritten),
                      f'{rel}: {len(rewritten)} repointed resource(s) carry a correct MD5')
        elif '/f1_2026_vehicle_package/' in rel and not rel.startswith(TRACKS_DIR):
            mine, changed = check_same_layout(rep, rel, orig, src, lambda n, r: r[1] == 'VTF')
            for n in changed:
                t = vtf.parse(mine.data(mine.by[n])[0])
                have = vtf.track_settings(t)
                rep.check(all(c in have for c in codes if manifests[c].get('ers')), f'{n}: has ERS settings for every map')
        elif rel.startswith(UI_DIR) and SLOT_DIR not in rel:
            check_ui(rep, rel, orig, src, game_ui)
        elif SLOT_DIR in rel:
            mine, stock = Archive(src), Archive(orig)
            rep.check(set(stock.names()) <= set(mine.names()), f'{rel}: keeps its stock pictures and adds {len(mine.names()) - len(stock.names())}')
    for rel, src in sorted(plan['add'].items()):
        rep.check(os.path.isfile(src), f'{rel}: source exists')
    if rep.not_judged:
        names = ', '.join(sorted(n.removeprefix('eaid://ui_package/') for n in rep.not_judged))
        print(f'not judged: {len(rep.not_judged)} screens the launcher rewrites: {names}')
    print('failures', rep.fails)
    sys.exit(1 if rep.fails else 0)


if __name__ == '__main__':
    main()
