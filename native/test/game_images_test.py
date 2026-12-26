"""native/test/game_images.py: the paths, what names another file, and a run that missed an image."""

import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import game_images as gi  # noqa: E402


class GameImages(unittest.TestCase):
    def test_a_variable_names_another_file(self):
        self.assertTrue(gi.path('kb', {}).startswith(gi.BUILDS))
        self.assertEqual(gi.path('kb', {'SWOFTY_KB_EXE': '', 'SWOFTY_TEST_EXE': '/x.exe'}), '/x.exe')
        self.assertEqual(gi.path('ea-1.0.145', {'SWOFTY_EA_145_DUMP': '/y.mem', 'SWOFTY_KB_EXE': '/x.exe'}), '/y.mem')

    def test_a_missing_image_fails_only_where_they_are_kept(self):
        for tested in (0, 2):
            line, ok = gi.verdict(tested, 4, True)
            self.assertFalse(ok)
            self.assertTrue(line.startswith(f'FAIL: game images tested: {tested} of 4'), line)
            line, ok = gi.verdict(tested, 4, False)
            self.assertTrue(ok)
            self.assertEqual(line, f'game images tested: {tested} of 4 (the rest skipped)')
        self.assertEqual(gi.verdict(4, 4, True), ('game images tested: 4 of 4', True))

    def test_github_never_keeps_them(self):
        with tempfile.TemporaryDirectory() as home:
            self.assertTrue(gi.kept_here({}, home))
            self.assertFalse(gi.kept_here({'GITHUB_ACTIONS': 'true'}, home))
            self.assertFalse(gi.kept_here({}, os.path.join(home, 'none')))

    def test_the_kept_images_are_there(self):
        if not gi.kept_here():
            self.skipTest('the game images are not kept here')
        self.assertEqual([p for p in (gi.path(label) for label in gi.IMAGES) if not os.path.isfile(p)], [])


if __name__ == '__main__':
    unittest.main()
