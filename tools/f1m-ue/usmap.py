"""Reads a .usmap mappings file (uncompressed, versions 0-3, with the optional EXTC paths extension), as UE4SS dumps
it from the running game: every class and struct with its super and serialized properties, and every enum."""

import struct

TYPES = ['Byte', 'Bool', 'Int', 'Float', 'Object', 'Name', 'Delegate', 'Double', 'Array', 'Struct', 'Str', 'Text',
         'Interface', 'MulticastDelegate', 'WeakObject', 'LazyObject', 'AssetObject', 'SoftObject', 'UInt64',
         'UInt32', 'UInt16', 'Int64', 'Int16', 'Int8', 'Map', 'Set', 'Enum', 'FieldPath', 'EnumAsByte']


class _R:
    def __init__(self, b):
        self.b, self.i = b, 0

    def u(self, fmt):
        v = struct.unpack_from('<' + fmt, self.b, self.i)
        self.i += struct.calcsize('<' + fmt)
        return v if len(v) > 1 else v[0]


class Usmap:
    def __init__(self, path):
        b = open(path, 'rb').read()
        magic, ver = struct.unpack_from('<HB', b, 0)
        if magic != 0x30C4:
            raise ValueError(f'{path}: not a usmap')
        i = 3
        if ver >= 1:
            has_versioning = struct.unpack_from('<i', b, i)[0]
            i += 4
            if has_versioning:
                i += 8
                customs = struct.unpack_from('<i', b, i)[0]
                i += 4 + 20 * customs + 4
        comp, csize, usize = struct.unpack_from('<BII', b, i)
        i += 9
        if comp != 0:
            raise ValueError(f'{path}: compressed usmap (method {comp}); dump it uncompressed')
        r = _R(b[i:i + usize])
        self.version = ver
        self.names = []
        for _ in range(r.u('i')):
            ln = r.u('H') if ver >= 2 else r.u('B')
            self.names.append(r.b[r.i:r.i + ln].decode('utf-8', 'replace'))
            r.i += ln
        self.enums = {}
        for _ in range(r.u('I')):
            name = self.names[r.u('i')]
            count = r.u('H') if ver >= 3 else r.u('B')
            self.enums[name] = [self.names[r.u('I')] for _ in range(count)]
        self.structs = {}
        for _ in range(r.u('I')):
            name = self.names[r.u('i')]
            sup = r.u('i')
            prop_count, ser_count = r.u('H'), r.u('H')
            props = []
            for _ in range(ser_count):
                index, dim, pname = r.u('H'), r.u('B'), self.names[r.u('i')]
                props.append(dict(index=index, dim=dim, name=pname, type=self._type(r)))
            self.structs[name] = dict(super=self.names[sup] if sup != -1 else None, count=prop_count, props=props)
        self.paths = {}
        if r.i + 4 <= len(r.b) and r.u('I') == 0x54584543:
            r.u('B')
            for _ in range(r.u('I')):
                eid, size = r.u('I'), r.u('I')
                end = r.i + size
                if eid == 0x48545050:
                    r.u('B')
                    for name in list(self.enums)[:r.u('I')]:
                        self.paths[name] = self.names[r.u('i')]
                    for name in list(self.structs)[:r.u('I')]:
                        self.paths[name] = self.names[r.u('i')]
                r.i = end

    def _type(self, r):
        t = TYPES[r.u('B')]
        if t in ('Enum', 'EnumAsByte'):
            return ('Enum', self._type(r), self.names[r.u('i')])
        if t == 'Struct':
            return ('Struct', self.names[r.u('i')])
        if t in ('Array', 'Set'):
            return (t, self._type(r))
        if t == 'Map':
            return ('Map', self._type(r), self._type(r))
        return (t,)
