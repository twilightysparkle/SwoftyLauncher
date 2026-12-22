#include "core/diagnostics/perf/vq_answer.hpp"

#include <atomic>
#include <cstdio>
#include <cstring>
#include <thread>
#include <vector>

namespace va = perf::vq::answer;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static va::QueryWorkingSetExFn query;

struct Region {
    uint8_t *at;
    size_t size;

    explicit Region(size_t pages) : size(pages * va::PAGE)
    {
        at = static_cast<uint8_t *>(VirtualAlloc(nullptr, size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE));
        if (at)
            std::memset(at, 1, size);
    }
    ~Region() { VirtualFree(at, 0, MEM_RELEASE); }

    bool protect(size_t page, size_t pages, DWORD to)
    {
        DWORD old = 0;
        return VirtualProtect(at + page * va::PAGE, pages * va::PAGE, to, &old);
    }
};

static va::Result why(const uint8_t *p, MEMORY_BASIC_INFORMATION &m) { return va::from_working_set(query, p, &m); }

static bool ask(const uint8_t *p, MEMORY_BASIC_INFORMATION &m) { return why(p, m) == va::Result::Answered; }

static bool within_truth(const uint8_t *p, const MEMORY_BASIC_INFORMATION &m)
{
    MEMORY_BASIC_INFORMATION real{};
    if (VirtualQuery(p, &real, sizeof real) != sizeof real)
        return false;
    return m.BaseAddress == real.BaseAddress && m.State == real.State && m.Protect == real.Protect &&
           m.RegionSize <= real.RegionSize;
}

struct Image {
    std::vector<uint8_t> bytes = std::vector<uint8_t>(va::BUILD_SIZE);

    Image()
    {
        uint32_t pe = 0x80, timestamp = va::BUILD_TIMESTAMP;
        std::memcpy(bytes.data() + 0x3c, &pe, sizeof pe);
        std::memcpy(bytes.data() + pe + 8, &timestamp, sizeof timestamp);
        std::memcpy(bytes.data() + va::CALL_AT, va::CALLER, sizeof va::CALLER);
        std::memcpy(bytes.data() + va::LONG_READ_AT, va::LONG_READER, sizeof va::LONG_READER);
    }
    uintptr_t ret() const { return reinterpret_cast<uintptr_t>(bytes.data()) + va::CALL_AT; }
    va::Result call(const void *p, size_t n = sizeof(MEMORY_BASIC_INFORMATION), uintptr_t from = 0) const
    {
        MEMORY_BASIC_INFORMATION m{};
        return va::answer_call(bytes.data(), bytes.size(), from ? from : ret(), query, p, &m, n);
    }
};

static void only_the_known_build_is_answered()
{
    Region r(32);
    Image known;
    expect(known.call(r.at) == va::Result::Answered, "the known build's helper is answered");
    expect(known.call(r.at, 8) == va::Result::Other, "another buffer size is not answered");
    expect(known.call(r.at, sizeof(MEMORY_BASIC_INFORMATION), known.ret() + 1) == va::Result::Other,
           "another call site is not answered");
    Image later;
    later.bytes[0x88] ^= 1;
    expect(later.call(r.at) == va::Result::Other, "another link timestamp is not answered");
    Image longer;
    longer.bytes[va::LONG_READ_AT + 0x12] ^= 1;
    expect(longer.call(r.at) == va::Result::Other, "another bound on the longest read is not answered");
    Image helper;
    helper.bytes[va::CALL_AT + 3] ^= 1;
    expect(helper.call(r.at) == va::Result::Other, "another helper is not answered");
    Image grown;
    grown.bytes.resize(va::BUILD_SIZE + va::PAGE);
    expect(grown.call(r.at) == va::Result::Other, "another image size is not answered");
}

static void pages_not_resident()
{
    MEMORY_BASIC_INFORMATION m{};
    auto *at = static_cast<uint8_t *>(VirtualAlloc(nullptr, 32 * va::PAGE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE));
    expect(why(at, m) == va::Result::NotResident, "committed pages never touched are not answered");
    at[0] = 1;
    expect(why(at, m) == va::Result::NotResident, "one resident page does not cover the longest read");
    at[va::PAGE] = 1;
    expect(ask(at, m) && m.RegionSize >= 2 * va::PAGE, "the two pages that cover it are enough");
    VirtualFree(at, 0, MEM_RELEASE);
}

static void the_counters_split_by_reason()
{
    va::Counters c;
    c.add(va::Result::Other, 100);
    c.add(va::Result::Answered, 5);
    c.add(va::Result::NotResident, 7);
    c.add(va::Result::TooShort, 11);
    va::Totals t = c.totals();
    expect(t.answered == 1 && t.not_resident == 1 && t.too_short == 1 && !t.protection && !t.failed && t.answered_ticks == 5 &&
               t.fallback_ticks == 18,
           "answers and fallbacks are counted by reason, other callers not at all");
}

static void plain_region()
{
    Region r(64);
    MEMORY_BASIC_INFORMATION m{};
    expect(ask(r.at + 5 * va::PAGE + 0x123, m) && within_truth(r.at + 5 * va::PAGE + 0x123, m) &&
               m.BaseAddress == r.at + 5 * va::PAGE && m.RegionSize == va::WINDOW_PAGES * va::PAGE,
           "a resident region answers the window from the address's page");
}

