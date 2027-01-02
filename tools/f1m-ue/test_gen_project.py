import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gen_project  # noqa: E402


class FakeUsmap:
    structs = {
        'MyClass': {'super': None, 'count': 1, 'props': [
            {'index': 0, 'dim': 1, 'name': 'Thing', 'type': ('Struct', 'DerivedThing')}]},
        'BaseThing': {'super': None, 'count': 1, 'props': [
            {'index': 0, 'dim': 1, 'name': 'X', 'type': ('Int',)}]},
        'DerivedThing': {'super': 'BaseThing', 'count': 1, 'props': [
            {'index': 1, 'dim': 1, 'name': 'Y', 'type': ('Float',)}]},
    }
    enums = {}


class Stubs(unittest.TestCase):
    def test_a_struct_superclass_in_another_module_is_included_and_linked(self):
        paths = ['/Script/RaceSim.MyClass', '/Script/RaceSim.DerivedThing', '/Script/GameLogic.BaseThing']
        stubs = gen_project.Stubs(FakeUsmap(), paths, ['MyClass'])
        with tempfile.TemporaryDirectory() as d:
            stubs.write(d)
            header = open(os.path.join(d, 'Source', 'RaceSim', 'Public', 'RaceSimStubs.h')).read()
            build = open(os.path.join(d, 'Source', 'RaceSim', 'RaceSim.Build.cs')).read()
        self.assertIn('struct FDerivedThing : public FBaseThing', header)
        self.assertIn('#include "GameLogicStubs.h"', header)
        self.assertIn('"GameLogic"', build)


class MissingSuperclass(unittest.TestCase):
    def test_a_struct_superclass_missing_from_the_usmap_is_left_out(self):
        class Usmap(FakeUsmap):
            structs = dict(FakeUsmap.structs, DerivedThing={
                'super': 'MissingThing', 'count': 1,
                'props': [{'index': 1, 'dim': 1, 'name': 'Y', 'type': ('Float',)}]})
        paths = ['/Script/RaceSim.MyClass', '/Script/RaceSim.DerivedThing', '/Script/GameLogic.MissingThing']
        stubs = gen_project.Stubs(Usmap(), paths, ['MyClass'])
        with tempfile.TemporaryDirectory() as d:
            stubs.write(d)
            header = open(os.path.join(d, 'Source', 'RaceSim', 'Public', 'RaceSimStubs.h')).read()
        self.assertIn('struct FDerivedThing\n', header)
        self.assertNotIn('FMissingThing', header)
        self.assertTrue(any('MissingThing' in w for w in stubs.warnings))


if __name__ == '__main__':
    unittest.main()
