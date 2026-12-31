#!/usr/bin/env python3
"""Fails unless the named export of a x64 DLL begins a function with an entry in .pdata."""

import struct
import sys


def check(path, name):
    data = open(path, 'rb').read()
    pe = struct.unpack_from('<I', data, 0x3C)[0]
    sections, optional_size = struct.unpack_from('<H12xH', data, pe + 6)
    optional = pe + 24
    directories = optional + 112
    table = [struct.unpack_from('<IIII', data, optional + optional_size + 40 * i + 8) for i in range(sections)]

    def offset(rva):
        for virtual_size, virtual, raw_size, raw in table:
            if virtual <= rva < virtual + max(virtual_size, raw_size):
                return rva - virtual + raw
        raise SystemExit(f'{path}: no section holds rva {rva:#x}')

    def u32(rva):
        return struct.unpack_from('<I', data, offset(rva))[0]

    exports = struct.unpack_from('<I', data, directories)[0]
    functions, names, ordinals = (u32(exports + at) for at in (28, 32, 36))
    for i in range(u32(exports + 24)):
        start = offset(u32(names + 4 * i))
        if data[start:data.index(b'\0', start)].decode() != name:
            continue
        ordinal = struct.unpack_from('<H', data, offset(ordinals + 2 * i))[0]
        address = u32(functions + 4 * ordinal)
        pdata, size = struct.unpack_from('<II', data, directories + 3 * 8)
        if any(u32(pdata + at) == address for at in range(0, size, 12)):
            print(f'{path}: {name} at {address:#x} has unwind data')
            return
        raise SystemExit(f'{path}: {name} at {address:#x} has no .pdata entry')
    raise SystemExit(f'{path}: does not export {name}')


if __name__ == '__main__':
    check(sys.argv[1], sys.argv[2])
