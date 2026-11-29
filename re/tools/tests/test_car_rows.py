import os, re, unittest

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
CAR_LIVE = os.path.join(ROOT, 'native', 'src', 'core', 'hooks', 'car_live.cpp')


class CarRowsTest(unittest.TestCase):
    def setUp(self):
        with open(CAR_LIVE, encoding='utf-8') as f:
            self.src = f.read()
        table = re.search(r'constexpr Row ROWS\[\] = \{(.*?)\n\};', self.src, re.S)
        self.assertIsNotNone(table, 'ROWS table not found in car_live.cpp')
        self.rows = dict(re.findall(r'\{"([^"]+)",\s*(true|false)\}', table.group(1)))

    def test_every_checked_row_is_listed(self):
        checked = set(re.findall(r'row_ready\("([^"]+)"\)', self.src))
        self.assertTrue(checked)
        self.assertEqual(sorted(checked - set(self.rows)), [])

    def test_fuel_cut_follows_the_torque_site(self):
        self.assertEqual(self.rows.get('site_Car_EngineDriveTorque'), 'true')
        self.assertEqual(self.rows.get('site_Car_FuelFlowStore'), 'true')


if __name__ == '__main__':
    unittest.main()
