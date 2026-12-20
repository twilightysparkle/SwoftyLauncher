#!/usr/bin/env python3
"""Writes native/f1m/loader/keplerapi.def from the game's own KeplerAPI.dll: one forwarder per export, each to the same
name in KeplerAPI_real, which is where the launcher puts the game's DLL when the stand-in takes its name.

    kepler_def.py KeplerAPI.dll              prints the .def
    kepler_def.py KeplerAPI.dll --check      exits 1 when native/f1m/loader/keplerapi.def is not what it prints

The DLL is read, never changed. Standard library only.
"""

import argparse
import struct
import sys
from pathlib import Path

DEF = Path(__file__).resolve().parents[1] / "loader" / "keplerapi.def"
REAL = "KeplerAPI_real"


def export_names(data: bytes) -> list[str]:
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[pe : pe + 4] != b"PE\0\0":
        raise SystemExit("kepler_def: not a PE file")
    coff = pe + 4
    sections, opt_size = struct.unpack_from("<H", data, coff + 2)[0], struct.unpack_from("<H", data, coff + 16)[0]
    opt = coff + 20
    if struct.unpack_from("<H", data, opt)[0] != 0x20B:
        raise SystemExit("kepler_def: not PE32+")
    export_rva = struct.unpack_from("<I", data, opt + 112)[0]
    spans = []
    for i in range(sections):
        s = coff + 20 + opt_size + 40 * i
        vsize, va, raw_size, raw = struct.unpack_from("<IIII", data, s + 8)
        spans.append((va, max(vsize, raw_size), raw))

    def at(rva: int) -> int:
        for va, size, raw in spans:
            if va <= rva < va + size:
                return rva - va + raw
        raise SystemExit(f"kepler_def: RVA {rva:#x} is in no section")

    if not export_rva:
        raise SystemExit("kepler_def: no export table")
    exp = at(export_rva)
    count, names_rva = struct.unpack_from("<I", data, exp + 24)[0], struct.unpack_from("<I", data, exp + 32)[0]
    names_off = at(names_rva)
    names = []
    for i in range(count):
        off = at(struct.unpack_from("<I", data, names_off + 4 * i)[0])
        names.append(data[off : data.index(b"\0", off)].decode("ascii"))
    return names


def render(names: list[str]) -> str:
    lines = ["LIBRARY KeplerAPI.dll", "EXPORTS"]
    lines += [f"    {n}={REAL}.{n}" for n in sorted(set(names))]
    return "\n".join(lines) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dll", type=Path)
    ap.add_argument("--check", action="store_true")
    args = ap.parse_args()
    text = render(export_names(args.dll.read_bytes()))
    if args.check:
        if DEF.read_text() != text:
            print(f"kepler_def: {DEF} is not what {args.dll} makes", file=sys.stderr)
            return 1
        return 0
    sys.stdout.write(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
