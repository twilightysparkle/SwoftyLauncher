// Host-native unit test for the small allocation pool reading (native/src/core/diagnostics/small_pool_logic.hpp): the values
// two player logs hold, the layout checks, the reads that fail, and the log line.
// Built and run by native/test/run_tests.sh small_pool.

#include "core/diagnostics/small_pool_logic.hpp"

#include <cstdio>
#include <cstring>

namespace sp = runtime::small_pool;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

namespace {

alignas(8) uint8_t pool[0x100];
uint64_t fail_at;

bool read(uint64_t at, void *out, size_t n)
{
    if (at == fail_at)
        return false;
    std::memcpy(out, reinterpret_cast<const void *>(uintptr_t(at)), n);
    return true;
}

uint64_t address() { return uint64_t(reinterpret_cast<uintptr_t>(pool)); }

constexpr uint64_t MiB = 0x100000;
constexpr uint64_t FAKE_BASE = 0x7000000;
uint8_t headers[2][sp::kSegment / sp::kPage * sp::kHeader];
uint64_t unreadable;

bool read_headers(uint64_t at, void *out, size_t n)
{
    uint64_t offset = at - FAKE_BASE, segment = offset / sp::kSegment, inside = offset % sp::kSegment;
    if (at == unreadable || segment > 1 || inside + n > sizeof headers[0])
        return false;
    std::memcpy(out, headers[segment] + inside, n);
    return true;
}

void page(uint32_t segment, uint32_t index, uint16_t block)
{
    std::memcpy(headers[segment] + index * sp::kHeader + 0x8, &block, 2);
}

sp::Reading reading(uint64_t base, uint64_t capacity, uint64_t committed)
{
    std::memcpy(pool + 0xc8, &base, 8);
    std::memcpy(pool + 0xd0, &capacity, 8);
    std::memcpy(pool + 0xd8, &committed, 8);
    return sp::capture(read, address());
}

}

int main()
{
    char text[192];

    sp::Reading full = reading(0x6800000, 0x40000000, 0x40000000);
    CHECK(full.verdict == sp::Verdict::ok);
    sp::line(full, "the first exhaustion", text, sizeof text);
    CHECK(!std::strcmp(text, "GLOBAL_SMALL_ALLOCS pool: 1024 of 1024 MiB committed at the first exhaustion"));

    sp::Reading fresh = reading(0x7000000, 0x40000000, 0x23a00000);
    CHECK(fresh.verdict == sp::Verdict::ok);
    sp::line(fresh, "StateLoadSession", text, sizeof text);
    CHECK(!std::strcmp(text, "GLOBAL_SMALL_ALLOCS pool: 570 of 1024 MiB committed at StateLoadSession"));

    sp::Reading other = reading(0xc2c80000c2c80000, 0x4000000040000000, 0x4000000040000000);
    CHECK(other.verdict == sp::Verdict::shape);
    sp::line(other, "x", text, sizeof text);
    CHECK(std::strstr(text, "do not look like the pool"));

    CHECK(reading(0, 0x40000000, 0).verdict == sp::Verdict::shape);
    CHECK(reading(0x7000000, 0, 0).verdict == sp::Verdict::shape);
    CHECK(reading(0x7000000, 0x40000000, 0x40000001).verdict == sp::Verdict::shape);

    fail_at = address() + 0xd8;
    CHECK(reading(0x7000000, 0x40000000, 0x23a00000).verdict == sp::Verdict::unread);
    fail_at = 0;
    CHECK(sp::capture(read, 0).verdict == sp::Verdict::unread);

    CHECK(sp::class_of(8) == 0 && sp::class_of(0x38) == 6 && sp::class_of(0x40) == 7 && sp::class_of(0x48) == 8);
    CHECK(sp::class_of(0x80) == 15 && sp::class_of(0x90) == 16 && sp::class_of(0x300) == 35);
    CHECK(sp::class_of(0) == sp::kClasses && sp::class_of(0x88) == sp::kClasses && sp::class_of(0x308) == sp::kClasses);
    for (uint32_t i = 1; i < 512; i++)
        page(0, i, i <= 128 ? 0x38 : 0x300);
    for (uint32_t i = 1; i <= 64; i++)
        page(1, i, 0x38);
    page(1, 200, 0x40);
    sp::Reading pages = reading(FAKE_BASE, 0x40000000, 10 * MiB);
    sp::Census c = sp::census(read_headers, pages);
    CHECK(c.verdict == sp::Verdict::ok);
    CHECK(c.block[6] == 0x38 && c.pages[6] == 192);
    CHECK(c.block[35] == 0x300 && c.pages[35] == 383);
    CHECK(c.unused == 63 && !c.pages[7]);
    sp::census_line(c, "x", text, sizeof text);
    CHECK(!std::strcmp(text, "GLOBAL_SMALL_ALLOCS pages by block size at x: never used 0 MiB, 768 bytes 5 MiB, 56 bytes 3 MiB"));

    char tight[60];
    sp::census_line(c, "x", tight, sizeof tight);
    CHECK(std::strlen(tight) == sizeof tight - 1);

    unreadable = FAKE_BASE + sp::kSegment;
    CHECK(sp::census(read_headers, pages).verdict == sp::Verdict::unread);
    unreadable = 0;
    page(1, 2, 0x48 + 4);
    CHECK(sp::census(read_headers, pages).verdict == sp::Verdict::shape);
    page(1, 2, 0x340);
    CHECK(sp::census(read_headers, pages).verdict == sp::Verdict::shape);
    CHECK(sp::census(read_headers, reading(FAKE_BASE + 0x100000, 0x40000000, MiB)).verdict == sp::Verdict::shape);
    CHECK(sp::census(read_headers, full).verdict == sp::Verdict::unread);
    CHECK(sp::census(read_headers, other).verdict == sp::Verdict::unread);

    if (g_fail)
        return 1;
    std::printf("small_pool: ok\n");
    return 0;
}
