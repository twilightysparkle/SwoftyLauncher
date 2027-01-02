import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import vtf


def el(name, attrs=None, children=None):
    n = vtf.Node(0, 0, name, list((attrs or {}).items()))
    n.children = children or []
    n.end = vtf.Node(5)
    return n


def leaf(name, value):
    return el(name.encode(), {b'value': value.encode()})


def car(children):
    ers = el(b'EnergyRecoverySystem', {b'numTrackSettingsTypes': b'1'}, children)
    return el(b'VTF', children=[ers])


class TrackSettings(unittest.TestCase):
    def test_a_base_without_fields_gets_a_new_track_entry(self):
        base = el(b'TrackSettings', {b'name': b'0'}, [leaf('Track', 'bahrain')])
        root = car([base])
        self.assertTrue(vtf.add_track_settings(root, 'monza', 'bahrain', {'MediumDeployFactor': 0.5}))
        ers = root.children[0]
        self.assertEqual(ers.attr(b'numTrackSettingsTypes'), b'2')
        new = ers.children[1]
        self.assertEqual(new.attr(b'name'), b'1')
        self.assertEqual((new.find(b'Track')[0].attr(b'value'), new.find(b'MediumDeployFactor')[0].attr(b'value')),
                         (b'monza', b'0.5'))
        self.assertEqual([c.name for c in new.children], [b'Track', b'MediumDeployFactor'])

    def test_a_base_with_fields_keeps_the_field_order(self):
        base = el(b'TrackSettings', {b'name': b'0'}, [leaf('Track', 'bahrain'), leaf('MediumDeployFactor', '0.8')])
        root = car([base])
        self.assertTrue(vtf.add_track_settings(root, 'monza', 'bahrain', {'HarvestLimitMGUK': 7400000}))
        new = root.children[0].children[1]
        self.assertEqual([c.name for c in new.children], [b'Track', b'MediumDeployFactor', b'HarvestLimitMGUK'])
        self.assertEqual(new.find(b'MediumDeployFactor')[0].attr(b'value'), b'0.8')


if __name__ == '__main__':
    unittest.main()
