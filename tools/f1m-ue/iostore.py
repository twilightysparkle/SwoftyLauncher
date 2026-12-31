"""UE 5.1 IoStore containers (TOC version 5) for the F1 Manager 2024 cook pipeline.

    iostore.py list <utoc>                              the files and packages of a container
    iostore.py subset <utoc> <prefix> <outdir> <stem>   the files under <prefix> (a path like
                                                        F1Manager24/Content/SwoftyTracks/) as a container of their own
    iostore.py check <utoc> [--prefix /Game/SwoftyTracks/] [--report <json>]
                                                        a cooked set: every package under the prefix, versioned
                                                        (tagged properties), no shader library references; --report
                                                        writes the files, the entries outside the prefix and the
                                                        problems as json

Reads uncompressed, unencrypted containers only (the cook writes them that way). The packages and bulk data of a
subset keep their chunks and chunk hashes; the container header is rebuilt with their store entries.
"""

import json
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cityhash import name_id  # noqa: E402
from blake3_py import blake3  # noqa: E402

MAGIC = b'-==--==--==--==-'
BLOCK = 0x10000
KIND_PACKAGE, KIND_HEADER = 1, 6
PKG_UNVERSIONED = 0x2000
FLAG_COMPRESSED, FLAG_ENCRYPTED, FLAG_SIGNED, FLAG_INDEXED = 1, 2, 4, 8


def fstring(b, i):
    n = struct.unpack_from('<i', b, i)[0]
    i += 4
    if n == 0:
        return '', i
    if n < 0:
        return b[i:i - 2 * n].decode('utf-16le').rstrip('\0'), i - 2 * n
    return b[i:i + n].decode('utf-8', 'replace').rstrip('\0'), i + n


