import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import swofty_popup as sp
import uiops as u
from pkg import Pkg
from uinode import child


def persistent_ui():
    m = u.node('persistent_multichoice_message', 'UIDM', events=[u.event('activate_message', [
        u.sig('persistent.consume_input_wrapper', 'consumeStart', 'activate_message'),
        u.sig(sp.UIDM, 'show', 'activate_message')])])
    w = u.node('consume_input_wrapper', 'UIGP', kids=[m])
    scr = u.screen('persistent', 'eaid://persistent')
    scr.items[1].items = [w]
    u.fix_ids(scr)
    return u.ui_bytes(scr)


class Gate(unittest.TestCase):
    def test_seen_popup_sets_the_cancel_response(self):
        out = sp.patch_persistent_gate(persistent_ui())
        p = Pkg(out)
        scr = p.root['Screens'].items[0]
        m = child(child(scr, 'consume_input_wrapper'), 'persistent_multichoice_message')
        seen = child(m, 'swofty_seen_check')
        yes = next(e for e in seen.items[3].items if e['eventName'].value == 'yes')
        hits = [(s['to_object_name'].value, s['to_pin_name'].value) for s in yes['signals'].items]
        self.assertIn((sp.UIDM + '.user_response_setter', 'setValue'), hits)
        setter = next(s for s in yes['signals'].items if s['to_object_name'].value == sp.UIDM + '.user_response_setter')
        self.assertEqual(setter['attributes']['value']['value'].value, 'cancel')


if __name__ == '__main__':
    unittest.main()
