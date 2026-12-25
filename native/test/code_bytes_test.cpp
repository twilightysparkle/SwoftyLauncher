// Host-native unit test for the crash report's game code section (native/src/core/diagnostics/crash/code_bytes_logic.hpp):
// the part of a function it shows, the exe file's headers and offsets, the direct call before a return address and the
// bytes that differ from the file. Built and run by native/test/run_tests.sh code_bytes.

#include "core/diagnostics/crash/code_bytes_logic.hpp"

#include <cstdio>
#include <vector>

namespace cb = crash::code_bytes;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

static bool is(cb::Span s, uint32_t from, uint32_t to) { return s.from == from && s.to == to; }

static void windows()
{
    CHECK(is(cb::window(0x1000, 0x1010, 0x1008, 512), 0x1000, 0x1010));
    CHECK(is(cb::window(0x1000, 0x1200, 0x11ff, 512), 0x1000, 0x1200));
    CHECK(is(cb::window(0x1000, 0x3000, 0x1000, 512), 0x1000, 0x1200));
    CHECK(is(cb::window(0x1000, 0x3000, 0x2000, 512), 0x1e80, 0x2080));
    CHECK(is(cb::window(0x1000, 0x3000, 0x2fff, 512), 0x2e00, 0x3000));
    for (uint32_t at = 0x1000; at < 0x3000; at++) {
        cb::Span s = cb::window(0x1000, 0x3000, at, 512);
        CHECK(s.size() == 512 && s.from >= 0x1000 && s.to <= 0x3000 && s.from <= at && at < s.to);
    }
}

template <class T> static void put(std::vector<uint8_t> &b, size_t o, T v) { memcpy(b.data() + o, &v, sizeof v); }

static std::vector<uint8_t> exe(uint16_t count)
{
    std::vector<uint8_t> b(4096);
    size_t pe = 0x80, table = pe + 24 + 240;
    put<uint16_t>(b, 0, 0x5a4d);
    put<uint32_t>(b, 60, uint32_t(pe));
    put<uint32_t>(b, pe, 0x4550);
    put<uint16_t>(b, pe + 6, count);
    put<uint32_t>(b, pe + 8, 1794312636);
    put<uint16_t>(b, pe + 20, 240);
    put<uint16_t>(b, pe + 24, 0x20b);
    put<uint64_t>(b, pe + 48, 0x140000000);
    put<uint32_t>(b, pe + 80, 0x9000);
    for (uint16_t i = 0; i < count && table + i * 40 + 40 <= b.size(); i++) {
        put<uint32_t>(b, table + i * 40 + 8, 0x1800);
        put<uint32_t>(b, table + i * 40 + 12, 0x1000 + i * 0x4000);
        put<uint32_t>(b, table + i * 40 + 16, i ? 0x1000 : 0x2000);
        put<uint32_t>(b, table + i * 40 + 20, 0x400 + i * 0x2000);
    }
    return b;
}

static void headers()
{
    cb::Image image;
    auto b = exe(2);
    CHECK(cb::parse(b.data(), b.size(), image));
    CHECK(image.stamp == 1794312636 && image.base == 0x140000000 && image.size == 0x9000 && image.nsections == 2);
    uint64_t o = 0;
    CHECK(cb::file_offset(image, 0x1000, 16, o) && o == 0x400);
    CHECK(cb::file_offset(image, 0x27f0, 16, o) && o == 0x1bf0);
    CHECK(!cb::file_offset(image, 0x27f8, 16, o));
    CHECK(!cb::file_offset(image, 0x2800, 1, o));
    CHECK(cb::file_offset(image, 0x5ff0, 16, o) && o == 0x33f0);
    CHECK(!cb::file_offset(image, 0x6000, 1, o));
    CHECK(!cb::file_offset(image, 0x10, 1, o));
    for (size_t n = 0; n < 0x80 + 24 + 240 + 80; n++)
        CHECK(!cb::parse(b.data(), n, image));
    auto many = exe(65);
    CHECK(!cb::parse(many.data(), many.size(), image));
    auto far = exe(2);
    put<uint32_t>(far, 60, 0xfffffff0);
    CHECK(!cb::parse(far.data(), far.size(), image));
    auto text = exe(2);
    text[0] = 'P';
    CHECK(!cb::parse(text.data(), text.size(), image));
}

static void calls()
{
    const uint8_t call[5] = {0xe8, 0xe0, 0xfd, 0xe5, 0xff}, other[5] = {0x48, 0x8b, 0xc1, 0xff, 0xd0};
    CHECK(cb::direct_call(call, 0x143b5c240) == 0x1439bc020);
    CHECK(cb::direct_call(other, 0x143b5c240) == 0);
    const uint64_t begin = 0x143b5b950, end = 0x143b5c559, ret = 0x143b5c240;
    CHECK(cb::returned_from(ret, 0x143b5c256, begin, end));
    CHECK(cb::returned_from(ret, ret, begin, end));
    CHECK(cb::returned_from(ret, ret + 64, begin, end));
    CHECK(!cb::returned_from(ret, ret + 65, begin, end));
    CHECK(!cb::returned_from(ret, ret - 1, begin, end));
    CHECK(!cb::returned_from(begin, begin, begin, end));
    CHECK(!cb::returned_from(0, 0x143b5c256, begin, end));
}

static void differences()
{
    std::vector<uint8_t> file(100), memory(100);
    for (size_t i = 0; i < file.size(); i++)
        file[i] = memory[i] = uint8_t(i);
    cb::Difference same;
    same.add(0x1000, memory.data(), file.data(), 100);
    CHECK(same.checked == 100 && same.bytes == 0 && same.nrows == 0);
    memory[17] = memory[18] = memory[99] = 0xcc;
    cb::Difference d;
    d.add(0x1000, memory.data(), file.data(), 100);
    CHECK(d.checked == 100 && d.bytes == 3 && d.first == 0x1011 && d.nrows == 2);
    CHECK(d.rows[0].rva == 0x1010 && d.rows[0].n == 16 && d.rows[0].memory[1] == 0xcc && d.rows[0].file[1] == 17);
    CHECK(d.rows[1].rva == 0x1060 && d.rows[1].n == 4 && d.rows[1].memory[3] == 0xcc && d.rows[1].file[3] == 99);
    std::vector<uint8_t> all(200, 0xcc), none(200);
    cb::Difference full;
    full.add(0x1000, all.data(), none.data(), 200);
    full.add(0x10c8, all.data(), none.data(), 200);
    CHECK(full.checked == 400 && full.bytes == 400 && full.first == 0x1000 && full.nrows == cb::ROWS);
}

int main()
{
    windows();
    headers();
    calls();
    differences();
    if (g_fail) {
        std::printf("%d check(s) failed\n", g_fail);
        return 1;
    }
    std::printf("code_bytes: all checks passed\n");
    return 0;
}
