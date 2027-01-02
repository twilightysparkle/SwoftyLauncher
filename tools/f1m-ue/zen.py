"""Reads UE 5.1 cooked zen packages (the .uasset/.umap bytes an IoStore container holds) and the unversioned
properties of their exports, with the game's usmap for the property layouts.

    zen.py <package> --usmap <file> [--class Name ...] [--export Name ...]

prints each matching export's properties. Values are read for the types cooked levels use; a Text property, or a
struct whose layout the usmap lacks, stops the export with an error rather than a guess.
"""

import argparse
import struct
import sys

COMMAND_SERIALIZE = 1
EXPORT_SIZE = 72
BUNDLE_SIZE = 16
NATIVE = {
    'Vector': 24, 'Vector2D': 16, 'Vector4': 32, 'Rotator': 24, 'Quat': 32, 'IntPoint': 8, 'IntVector': 12,
    'Color': 4, 'LinearColor': 16, 'Guid': 16, 'Box': 49, 'Box2D': 33, 'Plane': 32, 'Matrix': 128, 'DateTime': 8,
    'Timespan': 8, 'FrameNumber': 4, 'Vector3f': 12, 'Vector2f': 8, 'Vector4f': 16, 'Rotator3f': 12,
}
SOFT_PATHS = {'SoftObjectPath', 'SoftClassPath'}


class Reader:
    def __init__(self, data, pos=0):
        self.data, self.pos = data, pos

    def take(self, n):
        if n < 0 or self.pos + n > len(self.data):
            raise ValueError(f'read of {n} bytes at {self.pos} runs past {len(self.data)}')
        b = self.data[self.pos:self.pos + n]
        self.pos += n
        return b

    def u(self, fmt):
        b = self.take(struct.calcsize('<' + fmt))
        v = struct.unpack('<' + fmt, b)
        return v if len(v) > 1 else v[0]


class Export:
    def __init__(self, index, serial_offset, serial_size, name, number, outer, class_index):
        self.index, self.serial_offset, self.serial_size = index, serial_offset, serial_size
        self.name, self.number, self.outer, self.class_index = name, number, outer, class_index
        self.data_at = None

    @property
    def full_name(self):
        return self.name if not self.number else f'{self.name}_{self.number - 1}'


