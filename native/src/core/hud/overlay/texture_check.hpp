#pragma once
#include <cstdint>
#include <cstring>
#include <vector>

namespace hud::overlay::texcheck {

constexpr unsigned BAND_ROWS = 4;
constexpr unsigned PITCH_ALIGN = 256;

struct Band {
    unsigned y = 0, rows = 0;
};

enum class Verdict { match, zero, differs };

inline unsigned aligned_pitch(unsigned width, unsigned bpp)
{
    unsigned row = width * bpp;
    return (row + PITCH_ALIGN - 1) / PITCH_ALIGN * PITCH_ALIGN;
}

inline Band pick_band(const uint8_t *px, unsigned w, unsigned h, unsigned bpp)
{
    if (!px || !w || !h || !bpp)
        return {};
    std::vector<uint64_t> sums(h, 0);
    for (unsigned y = 0; y < h; y++) {
        const uint8_t *row = px + size_t(y) * w * bpp;
        uint64_t s = 0;
        for (size_t i = 0; i < size_t(w) * bpp; i++)
            s += row[i];
        sums[y] = s;
    }
    unsigned rows = h < BAND_ROWS ? h : BAND_ROWS;
    uint64_t window = 0, best = 0;
    unsigned at = 0;
    for (unsigned y = 0; y < h; y++) {
        window += sums[y];
        if (y >= rows)
            window -= sums[y - rows];
        if (y + 1 >= rows && window > best) {
            best = window;
            at = y + 1 - rows;
        }
    }
    if (!best)
        return {};
    return {at, rows};
}

inline Verdict compare_band(const uint8_t *src, unsigned w, unsigned bpp, const Band &band, const uint8_t *read, unsigned pitch)
{
    size_t row_bytes = size_t(w) * bpp;
    bool same = true, zero = true;
    for (unsigned r = 0; r < band.rows; r++) {
        const uint8_t *want = src + size_t(band.y + r) * row_bytes;
        const uint8_t *got = read + size_t(r) * pitch;
        if (memcmp(want, got, row_bytes) != 0)
            same = false;
        for (size_t i = 0; i < row_bytes && zero; i++)
            if (got[i])
                zero = false;
    }
    if (same)
        return Verdict::match;
    return zero ? Verdict::zero : Verdict::differs;
}

inline const char *verdict_name(Verdict v)
{
    switch (v) {
    case Verdict::match:
        return "its source pixels";
    case Verdict::zero:
        return "all zero";
    default:
        return "pixels that differ from its source";
    }
}

}
