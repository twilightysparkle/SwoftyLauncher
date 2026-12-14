import struct

IV = [0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A, 0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19]
PERM = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8]
CHUNK_START, CHUNK_END, PARENT, ROOT = 1, 2, 4, 8
M32 = 0xFFFFFFFF


def compress(cv, block, counter, blen, flags):
    m = list(struct.unpack('<16I', block))
    v = cv[:] + IV[:4] + [counter & M32, (counter >> 32) & M32, blen, flags]

    def g(a, b, c, d, x, y):
        v[a] = (v[a] + v[b] + x) & M32
        t = v[d] ^ v[a]; v[d] = ((t >> 16) | (t << 16)) & M32
        v[c] = (v[c] + v[d]) & M32
        t = v[b] ^ v[c]; v[b] = ((t >> 12) | (t << 20)) & M32
        v[a] = (v[a] + v[b] + y) & M32
        t = v[d] ^ v[a]; v[d] = ((t >> 8) | (t << 24)) & M32
        v[c] = (v[c] + v[d]) & M32
        t = v[b] ^ v[c]; v[b] = ((t >> 7) | (t << 25)) & M32

    for r in range(7):
        g(0, 4, 8, 12, m[0], m[1]); g(1, 5, 9, 13, m[2], m[3])
        g(2, 6, 10, 14, m[4], m[5]); g(3, 7, 11, 15, m[6], m[7])
        g(0, 5, 10, 15, m[8], m[9]); g(1, 6, 11, 12, m[10], m[11])
        g(2, 7, 8, 13, m[12], m[13]); g(3, 4, 9, 14, m[14], m[15])
        if r < 6:
            m = [m[PERM[i]] for i in range(16)]
    return [v[i] ^ v[i + 8] for i in range(8)] + [v[i + 8] ^ cv[i] for i in range(8)]


def chunk_output(data, counter):
    cv = IV[:]
    blocks = [data[i:i + 64] for i in range(0, len(data), 64)] or [b'']
    for j, b in enumerate(blocks[:-1]):
        flags = CHUNK_START if j == 0 else 0
        cv = compress(cv, b, counter, 64, flags)[:8]
    last = blocks[-1]
    flags = (CHUNK_START if len(blocks) == 1 else 0) | CHUNK_END
    return cv, last.ljust(64, b'\0'), counter, len(last), flags


def blake3(data):
    chunks = [data[i:i + 1024] for i in range(0, len(data), 1024)] or [b'']
    stack = []
    for idx, c in enumerate(chunks):
        out = chunk_output(c, idx)
        if idx == len(chunks) - 1:
            node = out
            while stack:
                left = stack.pop()
                cv = compress(*node)[:8]
                node = (IV[:], struct.pack('<16I', *(left + cv)), 0, 64, PARENT)
            cv, block, counter, blen, flags = node
            return struct.pack('<8I', *compress(cv, block, counter, blen, flags | ROOT)[:8])
        cv = compress(*out)[:8]
        total = idx + 1
        while total & 1 == 0:
            left = stack.pop()
            cv = compress(IV[:], struct.pack('<16I', *(left + cv)), 0, 64, PARENT)[:8]
            total >>= 1
        stack.append(cv)


if __name__ == '__main__':
    assert blake3(b'').hex() == 'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262'
    data = bytes(i % 251 for i in range(3075))
    print(blake3(data).hex())