class Package:
    def __init__(self, data):
        self.data = data
        r = Reader(data)
        has_versioning = r.u('I') != 0
        self.header_size = r.u('I')
        name_index, _ = r.u('II')
        self.flags = r.u('I')
        cooked_header_size = r.u('I')
        hashes_at, imports_at, exports_at, entries_at, graph_at = r.u('5I')
        if has_versioning:
            r.take(16)
            r.take(20 * r.u('I'))
        self.names = self._names(r)
        self.name = self.names[name_index]
        r = Reader(data, imports_at)
        self.imports = [r.u('Q') for _ in range((exports_at - imports_at) // 8)]
        count = (entries_at - exports_at) // EXPORT_SIZE
        self.exports = []
        for i in range(count):
            r = Reader(data, exports_at + i * EXPORT_SIZE)
            off, size = r.u('QQ')
            ni, number = r.u('II')
            outer, cls = r.u('QQ')
            self.exports.append(Export(i, off, size, self.names[ni & 0x3fffffff], number,
                                       outer if outer >> 62 == 0 and outer < count else None, cls))
        r = Reader(data, entries_at)
        commands = [r.u('II') for _ in range((graph_at - entries_at) // 8)]
        r = Reader(data, graph_at)
        covered = 0
        while covered < len(commands):
            at, first, n = r.u('QII')
            for e, command in commands[first:first + n]:
                if command == COMMAND_SERIALIZE:
                    self.exports[e].data_at = at
                    at += self.exports[e].serial_size
            covered += n
        base = cooked_header_size if all(e.serial_offset >= cooked_header_size for e in self.exports) else 0
        for e in self.exports:
            if e.data_at is None:
                e.data_at = e.serial_offset - base

    @staticmethod
    def _names(r):
        n = r.u('I')
        if not n:
            return []
        r.u('I')
        r.u('Q')
        r.take(8 * n)
        headers = r.take(2 * n)
        start = r.pos
        out = []
        for k in range(n):
            h0, h1 = headers[2 * k], headers[2 * k + 1]
            wide, length = h0 & 0x80, (h0 & 0x7f) << 8 | h1
            if wide:
                if (r.pos - start) % 2:
                    r.take(1)
                out.append(r.take(2 * length).decode('utf-16-le'))
            else:
                out.append(r.take(length).decode('latin-1'))
        return out

    def export_data(self, e):
        start = self.header_size + e.data_at
        return self.data[start:start + e.serial_size]

    def export_start(self, e):
        return self.header_size + e.data_at


def header(r):
    fragments = []
    while True:
        v = r.u('H')
        fragments.append((v & 0x7f, bool(v & 0x80), v >> 9))
        if v & 0x100:
            break
    zeros = sum(n for _, z, n in fragments if z)
    if zeros == 0:
        mask = 0
    elif zeros <= 8:
        mask = r.u('B')
    elif zeros <= 16:
        mask = r.u('H')
    else:
        mask = 0
        for w in range((zeros + 31) // 32):
            mask |= r.u('I') << (32 * w)
    fields, k, bit = [], 0, 0
    for skip, zero, num in fragments:
        k += skip
        for _ in range(num):
            fields.append((k, zero and (mask >> bit) & 1 == 1))
            if zero:
                bit += 1
            k += 1
    return fields


class Props:
    def __init__(self, usmap, package):
        self.u, self.p = usmap, package

    def layout(self, name):
        out, base = {}, 0
        while name:
            s = self.u.structs.get(name)
            if s is None:
                raise KeyError(f'the usmap has no {name}')
            for p in s['props']:
                for d in range(p['dim']):
                    out[base + p['index'] + d] = (p['name'] if p['dim'] == 1 else f'{p["name"]}[{d}]', p['type'])
            base += s['count']
            name = s['super']
        return out

    def name(self, r):
        i, n = r.u('II')
        s = self.p.names[i & 0x3fffffff] if (i & 0x3fffffff) < len(self.p.names) else f'?{i}'
        return s if not n else f'{s}_{n - 1}'

    def fstring(self, r):
        n = r.u('i')
        if n == 0:
            return ''
        if n < 0:
            return r.take(-2 * n).decode('utf-16-le').rstrip('\0')
        return r.take(n).decode('latin-1').rstrip('\0')

    def soft_path(self, r):
        package, asset, sub = self.name(r), self.name(r), self.fstring(r)
        path = '' if package == 'None' else package if asset == 'None' else f'{package}.{asset}'
        return f'{path}:{sub}' if sub else path

    def value(self, r, t):
        k = t[0]
        if k in ('Bool', 'Byte', 'Int8', 'EnumAsByte'):
            return r.u('B')
        if k == 'Enum':
            return self.value(r, t[1])
        if k in ('Int', 'Object', 'WeakObject', 'Interface'):
            return r.u('i')
        if k == 'UInt32':
            return r.u('I')
        if k == 'Float':
            return r.u('f')
        if k in ('Double',):
            return r.u('d')
        if k == 'Int64':
            return r.u('q')
        if k == 'UInt64':
            return r.u('Q')
        if k == 'Int16':
            return r.u('h')
        if k == 'UInt16':
            return r.u('H')
        if k == 'Name':
            return self.name(r)
        if k == 'Str':
            return self.fstring(r)
        if k in ('SoftObject', 'AssetObject'):
            return self.soft_path(r)
        if k == 'LazyObject':
            return r.take(16).hex()
        if k == 'Delegate':
            return (r.u('i'), self.name(r))
        if k == 'MulticastDelegate':
            return [(r.u('i'), self.name(r)) for _ in range(r.u('i'))]
        if k == 'FieldPath':
            path = [self.name(r) for _ in range(r.u('i'))]
            return (path, r.u('i'))
        if k == 'Array':
            return [self.value(r, t[1]) for _ in range(r.u('i'))]
        if k == 'Set':
            for _ in range(r.u('i')):
                self.value(r, t[1])
            return [self.value(r, t[1]) for _ in range(r.u('i'))]
        if k == 'Map':
            for _ in range(r.u('i')):
                self.value(r, t[1])
            return [(self.value(r, t[1]), self.value(r, t[2])) for _ in range(r.u('i'))]
        if k == 'Struct':
            return self.struct(r, t[1])
        raise ValueError(f'cannot read a {k} value')

    def struct(self, r, name):
        if name in NATIVE:
            b = r.take(NATIVE[name])
            if name in ('Vector', 'Rotator', 'Vector4', 'Quat', 'Plane'):
                return struct.unpack(f'<{len(b) // 8}d', b)
            if name in ('LinearColor', 'Vector3f', 'Vector2f', 'Vector4f', 'Rotator3f'):
                return struct.unpack(f'<{len(b) // 4}f', b)
            return b.hex()
        if name in SOFT_PATHS:
            return self.soft_path(r)
        return self.properties(r, name)

    def properties(self, r, cls, offsets=None, base=''):
        lay = self.layout(cls)
        out = {}
        for k, zero in header(r):
            if k not in lay:
                raise ValueError(f'{cls}: field {k} past its {len(lay)} properties')
            n, t = lay[k]
            if zero:
                out[n] = 0
                continue
            if offsets is not None:
                offsets[base + n] = r.pos
            out[n] = self.value(r, t)
        return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('package')
    ap.add_argument('--usmap', required=True)
    ap.add_argument('--class', dest='classes', action='append', default=[])
    ap.add_argument('--export', dest='exports', action='append', default=[])
    ap.add_argument('--script-objects', help='name -> global index json, to name classes')
    a = ap.parse_args()
    import json
    from usmap import Usmap
    pkg = Package(open(a.package, 'rb').read())
    props = Props(Usmap(a.usmap), pkg)
    classes = {}
    if a.script_objects:
        classes = {v: k for k, v in json.load(open(a.script_objects)).items()}
    for e in pkg.exports:
        cls = classes.get(e.class_index, hex(e.class_index))
        if a.classes and cls not in a.classes:
            continue
        if a.exports and e.full_name not in a.exports:
            continue
        r = Reader(pkg.export_data(e))
        try:
            v = props.properties(r, cls)
            print(e.index, e.full_name, cls, f'{r.pos}/{e.serial_size}', json.dumps(v, default=str)[:4000])
        except (ValueError, KeyError) as err:
            print(e.index, e.full_name, cls, 'error:', err)


if __name__ == '__main__':
    sys.path.insert(0, __import__('os').path.dirname(__import__('os').path.abspath(__file__)))
    main()
