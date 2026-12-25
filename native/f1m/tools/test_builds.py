#!/usr/bin/env python3
"""Tests for sites.py's build-file checks and buildport.py's scanning, on small synthetic data."""

import copy
import json
import os
import shutil
import struct
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import buildport  # noqa: E402
import sites  # noqa: E402

DB = os.path.join(os.path.dirname(HERE), 're', 'db')


def tmp_db():
    root = tempfile.mkdtemp()
    db = os.path.join(root, 'db')
    shutil.copytree(DB, db)
    return db


def read(db, name):
    return json.load(open(os.path.join(db, 'builds', name)))


def write(db, name, doc):
    json.dump(doc, open(os.path.join(db, 'builds', name), 'w'))


def pe_file(path, code, rva=0x1000, name=b'.srdata', ch=0x60000020):
    raw = 0x200
    head = bytearray(raw)
    head[:2] = b'MZ'
    struct.pack_into('<I', head, 0x3c, 0x80)
    head[0x80:0x84] = b'PE\0\0'
    struct.pack_into('<HHIIIHH', head, 0x84, 0x8664, 1, 1234, 0, 0, 240, 0x22)
    opt = 0x98
    struct.pack_into('<H', head, opt, 0x20B)
    struct.pack_into('<Q', head, opt + 24, 0x140000000)
    struct.pack_into('<I', head, opt + 56, rva + len(code))
    sec = opt + 240
    struct.pack_into('<8sIIIIIIHHI', head, sec, name, len(code), rva, len(code), raw, 0, 0, 0, 0, ch)
    with open(path, 'wb') as f:
        f.write(bytes(head) + code)


class Database(unittest.TestCase):
    def test_the_shipped_files_agree(self):
        sigs, rows, builds, caps, methods, loader_ids = sites.load_all(DB)
        names = {b['label'] for b in builds}
        self.assertIn('Steam 1.11.0', names)
        self.assertIn('Epic 1.10.0', names)

    def test_steam_has_every_row_and_epic_only_what_resolves(self):
        sigs, rows, builds, caps, methods, loader_ids = sites.load_all(DB)
        targets = sites.sig_targets(sigs)
        by = {b['label']: sites.availability(b, caps, rows, loader_ids, targets) for b in builds}
        self.assertEqual(by['Steam 1.11.0']['track.slots'], '')
        self.assertEqual(by['Steam 1.11.0']['career.humans'], '')
        self.assertEqual(by['Steam 1.11.0']['career.flow'], '')
        self.assertEqual(by['Epic 1.10.0']['game'], '')
        self.assertEqual(by['Epic 1.10.0']['track.ai_base'], '')
        self.assertEqual(by['Epic 1.10.0']['track.slots'], '')
        self.assertEqual(by['Epic 1.11.0']['track.slots'], '')
        for cap in ('career.live', 'career.humans', 'career.flow', 'race.read', 'race.control', 'race.puppet'):
            self.assertEqual(by['Epic 1.11.0'][cap], '', cap)
        self.assertEqual(by['Steam 1.11.0']['career.flow.after_save'], '')
        self.assertEqual(by['Epic 1.11.0']['career.flow.after_save'], '')
        self.assertEqual(by['Steam 1.11.0']['race.puppet.writes'], '')
        rate = {b['label']: b['overrides'].get('race.puppet.rate') for b in builds}
        self.assertEqual(rate['Epic 1.11.0'][0]['expect'], 'F0 29 A1 00', 'its sim lacks a pointer before the rate')
        self.assertEqual(by['Epic 1.11.0']['race.puppet.writes'], '')
        self.assertNotEqual(by['Epic 1.10.0']['race.puppet.writes'], '')

    def test_a_build_file_must_account_for_every_row(self):
        db = tmp_db()
        doc = read(db, 'epic-1.10.0.json')
        doc['hints'].pop(next(iter(doc['hints'])))
        write(db, 'epic-1.10.0.json', doc)
        with self.assertRaises(SystemExit) as e:
            sites.load_all(db)
        self.assertIn('exactly one of', str(e.exception))

    def test_recorded_capabilities_must_follow_the_rows(self):
        db = tmp_db()
        doc = read(db, 'epic-1.10.0.json')
        doc['capabilities']['race.read'] = True
        write(db, 'epic-1.10.0.json', doc)
        with self.assertRaises(SystemExit) as e:
            sites.load_all(db)
        self.assertIn('race.read', str(e.exception))

    def test_a_row_cannot_be_a_hint_and_a_miss(self):
        db = tmp_db()
        doc = read(db, 'epic-1.10.0.json')
        rid = next(iter(doc['hints']))
        doc['unresolvable'][rid] = 'x'
        write(db, 'epic-1.10.0.json', doc)
        with self.assertRaises(SystemExit):
            sites.load_all(db)

    def test_an_override_with_a_target_makes_a_row_resolve_and_feeds_the_loader(self):
        db = tmp_db()
        doc = read(db, 'epic-1.10.0.json')
        doc['overrides']['track.slots.enum_params'] = {'target': '0x140001000', 'expect': '01 02 03 04'}
        sigs, rows, builds, caps, methods, loader_ids = sites.load_all(db, {'epic-1.10.0.json'})
        b = next(b for b in builds if b['kb'])
        write(db, 'epic-1.10.0.json', doc)
        sigs, rows, builds, caps, methods, loader_ids = sites.load_all(db)
        loader = sites.load_loader_rows(db, builds, sigs, loader_ids)
        epic = next(b for b in builds if b['label'] == 'Epic 1.10.0')
        self.assertIn((epic['sha'], 'track.slots.enum_params', 0x1000), loader)
        self.assertIn('track.slots.enum_params', epic['overrides'])
        self.assertTrue(b)

    def test_the_generated_headers_name_every_build(self):
        sigs, rows, builds, caps, methods, loader_ids = sites.load_all(DB)
        text = sites.render(builds, rows, caps, methods)
        self.assertIn('"Epic 1.10.0"', text)
        self.assertIn('"Epic 1.11.0"', text)
        self.assertIn('{".udata", ".srdata"}', text)