static void freed_between_two_calls()
{
    MEMORY_BASIC_INFORMATION m{};
    uint8_t *at = nullptr;
    {
        Region r(32);
        at = r.at;
        expect(ask(at, m), "answered while the region is there");
    }
    expect(!ask(at, m), "not answered once the region is released");
    Region d(32);
    expect(ask(d.at, m), "answered before the decommit");
    VirtualFree(d.at, d.size, MEM_DECOMMIT);
    expect(!ask(d.at, m), "not answered once the pages are decommitted");
}

static void protection_changed()
{
    Region r(32);
    MEMORY_BASIC_INFORMATION m{};
    expect(ask(r.at, m) && m.Protect == PAGE_READWRITE, "read-write before the change");
    r.protect(0, 32, PAGE_READONLY);
    expect(ask(r.at, m) ? m.Protect == PAGE_READONLY && within_truth(r.at, m) : true,
           "a change to read-only is never answered as read-write");
    r.protect(0, 32, PAGE_NOACCESS);
    expect(!ask(r.at, m), "no access is not answered");
    r.protect(0, 32, PAGE_READWRITE | PAGE_GUARD);
    expect(!ask(r.at, m), "a guard page is not answered");
    MEMORY_BASIC_INFORMATION real{};
    VirtualQuery(r.at, &real, sizeof real);
    expect(real.Protect & PAGE_GUARD, "asking leaves the guard page armed");
}

static void region_edges()
{
    static_assert(va::pages_needed(0) == 2 && va::pages_needed(3705) == 2 && va::pages_needed(3706) == 3);
    Region r(32);
    MEMORY_BASIC_INFORMATION m{};
    r.protect(20, 12, PAGE_READONLY);
    expect(ask(r.at + 18 * va::PAGE, m) && m.RegionSize == 2 * va::PAGE && within_truth(r.at + 18 * va::PAGE, m),
           "the answer stops at the region's edge");
    expect(why(r.at + 18 * va::PAGE + 0xfff, m) == va::Result::TooShort,
           "an address whose longest read needs a third page is left to VirtualQuery");
    expect(why(r.at + 19 * va::PAGE, m) == va::Result::TooShort, "so is the last page before the edge");
    r.protect(20, 1, PAGE_READWRITE | PAGE_GUARD);
    expect(!ask(r.at + 19 * va::PAGE, m), "the page before a guard page is left to VirtualQuery");
}

static void neighbouring_allocations()
{
    auto *space = static_cast<uint8_t *>(VirtualAlloc(nullptr, 32 * va::PAGE, MEM_RESERVE, PAGE_NOACCESS));
    VirtualFree(space, 0, MEM_RELEASE);
    auto *low = static_cast<uint8_t *>(VirtualAlloc(space, 16 * va::PAGE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE));
    auto *high =
        static_cast<uint8_t *>(VirtualAlloc(space + 16 * va::PAGE, 16 * va::PAGE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE));
    if (low && high) {
        std::memset(low, 1, 16 * va::PAGE);
        std::memset(high, 1, 16 * va::PAGE);
        MEMORY_BASIC_INFORMATION m{}, real{};
        bool readable = ask(low + 14 * va::PAGE, m);
        for (size_t at = 0; readable && at < m.RegionSize; at += va::PAGE)
            readable = VirtualQuery(low + 14 * va::PAGE + at, &real, sizeof real) == sizeof real && real.State == MEM_COMMIT &&
                       real.Protect == m.Protect;
        expect(readable, "an answer that runs into the next allocation names only readable pages");
    }
    if (low)
        VirtualFree(low, 0, MEM_RELEASE);
    if (high)
        VirtualFree(high, 0, MEM_RELEASE);
}

static void several_threads()
{
    Region stable(64), changing(64);
    std::atomic<bool> stop{false};
    std::atomic<int> wrong{0};
    stable.protect(32, 32, PAGE_NOACCESS);
    std::thread flip([&] {
        while (!stop) {
            changing.protect(0, 64, PAGE_READONLY);
            changing.protect(0, 64, PAGE_READWRITE);
        }
    });
    std::vector<std::thread> readers;
    for (int t = 0; t < 4; t++)
        readers.emplace_back([&] {
            for (int i = 0; i < 4000; i++) {
                size_t page = size_t(i) % 64;
                MEMORY_BASIC_INFORMATION m{};
                if (ask(stable.at + page * va::PAGE, m) &&
                    static_cast<uint8_t *>(m.BaseAddress) + m.RegionSize > stable.at + 32 * va::PAGE)
                    wrong++;
                if (ask(changing.at + page * va::PAGE, m) && m.Protect != PAGE_READONLY && m.Protect != PAGE_READWRITE)
                    wrong++;
            }
        });
    for (auto &t : readers)
        t.join();
    stop = true;
    flip.join();
    expect(!wrong, "four threads never get an answer past a stable edge");
}

int main()
{
    query = reinterpret_cast<va::QueryWorkingSetExFn>(
        reinterpret_cast<void *>(GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "K32QueryWorkingSetEx")));
    only_the_known_build_is_answered();
    pages_not_resident();
    the_counters_split_by_reason();
    neighbouring_allocations();
    plain_region();
    freed_between_two_calls();
    protection_changed();
    region_edges();
    several_threads();
    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
