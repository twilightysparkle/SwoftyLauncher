#!/usr/bin/env python3
"""Checks that Swofty Std native for F1 Manager 2024 is complete: the loader (version.dll), its stand-in for the game's
KeplerAPI.dll (carrier/KeplerAPI.dll) and the core (swofty/native/swofty_std.dll), each an x86-64 PE DLL that exports
what the sources say it does.

    check_dist.py DIR               native/f1m/build.sh's native/dist-f1m (version.dll, swofty/native/swofty_std.dll)
    check_dist.py --bundle DIR      a release folder: the same files in native/f1_manager_24/, beside bin/
    check_dist.py --archive FILE    a release .tar.gz or .zip: <its one top folder>/native/f1_manager_24/

native/f1_manager_24/ beside bin/ is where the launcher looks for them (BUNDLED in
packages/core/src/games/f1_manager_24/native.rs), on Linux and Windows alike.

The exports it expects come from this checkout:
- the loader: every name native/f1m/loader/version.def exports (the system version.dll's, forwarded);
- the stand-in: every name native/f1m/loader/keplerapi.def exports (the game's KeplerAPI.dll's, each a forwarder);
- the core: every SWOFTY_F1M_EXPORT function native/f1m/core/*.cpp defines, every SwoftyF1mCore* export the SDK
  header (packages/sdk/include/swofty_f1m_api.h) declares for plugins, and every name the loader looks up in the core
  with GetProcAddress.

Exits 0 when both DLLs are there with every expected export, 1 with a line per problem otherwise, 2 on bad usage.
Standard library only, so it runs on the Linux and the Windows runners as it is.
"""

import argparse
import hashlib
import re
import struct
import sys
import tarfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
BUNDLED = "native/f1_manager_24"
LOADER = "version.dll"
CARRIER = "carrier/KeplerAPI.dll"
CORE = "swofty/native/swofty_std.dll"
AMD64 = 0x8664
DLL = 0x2000


def loader_exports(root: Path, name: str = "version.def") -> set[str]:
    text = (root / "native/f1m/loader" / name).read_text()
    body = text.split("EXPORTS", 1)[1]
    return {m.group(1) for m in re.finditer(r"^\s*(\w+)\s*=", body, re.M)}


def core_exports(root: Path) -> set[str]:
    names = set()
    for src in sorted((root / "native/f1m/core").glob("*.cpp")):
        names |= set(re.findall(r"^SWOFTY_F1M_EXPORT\b[^;{(]*?\b(\w+)\s*\(", src.read_text(), re.M))
    header = (root / "packages/sdk/include/swofty_f1m_api.h").read_text()
    names |= set(re.findall(r"^SWOFTY_F1M_EXPORT\b[^;{(]*?\b(SwoftyF1mCore\w+)\s*\(", header, re.M))
    loader = (root / "native/f1m/loader/loader_core.h").read_text()
    names |= set(re.findall(r'GetProcAddress\(\s*core\s*,\s*"(\w+)"\s*\)', loader))
    return names


class PeError(Exception):
    pass


def pe_exports(data: bytes) -> tuple[str, set[str]]:
    def u16(off: int) -> int:
        return struct.unpack_from("<H", data, off)[0]

    def u32(off: int) -> int:
        return struct.unpack_from("<I", data, off)[0]

    try:
        if data[:2] != b"MZ":
            raise PeError("not a PE file (no MZ)")
        pe = u32(0x3C)
        if data[pe : pe + 4] != b"PE\0\0":
            raise PeError("not a PE file (no PE signature)")
        coff = pe + 4
        if u16(coff) != AMD64:
            raise PeError(f"machine 0x{u16(coff):04x}, not x86-64")
        if not u16(coff + 18) & DLL:
            raise PeError("not a DLL")
        sections, opt_size = u16(coff + 2), u16(coff + 16)
        opt = coff + 20
        if u16(opt) != 0x20B:
            raise PeError("not PE32+")
        if u32(opt + 108) < 1:
            raise PeError("no data directories")
        export_rva = u32(opt + 112)
        table = opt + opt_size
        spans = []
        for i in range(sections):
            s = table + 40 * i
            vsize, va, raw_size, raw = u32(s + 8), u32(s + 12), u32(s + 16), u32(s + 20)
            spans.append((va, max(vsize, raw_size), raw))

        def at(rva: int) -> int:
            for va, size, raw in spans:
                if va <= rva < va + size:
                    return rva - va + raw
            raise PeError(f"RVA 0x{rva:x} is in no section")

        def cstr(rva: int) -> str:
            off = at(rva)
            return data[off : data.index(b"\0", off)].decode("ascii")

        if export_rva == 0:
            return "", set()
        exp = at(export_rva)
        name = cstr(u32(exp + 12))
        count, names_rva = u32(exp + 24), u32(exp + 32)
        names_off = at(names_rva) if count else 0
        return name, {cstr(u32(names_off + 4 * i)) for i in range(count)}
    except (struct.error, ValueError, UnicodeDecodeError, IndexError) as e:
        raise PeError(f"unreadable PE: {e}") from e


