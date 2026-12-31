import unittest

import glb


class Regression(unittest.TestCase):
    def test_texture_wrap(self):
        w = glb.Writer()
        for repeat in (True, False, True):
            w.texture('map', glb.png(1, 1, bytes(3)), repeat)
        self.assertEqual(len(w.doc['samplers']), 2)
        for texture, mode in zip(w.doc['textures'], (10497, 33071, 10497)):
            sampler = w.doc['samplers'][texture['sampler']]
            self.assertEqual((sampler['wrapS'], sampler['wrapT']), (mode, mode))