def put_fstring(s):
    if not s.isascii():
        wide = (s + '\0').encode('utf-16le')
        return struct.pack('<i', -(len(wide) // 2)) + wide
    b = s.encode('utf-8') + b'\0'
    return struct.pack('<i', len(b)) + b


def package_name(path):
    p = path.replace('\\', '/')
    while p.startswith('../'):
        p = p[3:]
    low = p.lower()
    for ext in ('.uasset', '.umap', '.m.ubulk', '.ubulk', '.uptnl'):
        if low.endswith(ext):
            p = p[:-len(ext)]
            break
    else:
        return None
    root, sep, rest = p.partition('/Content/')
    if not sep:
        return None
    if root == 'Engine':
        return '/Engine/' + rest
    if '/Plugins/' in root:
        return '/' + root.rsplit('/', 1)[1] + '/' + rest
    return '/Game/' + rest


class Container:
    def __init__(self, utoc):
        self.utoc = utoc
        self.ucas = utoc[:-5] + '.ucas'
        d = self.d = open(utoc, 'rb').read()
        if d[:16] != MAGIC:
            raise SystemExit(f'{utoc}: not a utoc')
        self.version = d[16]
        hs, ec, cbec, cbes, cmnc, cmnl, self.block_size, dirsz = struct.unpack_from('<IIIIIIII', d, 20)
        self.container_id = struct.unpack_from('<Q', d, 56)[0]
        self.flags = d[80]
        if self.flags & (FLAG_ENCRYPTED | FLAG_SIGNED):
            raise SystemExit(f'{utoc}: encrypted or signed containers are not read here')
        seeds = struct.unpack_from('<I', d, 84)[0]
        nophash = struct.unpack_from('<I', d, 96)[0]
        i = hs
        self.ids = [d[i + 12 * k:i + 12 * k + 12] for k in range(ec)]
        i += 12 * ec
        self.offsets = []
        for k in range(ec):
            e = d[i + 10 * k:i + 10 * k + 10]
            self.offsets.append((int.from_bytes(e[:5], 'big'), int.from_bytes(e[5:], 'big')))
        i += 10 * ec + 4 * (seeds + nophash)
        self.blocks = []
        for k in range(cbec):
            e = d[i + cbes * k:i + cbes * k + 12]
            self.blocks.append((int.from_bytes(e[:5], 'little'), int.from_bytes(e[5:8], 'little'),
                                int.from_bytes(e[8:11], 'little'), e[11]))
        i += cbec * cbes + cmnc * cmnl
        self.paths = {}
        if self.flags & FLAG_INDEXED and dirsz:
            self._directory(d[i:i + dirsz])
        i += dirsz
        self.metas = [d[i + 33 * k:i + 33 * k + 33] for k in range(ec)]

    def _directory(self, b):
        mount, j = fstring(b, 0)
        nd = struct.unpack_from('<i', b, j)[0]
        j += 4
        dirs = [struct.unpack_from('<IIII', b, j + 16 * k) for k in range(nd)]
        j += 16 * nd
        nf = struct.unpack_from('<i', b, j)[0]
        j += 4
        files = [struct.unpack_from('<III', b, j + 12 * k) for k in range(nf)]
        j += 12 * nf
        ns = struct.unpack_from('<i', b, j)[0]
        j += 4
        strs = []
        for _ in range(ns):
            s, j = fstring(b, j)
            strs.append(s)
        stack = [(0, mount)] if nd else []
        while stack:
            di, path = stack.pop()
            name, child, sib, f = dirs[di]
            here = path + (strs[name] + '/' if name != 0xFFFFFFFF else '')
            while f != 0xFFFFFFFF:
                self.paths[k_path(here + strs[files[f][0]])] = files[f][2]
                f = files[f][1]
            c = child
            while c != 0xFFFFFFFF:
                stack.append((c, here))
                c = dirs[c][2]

    def read(self, index):
        off, ln = self.offsets[index]
        if not ln:
            return b''
        out = bytearray()
        with open(self.ucas, 'rb') as f:
            first, last = off // self.block_size, (off + ln - 1) // self.block_size
            for bi in range(first, last + 1):
                boff, csz, usz, method = self.blocks[bi]
                if method:
                    raise SystemExit(f'{self.utoc}: compressed blocks are not read here')
                f.seek(boff)
                data = f.read(usz)
                if len(data) != usz:
                    raise ValueError(f'{self.ucas}: incomplete block {bi}')
                out += data
        s = off - first * self.block_size
        return bytes(out[s:s + ln])

    def header_index(self):
        found = [k for k, c in enumerate(self.ids) if c[11] == KIND_HEADER]
        return found[0] if found else None

    def store_entries(self):
        k = self.header_index()
        return parse_header(self.read(k)) if k is not None else {}


def k_path(p):
    while p.startswith('../'):
        p = p[3:]
    return p


def parse_header(h):
    sig, ver, cid = struct.unpack_from('<IIQ', h, 0)
    if sig != 0x496F436E:
        raise SystemExit('not a container header')
    i = 16
    n = struct.unpack_from('<i', h, i)[0]
    i += 4
    ids = struct.unpack_from('<%dQ' % n, h, i)
    i += 8 * n
    nb = struct.unpack_from('<i', h, i)[0]
    i += 4
    table = h[i:i + nb]
    out = {}
    for k, pid in enumerate(ids):
        at = 24 * k
        ec, bc, ni, oi, ns, os_ = struct.unpack_from('<iiIIII', table, at)
        imports = list(struct.unpack_from('<%dQ' % ni, table, at + 8 + oi)) if ni else []
        shaders = [table[at + 16 + os_ + 20 * s:at + 36 + os_ + 20 * s] for s in range(ns)] if ns else []
        out[pid] = dict(export_count=ec, export_bundle_count=bc, imports=imports, shaders=shaders)
    return out


def build_header(cid, entries):
    ids = sorted(entries)
    out = bytearray(struct.pack('<IIQ', 0x496F436E, 2, cid))
    out += struct.pack('<i', len(ids)) + b''.join(struct.pack('<Q', p) for p in ids)
    table = bytearray(24 * len(ids))
    tail = bytearray()
    for k, pid in enumerate(ids):
        e = entries[pid]
        at = 24 * k
        struct.pack_into('<ii', table, at, e['export_count'], e['export_bundle_count'])
        for field, items, blob in ((at + 8, e['imports'], b''.join(struct.pack('<Q', x) for x in e['imports'])),
                                   (at + 16, e['shaders'], b''.join(e['shaders']))):
            off = len(table) + len(tail) - field if items else 0
            struct.pack_into('<II', table, field, len(items), off)
            tail += blob
    body = bytes(table + tail)
    out += struct.pack('<i', len(body)) + body
    out += struct.pack('<iiIii', 0, 0, 0, 0, 0)
    out += b'\0' * ((-len(out)) % 16)
    return bytes(out)


def directory_index(mount, files):
    dirs = [[0xFFFFFFFF] * 4]
    fentries = []
    strings = []
    sidx = {}

    def s(x):
        if x not in sidx:
            sidx[x] = len(strings)
            strings.append(x)
        return sidx[x]

    children = {0: {}}
    last_child = {}
    last_file = {}
    for path, toc_index in files:
        parts = path.split('/')
        d = 0
        for p in parts[:-1]:
            if p not in children[d]:
                nd = len(dirs)
                dirs.append([s(p), 0xFFFFFFFF, 0xFFFFFFFF, 0xFFFFFFFF])
                children[nd] = {}
                if d in last_child:
                    dirs[last_child[d]][2] = nd
                else:
                    dirs[d][1] = nd
                last_child[d] = nd
                children[d][p] = nd
            d = children[d][p]
        fi = len(fentries)
        fentries.append([s(parts[-1]), 0xFFFFFFFF, toc_index])
        if d in last_file:
            fentries[last_file[d]][1] = fi
        else:
            dirs[d][3] = fi
        last_file[d] = fi
    out = bytearray(put_fstring(mount))
    out += struct.pack('<i', len(dirs)) + b''.join(struct.pack('<IIII', *x) for x in dirs)
    out += struct.pack('<i', len(fentries)) + b''.join(struct.pack('<III', *x) for x in fentries)
    out += struct.pack('<i', len(strings)) + b''.join(put_fstring(x) for x in strings)
    return bytes(out)


def empty_pak(path, mount='../../../'):
    index = put_fstring(mount) + struct.pack('<i', 0)
    import hashlib
    footer = struct.pack('<BIIqq', 0, 0x5A6F12E1, 3, 0, len(index)) + hashlib.sha1(index).digest()
    open(path, 'wb').write(index + footer)


def write_container(outdir, stem, chunks, entries, mount='../../../'):
    """chunks: (chunk id bytes, data, path or None, meta bytes or None); entries: package id -> store entry."""
    cid = name_id(stem)
    header = build_header(cid, entries)
    chunks = list(chunks) + [(struct.pack('<QHBB', cid, 0, 0, KIND_HEADER), header, None, None)]
    ucas = bytearray()
    offsets = []
    blocks = []
    for _, data, _, _ in chunks:
        offsets.append((len(blocks) * BLOCK, len(data)))
        for i in range(0, max(len(data), 1), BLOCK):
            part = data[i:i + BLOCK]
            blocks.append((len(ucas), len(part)))
            ucas += part
    dirx = directory_index(mount, [(p, k) for k, (_, _, p, _) in enumerate(chunks) if p])
    toc = bytearray(144)
    toc[0:16] = MAGIC
    toc[16] = 5
    struct.pack_into('<IIIIIIII', toc, 20, 144, len(chunks), len(blocks), 12, 0, 32, BLOCK, len(dirx))
    struct.pack_into('<I', toc, 52, 1)
    struct.pack_into('<Q', toc, 56, cid)
    toc[80] = FLAG_INDEXED
    struct.pack_into('<Q', toc, 88, 0xFFFFFFFFFFFFFFFF)
    for c, _, _, _ in chunks:
        toc += c
    for off, ln in offsets:
        toc += off.to_bytes(5, 'big') + ln.to_bytes(5, 'big')
    for off, ln in blocks:
        toc += off.to_bytes(5, 'little') + ln.to_bytes(3, 'little') + ln.to_bytes(3, 'little') + b'\0'
    toc += dirx
    for _, data, _, meta in chunks:
        toc += meta if meta else blake3(data)[:20] + b'\0' * 13
    os.makedirs(outdir, exist_ok=True)
    open(os.path.join(outdir, stem + '.utoc'), 'wb').write(toc)
    open(os.path.join(outdir, stem + '.ucas'), 'wb').write(ucas)
    empty_pak(os.path.join(outdir, stem + '.pak'), mount)
    return [os.path.join(outdir, stem + e) for e in ('.utoc', '.ucas', '.pak')]


def subset(utoc, prefix, outdir, stem):
    c = Container(utoc)
    entries = c.store_entries()
    by_index = {k: p for p, k in c.paths.items()}
    chunks = []
    keep = {}
    for k, cid in enumerate(c.ids):
        path = by_index.get(k)
        if path is None or not path.startswith(prefix):
            continue
        pid = struct.unpack_from('<Q', cid, 0)[0]
        if cid[11] == KIND_PACKAGE:
            keep[pid] = entries[pid]
        chunks.append((cid, c.read(k), path, c.metas[k]))
    if not chunks:
        raise SystemExit(f'{utoc}: nothing under {prefix}')
    return write_container(outdir, stem, chunks, keep), len(chunks), len(keep)


def summary(data):
    has_ver, header_size, name_i, name_n, flags = struct.unpack_from('<IIIII', data, 0)
    return dict(versioned=bool(has_ver) and not flags & PKG_UNVERSIONED, flags=flags)


def check(utoc, prefix='/Game/SwoftyTracks/', report=None):
    c = Container(utoc)
    entries = c.store_entries()
    problems = []
    packages = 0
    outside = set()
    ours = set()
    for path, k in sorted(c.paths.items()):
        name = package_name(path)
        if name is None:
            problems.append(f'{path}: not a package file')
            continue
        if not name.startswith(prefix):
            problems.append(f'{path}: {name} is not under {prefix}')
        if c.ids[k][11] != KIND_PACKAGE:
            continue
        packages += 1
        pid = struct.unpack_from('<Q', c.ids[k], 0)[0]
        ours.add(pid)
        s = summary(c.read(k))
        if not s['versioned']:
            problems.append(f'{path}: unversioned (flags {s["flags"]:#x}); cook without -unversioned')
        e = entries.get(pid)
        if e is None:
            problems.append(f'{path}: no store entry')
            continue
        if e['shaders']:
            problems.append(f'{path}: {len(e["shaders"])} shader map hashes (needs a shader library; set '
                            'bShareMaterialShaderCode=False)')
        outside.update(e['imports'])
    if not packages:
        problems.append('no cooked packages found in the directory index')
    outside -= ours
    print(f'{utoc}: {len(c.paths)} files, {packages} packages, {len(outside)} imported packages from the game')
    for p in problems:
        print('  ' + p)
    if report:
        stray = sorted(path for path in c.paths if (package_name(path) or '').startswith(prefix) is False)
        with open(report, 'w') as f:
            json.dump({'utoc': os.path.basename(utoc), 'prefix': prefix, 'files': len(c.paths), 'packages': packages,
                       'outside_prefix': stray, 'problems': problems, 'ok': not problems}, f, indent=1)
    return not problems


def main(argv):
    if len(argv) >= 2 and argv[0] == 'list':
        c = Container(argv[1])
        entries = c.store_entries()
        for path, k in sorted(c.paths.items()):
            pid = struct.unpack_from('<Q', c.ids[k], 0)[0]
            e = entries.get(pid) if c.ids[k][11] == KIND_PACKAGE else None
            extra = f' exports {e["export_count"]} imports {len(e["imports"])}' if e else ''
            print(f'{c.offsets[k][1]:>12} {path}{extra}')
        return 0
    if len(argv) == 5 and argv[0] == 'subset':
        files, n, p = subset(*argv[1:])
        print(f'{files[0]}: {n} files, {p} packages')
        return 0
    if len(argv) >= 2 and argv[0] == 'check':
        prefix = argv[argv.index('--prefix') + 1] if '--prefix' in argv else '/Game/SwoftyTracks/'
        report = argv[argv.index('--report') + 1] if '--report' in argv else None
        return 0 if check(argv[1], prefix, report) else 1
    print(__doc__)
    return 2


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
