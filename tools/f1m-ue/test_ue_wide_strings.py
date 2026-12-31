import unittest

import iostore


class Regression(unittest.TestCase):
    def test_ue_wide_strings(self):
        import struct
        for name, length in [('ABC', 4), ('\u6771\U0001f3c1', -4)]:
            data = iostore.put_fstring(name)
            self.assertEqual(struct.unpack_from('<i', data)[0], length)
            self.assertEqual(iostore.fstring(data, 0), (name, len(data)))
