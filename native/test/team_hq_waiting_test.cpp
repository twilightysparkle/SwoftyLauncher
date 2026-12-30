// Host-native unit test for what an idle front end car waits on (native/src/core/diagnostics/team_hq_waiting_logic.hpp):
// the fields, the group name and its id, the loaded lists, the pending loads, bad pointers, a name with no end, over
// size lists and the memory line. Built and run by native/test/run_tests.sh team_hq_waiting.

#include "core/diagnostics/team_hq_waiting_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>
#include <string>
#include <vector>

namespace th = runtime::team_hq;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

struct Mem {
    std::map<uint64_t, std::vector<uint8_t>> regions;

    void map(uint64_t a, size_t n) { regions[a] = std::vector<uint8_t>(n); }

    uint8_t *at(uint64_t a, size_t n)
    {
        auto it = regions.upper_bound(a);
        if (it == regions.begin())
            return nullptr;
        --it;
        if (a < it->first || a + n > it->first + it->second.size())
            return nullptr;
        return it->second.data() + (a - it->first);
    }

    template <class T> void put(uint64_t a, T v)
    {
        uint8_t *p = at(a, sizeof v);
        CHECK(p);
        if (p)
            std::memcpy(p, &v, sizeof v);
    }

    void text(uint64_t a, const std::string &s)
    {
        map(a, s.size() + 1);
        std::memcpy(at(a, s.size()), s.data(), s.size());
    }

    bool operator()(uint64_t a, void *out, size_t n)
    {
        uint8_t *p = at(a, n);
        if (p)
            std::memcpy(out, p, n);
        return p != nullptr;
    }
};

constexpr uint64_t kCar = 0x100000, kWait = 0x200000, kOwner = 0x300000, kAssets = 0x400000, kList = 0x500000,
                   kOtherList = 0x510000, kVector = 0x600000, kRecord = 0x700000, kName = 0x800000, kSlots = 0x900000,
                   kDescription = 0xa00000;
constexpr const char *kGroup = "Vehicles\\Car_A.assetgroup";

static uint64_t id_of(const std::string &name)
{
    Mem m;
    m.text(kName, name);
    char out[th::kName];
    uint64_t id = 0;
    CHECK(th::read_name(m, kName, out, id) == th::Name::whole);
    return id;
}

static Mem waiting_car()
{
    Mem m;
    m.map(kCar, 0x7000);
    m.map(kWait, 0x100);
    m.map(kOwner, 0x200);
    m.map(kAssets, 0x40);
    m.map(kList, 0x40);
    m.map(kOtherList, 0x40);
    m.map(kVector, 8);
    m.map(kRecord, 8);
    m.map(kDescription, 0x5d00);
    m.text(kName, kGroup);
    m.put<uint64_t>(kCar + th::kCarAsk, 0x55);
    m.put<uint8_t>(kCar + th::kCarAsked, 1);
    m.put<uint64_t>(kCar + th::kCarRequest, 0);
    m.put<uint64_t>(kCar + th::kCarDescription + th::kGroupName, kName);
    m.put<uint64_t>(kCar + th::kCarWait, kWait);
    m.put<uint64_t>(kWait + 8, kOwner);
    m.put<uint64_t>(kOwner + 0x1c0, kAssets);
    m.put<uint64_t>(kAssets + 8, kList);
    m.put<uint64_t>(kAssets + 0x10, kOtherList);
    m.put<uint64_t>(kList + 8, kVector);
    m.put<uint64_t>(kList + 0x10, kVector + 8);
    m.put<uint64_t>(kOtherList + 8, kVector);
    m.put<uint64_t>(kOtherList + 0x10, kVector);
    m.put<uint8_t>(kOtherList + 0x20, 2);
    m.put<uint64_t>(kVector, kRecord);
    m.put<uint64_t>(kRecord, id_of("vehicles/car_a.assetgroup"));
    // Four slots, the control bytes after them: another car's, an empty one and this car's.
    m.map(kSlots, 4 * th::kPendingStride + 4);
    m.put<uint64_t>(kWait + th::kPendingSlots, kSlots);
    m.put<uint64_t>(kWait + th::kPendingControl, kSlots + 4 * th::kPendingStride);
    m.put<uint64_t>(kSlots, 0x1234);
    m.put<uint64_t>(kSlots + 2 * th::kPendingStride, kCar);
    m.put<uint64_t>(kSlots + 2 * th::kPendingStride + 0x10, kDescription);
    m.put<uint8_t>(kSlots + 4 * th::kPendingStride, 0x81);
    m.put<uint8_t>(kSlots + 4 * th::kPendingStride + 2, 0x81);
    m.put<uint64_t>(kDescription + th::kGroupName, kName);
    return m;
}

