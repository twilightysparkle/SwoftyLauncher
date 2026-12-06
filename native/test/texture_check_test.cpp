// Host unit test for the overlay texture readback check (native/src/core/hud/overlay/texture_check.hpp): which rows a
// texture is checked on, and how a readback of those rows is judged against the source pixels.

#include "core/hud/overlay/texture_check.hpp"

#include <cstdio>
#include <vector>

using namespace hud::overlay::texcheck;

static int failures;

#define CHECK(cond, msg)                                                                                                         \
    do {                                                                                                                         \
        if (cond) {                                                                                                              \
            printf("ok  : %s\n", msg);                                                                                           \
        } else {                                                                                                                 \
            printf("FAIL: %s\n", msg);                                                                                           \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

static std::vector<uint8_t> readback(const std::vector<uint8_t> &src, unsigned w, unsigned bpp, const Band &b, unsigned pitch)
{
    std::vector<uint8_t> out(size_t(pitch) * b.rows, 0xCD);
    for (unsigned r = 0; r < b.rows; r++)
        memcpy(&out[size_t(r) * pitch], &src[size_t(b.y + r) * w * bpp], size_t(w) * bpp);
    return out;
}

int main()
{
    CHECK(aligned_pitch(1, 1) == 256 && aligned_pitch(256, 1) == 256 && aligned_pitch(257, 1) == 512, "pitch aligns up to 256");
    CHECK(aligned_pitch(64, 4) == 256 && aligned_pitch(65, 4) == 512, "rgba pitch aligns up to 256");

    std::vector<uint8_t> blank(16 * 16 * 4, 0);
    CHECK(pick_band(blank.data(), 16, 16, 4).rows == 0, "an all-zero source has nothing to check");
    CHECK(pick_band(nullptr, 16, 16, 4).rows == 0 && pick_band(blank.data(), 0, 16, 4).rows == 0, "empty input has no band");

    std::vector<uint8_t> img(16 * 16 * 4, 0);
    for (unsigned y = 9; y < 12; y++)
        for (unsigned x = 0; x < 16 * 4; x++)
            img[size_t(y) * 16 * 4 + x] = 200;
    Band b = pick_band(img.data(), 16, 16, 4);
    CHECK(b.rows == BAND_ROWS && b.y >= 8 && b.y <= 9, "the band covers the rows with content");

    std::vector<uint8_t> top(16 * 16, 0);
    top[0] = 255;
    Band t = pick_band(top.data(), 16, 16, 1);
    CHECK(t.y == 0 && t.rows == BAND_ROWS, "a grey texture with content in row 0 is checked from row 0");

    std::vector<uint8_t> low(16 * 16, 0);
    low[size_t(15) * 16 + 3] = 7;
    Band lo = pick_band(low.data(), 16, 16, 1);
    CHECK(lo.y + lo.rows == 16 && lo.y <= 15, "a texture with content in the last row is checked up to the last row");

    std::vector<uint8_t> tiny(2 * 2 * 4, 9);
    Band tb = pick_band(tiny.data(), 2, 2, 4);
    CHECK(tb.y == 0 && tb.rows == 2, "a texture shorter than the band is checked whole");

    unsigned pitch = aligned_pitch(16, 4);
    std::vector<uint8_t> good = readback(img, 16, 4, b, pitch);
    CHECK(compare_band(img.data(), 16, 4, b, good.data(), pitch) == Verdict::match,
          "a faithful readback matches, padding ignored");

    std::vector<uint8_t> zero(good.size(), 0);
    CHECK(compare_band(img.data(), 16, 4, b, zero.data(), pitch) == Verdict::zero, "a zero readback is reported as zero");

    std::vector<uint8_t> bad = good;
    bad[size_t(1) * pitch + 5] ^= 0x40;
    CHECK(compare_band(img.data(), 16, 4, b, bad.data(), pitch) == Verdict::differs, "one wrong byte is reported as differing");

    std::vector<uint8_t> half = good;
    for (size_t i = 0; i < size_t(16) * 4; i++)
        half[size_t(2) * pitch + i] = 0;
    CHECK(compare_band(img.data(), 16, 4, b, half.data(), pitch) == Verdict::differs,
          "a readback with one row zero is not a match");

    printf("%d failure(s)\n", failures);
    return failures ? 1 : 0;
}
