import types
import unittest

from compat import __main__ as cli
from compat import catalog


def version(v, requires=None, launcher=">=1.0.0"):
    out = {"version": v, "launcher": launcher, "size": 10, "sha256": "ab" * 32, "url": ""}
    if requires is not None:
        out["requires"] = requires
    return out


CATALOG = {
    "addons": [
        {"id": "base", "name": "Base", "versions": [version("0.6.2"), version("0.6.1")]},
        {"id": "year", "name": "Year", "versions": [
            version("0.6.5", requires=[{"id": "base", "version": ">=0.6.1"}]),
        ]},
    ]
}


class Excluding(unittest.TestCase):
    def sets(self, **kw):
        options = dict(only=None, latest=False, no_per_version=True, all_latest=False, profile=[], exclude=[])
        options.update(kw)
        return cli._sets(types.SimpleNamespace(**options), catalog.entries(CATALOG), "1.5.0")

    def labels(self, sets):
        return [[e.label for e in s["entries"]] for s in sets]

    def test_exclude_leaves_addon_out_of_a_profile_dependency(self):
        self.assertEqual(self.labels(self.sets(profile=["p=year@0.6.5"], exclude=["base"])),
                         [["year@0.6.5"]])

    def test_exclude_leaves_addon_out_of_a_profile_root(self):
        self.assertEqual(self.labels(self.sets(profile=["p=base@0.6.2,year@0.6.5"], exclude=["base"])),
                         [["year@0.6.5"]])


if __name__ == "__main__":
    unittest.main()
