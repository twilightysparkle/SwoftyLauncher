import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import check_modules as C


class Schema(unittest.TestCase):
    def assertError(self, doc, text):
        errs = C.check_schema(doc)
        self.assertTrue(any(text in e for e in errs), errs)

    def test_a_valid_minimal_module(self):
        doc = {"modules": [{"id": "x", "group": "Drivers", "title": "t", "icon": "i", "summary": "s",
                            "rows": "drivers.driver_N", "columns": [], "fields": []}]}
        self.assertEqual(C.check_schema(doc), [])

    def test_top_level_that_is_not_an_object_or_has_no_module_list(self):
        for doc in ([], {"modules": "x"}, {"modules": {}}, {}):
            with self.subTest(doc=doc):
                self.assertError(doc, "top level must be")

    def test_module_and_field_that_are_not_objects(self):
        self.assertError({"modules": ["x"]}, "module ?: expected an object")
        self.assertError({"modules": [{"id": "m", "group": "Drivers", "title": "t", "icon": "i", "summary": "s",
                                       "rows": "r", "columns": [], "fields": ["x"]}]},
                         "module m.?: expected an object")

    def test_fields_and_columns_that_are_not_lists(self):
        base = {"id": "m", "group": "Drivers", "title": "t", "icon": "i", "summary": "s", "rows": "r"}
        for key in ("fields", "columns"):
            with self.subTest(key=key):
                module = dict(base, fields=[], columns=[])
                module[key] = None
                self.assertError({"modules": [module]}, "%s must be a list" % key)

    def test_ids_that_are_not_strings(self):
        module = {"id": [], "group": "Drivers", "title": "t", "icon": "i", "summary": "s", "rows": "r",
                  "columns": [], "fields": [{"id": [], "label": "L", "path": "p"}]}
        errs = C.check_schema({"modules": [module]})
        self.assertTrue(any("id must be a string" in e for e in errs), errs)
        self.assertEqual(sum("id must be a string" in e for e in errs), 2, errs)


if __name__ == "__main__":
    unittest.main()
