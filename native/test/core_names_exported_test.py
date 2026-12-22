#!/usr/bin/env python3
"""core_names_exported.py on made-up sources and bindings."""
import unittest

import core_names_exported as c

KNOWN = {'Game_Load', 'Game_Scan', 'g_Game_Manager', 'site_Game_Mid', 'vt_Car_Box', 'k_Career_BankDesc'}
BOTH = {'steam': KNOWN, 'ea': KNOWN}


def without(*names, on=('steam', 'ea')):
    return {b: KNOWN - set(names) if b in on else KNOWN for b in BOTH}


def run(source, exports=BOTH, allow='', known=KNOWN, warnings=None, why=None):
    named, scanned = c.references({'core/a.cpp': source}, known)
    return c.check(named, scanned, c.parse_allow(allow), exports, why or (lambda name, build: f'why {name}'), warnings)


class Names(unittest.TestCase):
    def assertFails(self, bad, *parts):
        self.assertEqual(len(bad), 1, bad)
        for part in parts:
            self.assertIn(part, bad[0])

    def test_exported_passes(self):
        self.assertEqual(run('resolve("Game_Load");'), [])

    def test_missing_name_says_who_asks_and_why(self):
        self.assertFails(run('resolve("Game_Load");', without('Game_Load')), 'Game_Load', 'core/a.cpp', 'every build',
                         'why Game_Load')

    def test_literal_constant_and_table_entry_all_count(self):
        for source in ('api->resolve("Game_Load");', 'constexpr const char *FN = "Game_Load";\nresolve(FN);',
                       'const Named N[] = {{"Game_Load", &S::load}};', '{{"Game_Load", SWOFTY_MIXIN_WRAP, 1}}',
                       'constexpr const char *ROWS[] = {"Game_Load"};'):
            self.assertFails(run(source, without('Game_Load')), 'Game_Load')

    def test_every_kind_of_name(self):
        for name in ('g_Game_Manager', 'site_Game_Mid', 'vt_Car_Box'):
            self.assertFails(run(f'x("{name}");', without(name)), name)

    def test_unrecorded_name_shaped_like_one(self):
        self.assertFails(run('resolve(N); N = "Game_Typo";'), 'Game_Typo')
        self.assertEqual(run('env("SWOFTY_CAP"); log("needs Game_Typo here"); f("snake_case");'), [])

    def test_resolve_argument_needs_no_known_shape(self):
        self.assertFails(run('resolve("Odd_Name");'), 'Odd_Name')

    def test_component_type_becomes_its_desc(self):
        for source in ('component_of(e, "Bank");', 'component("Bank");', 'career->component("Bank");',
                       'career->component ("Bank");', 'x.component_of(a->b, "Bank");', 'component("k_Career_BankDesc");'):
            self.assertFails(run(source, without('k_Career_BankDesc')), 'k_Career_BankDesc')

    def test_comments_do_not_ask(self):
        self.assertEqual(run('// "Game_Typo"\n/* "Game_Typo" */\nint n = 1\'000; s = "//"; resolve("Game_Load");'), [])

    def test_byte_pattern_is_exempt(self):
        for source in ('const runtime::Sig S{"Game_Scan", PATTERN, 0x10};', 'const Target T{"Game_Scan", "41 57 41 56", 1};',
                       'Sig list[] = {{"Game_Scan", "41 ?? 41 56", 1}};'):
            self.assertEqual(run(source, without('Game_Scan')), [])

    def test_plain_resolve_of_a_scanned_name_counts(self):
        sig = 'const runtime::Sig S{"Game_Scan", PATTERN, 0x10};\n'
        for use in ('resolve("Game_Scan");', 'constexpr const char *N = "Game_Scan";\nresolve(N);',
                    '{{"Game_Scan", SWOFTY_MIXIN_WRAP, 1}}', 'resolve("Game_Scan"); find(OTHER, "a");'):
            self.assertFails(run(sig + use, without('Game_Scan')), 'Game_Scan')
        named, scanned = c.references({'a.cpp': sig, 'b.cpp': 'resolve("Game_Scan");'}, KNOWN)
        self.assertNotIn('Game_Scan', scanned)

    def test_resolve_with_a_pattern_fallback_is_exempt(self):
        source = ('const runtime::Sig S{"Game_Scan", PATTERN, 0x10};\n'
                  'uintptr_t at = swofty::api->resolve("Game_Scan");\nif (!at)\n    at = runtime::find(S, "a", "b");')
        self.assertEqual(run(source, without('Game_Scan')), [])

    def test_advice_matches_the_reason(self):
        for reason, fix in (('no record in re/db holds this name', 'binding.py new'),
                            ('functions: experimental but no signature', 'binding.py verify'),
                            ('functions: L2 without an agree verify row', 'binding.py agree'),
                            ('functions: L2 whose newest verify row is an agree made at L1', 'binding.py agree'),
                            ('functions: L2 whose newest verify row is partial', 'settle the dispute'),
                            ('functions: L1', 'raise the record to L2'),
                            ('unresolvable on this build (x)', 'name@build')):
            self.assertFails(run('resolve("Game_Load");', without('Game_Load'), why=lambda n, b: reason), fix)

    def test_listed_name_passes(self):
        self.assertEqual(run('resolve("Game_Load");', without('Game_Load'), 'Game_Load\tnot reviewed'), [])

    def test_listed_name_exported_again_fails(self):
        self.assertFails(run('resolve("Game_Load");', allow='Game_Load\tnot reviewed'), 'exported again on ea, steam')

    def test_contribution_only_warns_on_exported_again(self):
        warnings = []
        self.assertEqual(run('resolve("Game_Load");', allow='Game_Load\tnot reviewed', warnings=warnings), [])
        self.assertIn('exported again', warnings[0])
        self.assertFails(run('resolve("Game_Load");', without('Game_Load'), warnings=[]), 'not exported')
        self.assertFails(run('', allow='Game_Load\tnot reviewed', warnings=[]), 'no longer asked for')

    def test_listed_name_no_longer_asked_for_fails(self):
        self.assertFails(run('', without('Game_Load'), 'Game_Load\tnot reviewed'), 'no longer asked for')

    def test_missing_on_one_build_names_it(self):
        self.assertFails(run('resolve("Game_Load");', without('Game_Load', on=('ea',))), 'not exported on ea.')

    def test_build_entry_covers_only_its_build(self):
        source = 'resolve("Game_Load");'
        self.assertEqual(run(source, without('Game_Load', on=('ea',)), 'Game_Load@ea\tSteam only'), [])
        self.assertFails(run(source, without('Game_Load'), 'Game_Load@ea\tSteam only'), 'not exported on steam')
        self.assertFails(run(source, allow='Game_Load@ea\tSteam only'), 'exported again on ea')

    def test_plain_entry_narrows_when_one_build_gets_it_back(self):
        self.assertFails(run('resolve("Game_Load");', without('Game_Load', on=('ea',)), 'Game_Load\tnot reviewed'),
                         'exported again on steam')

    def test_entry_needs_a_reason_and_a_real_build(self):
        with self.assertRaises(ValueError):
            c.parse_allow('Game_Load\t ')
        self.assertFails(run('resolve("Game_Load");', allow='Game_Load@gog\tx'), 'unknown build')


if __name__ == '__main__':
    unittest.main()
