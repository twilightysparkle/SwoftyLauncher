// Host-native unit test for the core's camera target key guard (native/src/core/guards/session/camera_target_key_logic.hpp).
// Built and run by native/test/run_tests.sh camera_target_key.
//
// find_entry follows the four camera event handlers' table walk (Steam 26566308 0x144550cf0 from 0x144550d40): load an
// entry's key, read key + 8 for the entity, take the entity's GUID at +0x88 or the default GUID when the entity is
// null, compare with the event's GUID. A key of 0 stands for the fault (reading 0x8) when the guard is off.

#include "core/guards/session/camera_target_key_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <map>
#include <vector>

namespace ctk = runtime::camera_target_key;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

struct Guid {
    uint64_t lo, hi;
    bool operator==(const Guid &o) const { return lo == o.lo && hi == o.hi; }
};

struct Entry {
    uint64_t vehicle;
    uint64_t key;
};

struct World {
    uint64_t zero_block = 0xdead0000;
    std::map<uint64_t, uint64_t> entity_of_key;
    std::map<uint64_t, Guid> guid_of_entity;
    Guid default_guid{0, 0};
    bool faulted = false;

    uint64_t read_entity(uint64_t key)
    {
        if (key == zero_block)
            return 0;
        if (key == 0) {
            faulted = true;
            return 0;
        }
        auto it = entity_of_key.find(key);
        return it == entity_of_key.end() ? 0 : it->second;
    }

    int find_entry(const std::vector<Entry> &table, Guid want, bool guarded)
    {
        for (size_t i = 0; i < table.size(); i++) {
            uint64_t key = guarded ? ctk::key_to_read(table[i].key, zero_block) : table[i].key;
            uint64_t entity = read_entity(key);
            if (faulted)
                return -2;
            Guid g = entity ? guid_of_entity[entity] : default_guid;
            if (g == want)
                return int(i);
        }
        return -1;
    }
};

int main()
{
    expect(ctk::unbound(0), "a null key is unbound");
    expect(!ctk::unbound(0x1000), "a bound key is not");
    expect(ctk::key_to_read(0, 0x5000) == 0x5000, "an unbound key reads the zero block");
    expect(ctk::key_to_read(0x1000, 0x5000) == 0x1000, "a bound key is passed through");

    World w;
    w.entity_of_key = {{0x100, 0x1100}, {0x200, 0x1200}};
    w.guid_of_entity = {{0x1100, {1, 1}}, {0x1200, {2, 2}}};

    std::vector<Entry> all_null(9, Entry{0x7000, 0});
    expect(w.find_entry(all_null, {5, 5}, false) == -2 && w.faulted, "the unguarded walk of a table of null keys faults");
    w.faulted = false;
    expect(w.find_entry(all_null, {5, 5}, true) == -1 && !w.faulted,
           "the guarded walk of a table of null keys finds nothing and does not fault");

    std::vector<Entry> mixed = {{0x7000, 0}, {0x7001, 0x100}, {0x7002, 0}, {0x7003, 0x200}};
    expect(w.find_entry(mixed, {2, 2}, true) == 3 && !w.faulted, "a bound entry after null keys is still found");
    expect(w.find_entry(mixed, {1, 1}, true) == 1, "the first bound entry is found");
    expect(w.find_entry(mixed, {9, 9}, true) == -1, "an unknown GUID finds nothing");

    std::vector<Entry> bound = {{0x7001, 0x100}, {0x7003, 0x200}};
    expect(w.find_entry(bound, {2, 2}, true) == w.find_entry(bound, {2, 2}, false),
           "a fully bound table walks as the game's code does");

    expect(w.find_entry({}, {1, 1}, true) == -1, "an empty table finds nothing");
    return failed ? 1 : 0;
}