def check(label: str, data: bytes | None, dll_name: str, expected: set[str]) -> list[str]:
    if data is None:
        return [f"{label}: missing"]
    try:
        name, exports = pe_exports(data)
    except PeError as e:
        return [f"{label}: {e}"]
    problems = []
    if name.lower() != dll_name.lower():
        problems.append(f"{label}: its export table names {name or 'nothing'}, not {dll_name}")
    missing = sorted(expected - exports)
    if missing:
        problems.append(f"{label}: missing exports {', '.join(missing)}")
    if not problems:
        sha = hashlib.sha256(data).hexdigest()
        print(f"ok {label}: {len(data)} bytes, sha256 {sha}, {len(expected)} expected exports of {len(exports)}")
    return problems


def from_dir(base: Path):
    def read(rel: str) -> bytes | None:
        path = base.joinpath(*rel.split("/"))
        return path.read_bytes() if path.is_file() else None

    return read


def from_archive(path: Path):
    files: dict[str, bytes] = {}
    if zipfile.is_zipfile(path):
        with zipfile.ZipFile(path) as z:
            for info in z.infolist():
                if not info.is_dir():
                    files[info.filename.replace("\\", "/")] = z.read(info)
    else:
        with tarfile.open(path) as t:
            for m in t.getmembers():
                if m.isfile():
                    files[m.name.removeprefix("./")] = t.extractfile(m).read()
    tops = {n.split("/", 1)[0] for n in files if "/" in n}
    if len(tops) != 1:
        raise SystemExit(f"check_dist: {path} has {len(tops)} top folders, not one: {', '.join(sorted(tops))}")
    top = tops.pop()

    def read(rel: str) -> bytes | None:
        return files.get(f"{top}/{rel}")

    return read, top


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    where = ap.add_mutually_exclusive_group(required=True)
    where.add_argument("dist", nargs="?", type=Path, help="a dist folder (native/dist-f1m)")
    where.add_argument("--bundle", type=Path, help="a release folder, with native/f1_manager_24/ beside bin/")
    where.add_argument("--archive", type=Path, help="a release .tar.gz or .zip")
    ap.add_argument("--root", type=Path, default=ROOT, help="the checkout whose sources say what is exported")
    args = ap.parse_args()

    if args.archive:
        read, top = from_archive(args.archive)
        prefix, where_text = f"{BUNDLED}/", f"{args.archive.name}: {top}/{BUNDLED}"
    elif args.bundle:
        read, prefix, where_text = from_dir(args.bundle), f"{BUNDLED}/", f"{args.bundle}/{BUNDLED}"
    else:
        read, prefix, where_text = from_dir(args.dist), "", str(args.dist)

    want_loader, want_core = loader_exports(args.root), core_exports(args.root)
    want_carrier = loader_exports(args.root, "keplerapi.def")
    if not want_loader or not want_core or not want_carrier:
        print(f"check_dist: no exports found in the sources under {args.root}", file=sys.stderr)
        return 2
    problems = check(f"{prefix}{LOADER}", read(prefix + LOADER), LOADER, want_loader)
    problems += check(f"{prefix}{CARRIER}", read(prefix + CARRIER), "KeplerAPI.dll", want_carrier)
    problems += check(f"{prefix}{CORE}", read(prefix + CORE), CORE.rsplit("/", 1)[1], want_core)
    for p in problems:
        print(f"check_dist: {p}", file=sys.stderr)
    if problems:
        print(
            f"check_dist: Swofty Std native for F1 Manager 2024 is incomplete in {where_text}; the launcher would warn "
            "that it is not installed and arm nothing",
            file=sys.stderr,
        )
        return 1
    print(f"Swofty Std native for F1 Manager 2024 is complete in {where_text}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