class Port(unittest.TestCase):
    def test_a_pattern_with_wildcards_is_found_once_or_not(self):
        data = bytes([0xCC] * 64) + bytes([0x48, 0x8B, 0x05, 1, 2, 3, 4, 0xC3]) + bytes([0xCC] * 64)
        scan = buildport.Scanner(data)
        self.assertEqual(scan.find('48 8B 05 ?? ?? ?? ?? C3'), (1, 64))
        self.assertEqual(scan.find('DE AD BE EF')[0], 0)
        self.assertEqual(buildport.Scanner(data + data).find('48 8B 05 ?? ?? ?? ?? C3')[0], 2)

    def test_a_section_is_found_by_its_layout_not_its_name(self):
        d = tempfile.mkdtemp()
        path = os.path.join(d, 'x.exe')
        pe_file(path, b'\x90' * 32 + bytes.fromhex('4889542410') + b'\x90' * 32, name=b'.weird')
        pe = buildport.Pe(path)
        self.assertEqual(pe.timestamp, 1234)
        c = buildport.classes(pe)['.weird']
        self.assertEqual((c['characteristics'], c['rank']), ('0x60000020', 1))
        row = {'id': 'x', 'section': '.udata', 'pattern': '48 89 54 24 10', 'resolve': 0, 'insn': 0, 'len': 0,
               'anchor': 0, 'expect': None}
        picked = buildport.choose_sections(pe, {'.udata': {'characteristics': '0x60000020', 'rank': 1}}, [row], {})
        self.assertEqual(picked['.udata'][0]['name'], '.weird')
        found = buildport.find_rows(pe, [row], picked, set())
        self.assertEqual(found['x'][:2], ('ok', 0x1000 + 32))

    def test_rel32_resolves_inside_the_image_and_a_wild_target_is_a_miss(self):
        code = bytearray(b'\x90' * 128)
        code[10:15] = bytes([0xE8]) + struct.pack('<i', 100 - 15)
        code[60:65] = bytes([0xE8]) + struct.pack('<i', 0x7FFFFF00)
        d = tempfile.mkdtemp()
        path = os.path.join(d, 'x.exe')
        pe_file(path, bytes(code))
        pe = buildport.Pe(path)
        base = {'id': 'x', 'section': '.udata', 'resolve': 2, 'insn': 0, 'len': 5, 'anchor': 0, 'expect': None}
        picked = {'.udata': (pe.section('.srdata'), '')}
        ok = dict(base, pattern='E8 ?? ?? ?? ?? 90 90 90 90 90 90 90')
        self.assertEqual(buildport.find_rows(pe, [dict(ok, pattern='E8 55 00 00 00')], picked, set())['x'][3], 0x1000 + 100)
        far = buildport.find_rows(pe, [dict(base, pattern='E8 00 FF FF 7F')], picked, set())
        self.assertEqual(far['x'][0], 'miss')


if __name__ == '__main__':
    unittest.main()
