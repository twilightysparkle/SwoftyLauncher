#pragma once

#include <cstddef>

namespace swofty_core {

// Length of the longest prefix of s[0..n) that is whole, valid UTF-8 and no longer than max bytes; npos when s holds a
// control character or an invalid sequence (the string is then not a name).
inline size_t utf8_prefix(const char *s, size_t n, size_t max)
{
    size_t i = 0, keep = 0;
    while (i < n) {
        unsigned char c = static_cast<unsigned char>(s[i]);
        size_t len = c < 0x80 ? 1 : (c & 0xe0) == 0xc0 ? 2 : (c & 0xf0) == 0xe0 ? 3 : (c & 0xf8) == 0xf0 ? 4 : 0;
        if (!len || (len == 1 && (c < 0x20 || c == 0x7f)) || (len == 2 && c < 0xc2) || (len == 4 && c > 0xf4) || i + len > n)
            return ~size_t(0);
        for (size_t k = 1; k < len; k++)
            if ((static_cast<unsigned char>(s[i + k]) & 0xc0) != 0x80)
                return ~size_t(0);
        if (len == 3) {
            unsigned char d = static_cast<unsigned char>(s[i + 1]);
            if ((c == 0xe0 && d < 0xa0) || (c == 0xed && d > 0x9f))
                return ~size_t(0);
        } else if (len == 4) {
            unsigned char d = static_cast<unsigned char>(s[i + 1]);
            if ((c == 0xf0 && d < 0x90) || (c == 0xf4 && d > 0x8f))
                return ~size_t(0);
        }
        i += len;
        if (i <= max)
            keep = i;
    }
    return keep;
}

}
