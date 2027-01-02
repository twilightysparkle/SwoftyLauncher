import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import swofty_v12 as s12
import uiops as u
import uicheck
from pkg import Pkg, Obj, Arr, Val


def S(v):
    return Val('stri', v)


def lbl(name_, text=''):
    return u.node(name_, 'UILB', [('localise', u.prop('bool', False)), ('text', u.prop('stri', text))])


def sources():
    title = u.node('screen_title', 'UIGP', kids=[lbl('title', 'T'), lbl('hidden_settings_text', 'H'), u.node('hidden_settings_bg', 'UIGP')])
    tiles = [
        u.node('settings_home_screen', 'UIGP', kids=[title]),
        u.node('settings_edit_screen', 'UIGP', kids=[u.node('screen_title', 'UIGP', kids=[lbl('title', 'T'), lbl('hidden_settings_text', 'H')])]),
        u.node('settings_home_block', 'UIGP'),
        u.node('settings_home_category', 'TILE', kids=[lbl('title', 't'), lbl('subtitle', 's'), u.node('icon', 'UIGP')]),
        u.node('settings_edit_description_panel', 'UIGP'),
        u.node('settings_edit_description_set', 'UIGP', kids=[lbl('title', 't'), lbl('body', 'b')]),
    ]
    p = Pkg()
    p.root = Obj([(S('Templates'), Arr(tiles))])
    syst = p.to_bytes()
    fe_career = u.screen('fe_career', 'eaid://career')
    fe_career.items[1].items += [
        u.node('Action', 'UIAC'),
        u.node('tooltips', 'UITT', kids=[u.node('select', 'UITL', [('tooltipsName', u.prop('stri', 'select'))]),
                                         u.node('back', 'UITL', [('tooltipsName', u.prop('stri', 'back'))])]),
        u.node('audio_theme_trigger', 'UIAM'),
        u.node('back_listener', 'UIKL'),
    ]
    fe_home = u.screen('fe_home', 'eaid://home')
    fe_home.items[1].items += [u.node('Action', 'UIAC'), u.node('audio_theme_trigger', 'UIAM'), u.node('back_listener', 'UIKL')]
    u.fix_ids(fe_career)
    u.fix_ids(fe_home)
    q = Pkg()
    q.root = Obj([(S('Screens'), Arr([fe_career]))])
    r = Pkg()
    r.root = Obj([(S('Screens'), Arr([fe_home]))])
    return syst, q.to_bytes(), r.to_bytes()


class Empty(unittest.TestCase):
    def check(self, build):
        syst, career, home = sources()
        for addons in ([], [{'id': 'x.none', 'name': 'X', 'version': '1.0.0', 'enabled': False, 'locked': False,
                             'enable_commands': ['', ''], 'options': [{'id': 'o', 'type': 'toggle', 'binds': 'native'}]}]):
            with tempfile.TemporaryDirectory() as d:
                path = Path(d, 'settings.json')
                path.write_text(json.dumps({'schema': 1, 'restart_command': 'swofty_restart', 'addons': addons}))
                st, mods, screens = build(syst, career, home, str(path))
                self.assertEqual(list(screens), [s12.HOME])
                n, sigs, bad, outside = uicheck.check(screens[s12.HOME])
                self.assertEqual((bad, outside), ([], []))
                self.assertIn('screen_title', screens[s12.HOME].decode('latin-1'))

    def test_multi_screen_builder_without_addons(self):
        self.check(s12.build_all)

    def test_single_screen_builder_without_addons(self):
        self.check(s12.build_all_single)


if __name__ == '__main__':
    unittest.main()
