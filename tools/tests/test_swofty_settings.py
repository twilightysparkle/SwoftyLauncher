import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import swofty_settings as ss
import uiops as u
from pkg import Pkg, Obj, Arr, Val


def S(v):
    return Val('stri', v)


def lbl(name_, text=''):
    return u.node(name_, 'UILB', [('localise', u.prop('bool', False)), ('text', u.prop('stri', text))])


def sources():
    tiles = [
        u.node('settings_home_screen', 'UIGP', kids=[u.node('screen_title', 'UIGP', kids=[
            lbl('title', 'T'), lbl('hidden_settings_text', 'H'), u.node('hidden_settings_bg', 'UIGP')])]),
        u.node('fe_tile_button_default', 'TILE', kids=[lbl('button_label', 'x'), lbl('button_label_highlighted', 'x'), lbl('button_label_dummy', 'x')]),
        u.node('fe_tile_button_secondary', 'TILE', kids=[lbl('button_label', 'x'), lbl('button_label_highlighted', 'x'), lbl('button_label_dummy', 'x')]),
    ]
    p = Pkg()
    p.root = Obj([(S('Templates'), Arr(tiles))])
    syst = p.to_bytes()
    fe_home = u.screen('fe_home', 'eaid://x')
    fe_home.items[1].items += [
        u.node('Action', 'UIAC'),
        u.node('tooltips', 'UITT', kids=[u.node('select', 'UITL', [('tooltipsName', u.prop('stri', 'select'))])]),
        u.node('audio_theme_trigger', 'UIAM'),
        u.node('back_listener', 'UIKL'),
    ]
    return fe_home, syst


def settings(key):
    return {'schema': 1, key: [{
        'id': 'swofty.core', 'name': 'SwoftyMod', 'version': '1.0.0', 'enabled': True, 'locked': True,
        'enable_commands': ['e0', 'e1'],
        'options': [{
            'id': 'show_launcher_panel', 'type': 'toggle', 'binds': 'native', 'label': 'Panel', 'current': 1,
            'states': [{'value': False, 'text': 'OFF', 'command': 'c0'}, {'value': True, 'text': 'ON', 'command': 'c1'}],
        }],
    }]}


class Settings(unittest.TestCase):
    def test_addons_list_is_read_like_mods(self):
        st = settings('addons')
        self.assertTrue(ss.launcher_panel_on(st))
        self.assertEqual([o['id'] for _, _, o in ss.all_options(st)], ['show_launcher_panel'])

    def test_literal_screen_builds_from_addons(self):
        fe_home, syst = sources()
        scr = ss.build_screen_literal(fe_home, Pkg(syst).root['Templates'].items, settings('addons'))
        names = [n.items[0]['name'].value for n in scr.items[1].items]
        self.assertIn('m0_enabled', names)

    def test_mods_list_still_works(self):
        fe_home, syst = sources()
        scr = ss.build_screen_literal(fe_home, Pkg(syst).root['Templates'].items, settings('mods'))
        self.assertIn('m0_enabled', [n.items[0]['name'].value for n in scr.items[1].items])


if __name__ == '__main__':
    unittest.main()