static std::string report(Mem &m, bool available = true)
{
    th::Cars cars;
    cars.got = 1;
    cars.car[0].lookup = th::Lookup::found;
    cars.car[0].object_read = true;
    cars.car[0].object = kCar;
    cars.car[0].wanted = 2;
    static th::Waiting w;
    char out[8192] = {};
    th::waiting_report(m, cars, available, w, out, sizeof out);
    return out;
}

static bool has(const std::string &s, const char *part) { return s.find(part) != std::string::npos; }

int main()
{
    {
        Mem m = waiting_car();
        const std::string r = report(m);
        CHECK(has(r, "+0x6940 0x55, +0x6a2c 1, +0x6a30 0x0\n"));
        CHECK(has(r, "asset group [car+0xa0+0x5c58]: Vehicles\\Car_A.assetgroup\n"));
        CHECK(has(r, "in the loaded list [assets+8]: yes, in [assets+0x10]: no (its state 2)"));
        CHECK(has(r, ": 2, 2 shown\n        slot 2 (this car): key 0x100000"));
        CHECK(has(r, "slot 0: key 0x1234"));
        CHECK(has(report(m, false), "not available on this build"));
        CHECK(!has(report(m, false), "+0x6940"));
    }
    {
        Mem m = waiting_car();
        m.put<uint64_t>(kRecord, 1);
        m.put<uint64_t>(kCar + th::kCarAsk, 0);
        const std::string r = report(m);
        CHECK(has(r, "[assets+8]: no,"));
        CHECK(has(r, "the car asks for nothing while this is 0"));
    }
    {
        Mem m = waiting_car();
        m.put<uint64_t>(kCar + th::kCarDescription + th::kGroupName, 0xdead0000);
        m.put<uint64_t>(kCar + th::kCarWait, 0xdead0000);
        std::string r = report(m);
        CHECK(has(r, "[car+0xa0+0x5c58]: not readable"));
        CHECK(has(r, "pending loads [car+0x68] 0xdead0000: not readable"));
        m.regions.erase(kCar);
        r = report(m);
        CHECK(has(r, "+0x6a30 not readable"));
    }
    {
        Mem m = waiting_car();
        m.text(kName, std::string(th::kName + 40, 'a') + "\x01");
        CHECK(has(report(m), "(no end in 256 characters)"));
        // A name that runs into unreadable memory.
        m.regions[kName] = std::vector<uint8_t>(12, 'b');
        CHECK(has(report(m), "bbbbbbbbbbbb (not readable past here)"));
    }
    {
        Mem m = waiting_car();
        m.put<uint64_t>(kList + 0x10, kVector + 8 * (th::kMaxList + 1));
        m.put<uint64_t>(kWait + th::kPendingControl, kSlots + th::kPendingStride * (th::kMaxPending + 1));
        const std::string r = report(m);
        CHECK(has(r, "[assets+8]: not readable"));
        CHECK(has(r, "0x200000: not readable"));
    }
    {
        th::MemoryNow now{true,          1000ull << 20, 40ull << 20, 32000ull << 20, 3000ull << 20, true,
                          6000ull << 20, 3200ull << 20, 12};
        char out[512] = {};
        th::memory_text(now, out, sizeof out);
        CHECK(has(out, "commit 960 of 1000 MiB, free RAM 3000 of 32000 MiB, video memory 6000 MiB used of a 3200 MiB budget"));
        CHECK(has(out, "(sampled 12 s before). Memory is nearly full"));
        now.commit_free = 100ull << 20;
        th::memory_text(now, out, sizeof out);
        CHECK(!has(out, "nearly full"));
    }
    std::printf(g_fail ? "%d check(s) failed\n" : "all checks passed\n", g_fail);
    return g_fail ? 1 : 0;
}
