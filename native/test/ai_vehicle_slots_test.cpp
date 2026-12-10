// Host-native unit test for the core's AI vehicle slot guard (native/src/core/guards/ai/ai_vehicle_slots_logic.hpp).
// Built and run by native/test/run_tests.sh ai_vehicle_slots.
//
// Builds a recordable registry (a vector of 0x688-byte entries whose first byte is the id) in host memory and runs the
// guard's decision for each AI vehicle index the way Sess_Build_AiSystem's loop reaches the register call: sil = idx,
// r9d = idx + 0x3d.

#include "core/guards/ai/ai_vehicle_slots_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <set>
#include <string>
#include <vector>

namespace avs = runtime::ai_vehicle_slots;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static bool read(uint64_t address, void *out, size_t n, void *)
{
    std::memcpy(out, reinterpret_cast<const void *>(address), n);
    return true;
}

static bool refuse(uint64_t, void *, size_t, void *) { return false; }

struct Registry {
    uint8_t header[0x30] = {};
    std::vector<uint8_t> entries;
    size_t count = 0;

    explicit Registry(const std::vector<uint8_t> &ids)
    {
        entries.assign((ids.size() + 400) * avs::ENTRY_STRIDE, 0);
        for (uint8_t id : ids)
            add(id);
    }

    void add(uint8_t id)
    {
        entries[count * avs::ENTRY_STRIDE] = id;
        count++;
        sync();
    }

    void sync()
    {
        uint64_t begin = reinterpret_cast<uint64_t>(entries.data());
        uint64_t end = begin + count * avs::ENTRY_STRIDE;
        std::memcpy(header + avs::ENTRIES_BEGIN_AT, &begin, 8);
        std::memcpy(header + avs::ENTRIES_END_AT, &end, 8);
    }

    uint64_t at() const { return reinterpret_cast<uint64_t>(header); }
};

static std::vector<uint8_t> stock_ids()
{
    std::vector<uint8_t> ids;
    for (uint32_t id = 0x00; id <= 0x8f; id++) {
        if (id >= 0x3d && id <= 0x5a)
            continue;
        if (id == 0x0e || id == 0x35 || id == 0x39 || id == 0x3b || id == 0x6b || id == 0x70 || id == 0x7c || id == 0x87 ||
            id == 0x8a)
            continue;
        ids.push_back(uint8_t(id));
    }
    ids.push_back(0x00);
    ids.push_back(0x00);
    return ids;
}

static avs::Fix run(Registry &r, uint32_t idx)
{
    avs::Fix f = avs::decide(r.at(), 0x1234500 | idx, 0xabcd0000 | ((idx + avs::STOCK_FIRST_ID) & 0xff), read, nullptr);
    r.add(f.outcome == avs::Outcome::renamed ? f.id : uint8_t(idx + avs::STOCK_FIRST_ID));
    return f;
}

int main()
{
    expect(std::string(avs::NAMES.text[0].data()) == "AIVehicle_30", "the first core name is AIVehicle_30");
    expect(std::string(avs::NAMES.text[9].data()) == "AIVehicle_39", "the tenth core name is AIVehicle_39");
    expect(std::string(avs::NAMES.text[70].data()) == "AIVehicle_100", "three digit names");
    expect(std::string(avs::NAMES.text[avs::SPARE_IDS - 1].data()) == "AIVehicle_140", "the last core name");
    expect(avs::MAX_SLOTS == 141, "141 AI vehicles fit");

    {
        Registry r(stock_ids());
        bool stock = true;
        for (uint32_t idx = 0; idx < 30; idx++)
            stock = stock && run(r, idx).outcome == avs::Outcome::stock;
        expect(stock, "AI vehicles 0 to 29 keep the game's names and ids");
        std::set<uint8_t> ids;
        bool ok = true;
        for (uint32_t idx = 30; idx < 64; idx++) {
            avs::Fix f = run(r, idx);
            ok = ok && f.outcome == avs::Outcome::renamed && f.registry_read && f.id == 0x90 + (idx - 30) &&
                 std::string(f.name) == "AIVehicle_" + std::to_string(idx);
            ids.insert(f.id);
        }
        expect(ok, "AI vehicles 30 to 63 get AIVehicle_<n> and ids 0x90 up");
        expect(ids.size() == 34, "no two AI vehicles share an id");
    }

    {
        std::vector<uint8_t> ids = stock_ids();
        ids.push_back(0x90);
        ids.push_back(0x92);
        Registry r(ids);
        expect(run(r, 30).id == 0x91, "an id another recordable holds is skipped");
        expect(run(r, 31).id == 0x93, "and the next one too");
    }

    {
        Registry r(stock_ids());
        avs::Fix f = avs::decide(r.at(), 30, 30 + avs::STOCK_FIRST_ID, refuse, nullptr);
        expect(f.outcome == avs::Outcome::renamed && !f.registry_read && f.id == 0x90,
               "an unreadable registry falls back to 0x90 + (idx - 30)");
        f = avs::decide(r.at(), 140, uint8_t(140 + avs::STOCK_FIRST_ID), refuse, nullptr);
        expect(f.outcome == avs::Outcome::renamed && f.id == 0xfe, "and reaches 0xfe at vehicle 140");
    }

    {
        Registry r(stock_ids());
        avs::Fix f = avs::decide(r.at(), 31, 0x41, read, nullptr);
        expect(f.outcome == avs::Outcome::mismatch, "an id that is not idx + 0x3d is left to the game");
        f = avs::decide(r.at(), 141, uint8_t(141 + avs::STOCK_FIRST_ID), read, nullptr);
        expect(f.outcome == avs::Outcome::full, "a vehicle past 140 is left to the game");
    }

    {
        std::vector<uint8_t> ids = stock_ids();
        for (uint32_t id = 0x90; id <= 0xfe; id++)
            ids.push_back(uint8_t(id));
        Registry r(ids);
        expect(run(r, 30).outcome == avs::Outcome::full, "no spare id left is left to the game");
    }

    {
        Registry r(stock_ids());
        uint64_t begin = 0x1000, end = 0x1000 + 3;
        std::memcpy(r.header + avs::ENTRIES_BEGIN_AT, &begin, 8);
        std::memcpy(r.header + avs::ENTRIES_END_AT, &end, 8);
        avs::Fix f = avs::decide(r.at(), 30, 30 + avs::STOCK_FIRST_ID, read, nullptr);
        expect(f.outcome == avs::Outcome::renamed && !f.registry_read && f.id == 0x90,
               "a registry whose span is not whole entries is not walked");
    }

    if (failed) {
        std::printf("%d failed\n", failed);
        return 1;
    }
    std::printf("all passed\n");
    return 0;
}
