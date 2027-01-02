// Host-native unit test for the core's decal set guard (native/src/core/guards/session/decal_set_logic.hpp).
// Built and run by native/test/run_tests.sh decal_set.

#include "core/guards/session/decal_set_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>
#include <set>

namespace ds = runtime::decal_set;

static int failures;

static void expect(bool ok, const char *what)
{
    if (!ok) {
        std::printf("FAIL %s\n", what);
        failures++;
    }
}

struct Memory {
    std::map<uint64_t, uint64_t> words;

    template <class T> bool operator()(uint64_t at, T &to)
    {
        auto it = words.find(at);
        if (it == words.end())
            return false;
        std::memcpy(&to, &it->second, sizeof to);
        return true;
    }
};

struct Catalogue {
    std::set<uint32_t> held;
    bool callable = true;
    int asked = 0;
    ds::Query last;

    bool operator()(uint64_t, const ds::Query &query, uint64_t &record)
    {
        if (!callable)
            return false;
        asked++;
        last = query;
        record = held.count(query.key) ? 0x9000 : 0;
        return true;
    }
};

constexpr uint64_t SERVICE = 0x1000, DECALS = 0x2000, TABLE = 0x3000, PROVIDER = 0x4000, NODE = 0x5000, PREFIX = 0x6000;

static Memory memory(uint32_t key)
{
    Memory m;
    m.words[SERVICE + ds::SERVICE_DECALS] = DECALS;
    m.words[DECALS + ds::DECALS_CATALOGUE] = TABLE;
    m.words[TABLE + ds::CATALOGUE_PROVIDERS + 9 * ds::PROVIDER_STRIDE] = PROVIDER;
    m.words[NODE + ds::NODE_PREFIX] = PREFIX;
    m.words[NODE + ds::NODE_KEY] = key;
    return m;
}

int main()
{
    constexpr uint32_t HELD = 723u << 16 | 9, GONE = 785u << 16 | 9, NONE = 0xffffu << 16 | 9;
    Catalogue catalogue;
    catalogue.held = {HELD};

    Memory m = memory(HELD);
    ds::Check out = ds::check(m, catalogue, SERVICE, NODE);
    expect(!out.missing && out.set == 723, "a set the catalogue holds is left to the game");

    m = memory(GONE);
    out = ds::check(m, catalogue, SERVICE, NODE);
    expect(out.missing && out.set == 785, "a set the catalogue does not hold is missing");
    expect(catalogue.last.prefix == PREFIX && catalogue.last.key == GONE, "the lookup gets the node's own key");

    catalogue.asked = 0;
    m = memory(NONE);
    expect(!ds::check(m, catalogue, SERVICE, NODE).missing && !catalogue.asked, "a decal with no set is the game's");

    for (uint64_t at : {SERVICE + ds::SERVICE_DECALS, DECALS + ds::DECALS_CATALOGUE,
                        TABLE + ds::CATALOGUE_PROVIDERS + 9 * ds::PROVIDER_STRIDE, NODE + ds::NODE_PREFIX, NODE + ds::NODE_KEY}) {
        m = memory(GONE);
        m.words.erase(at);
        expect(!ds::check(m, catalogue, SERVICE, NODE).missing, "an unread word leaves the decal to the game");
    }

    catalogue.callable = false;
    m = memory(GONE);
    expect(!ds::check(m, catalogue, SERVICE, NODE).missing, "a lookup that cannot be made leaves the decal to the game");

    const uint8_t je[2] = {0x74, 0x4e}, back[2] = {0x74, 0xca}, other[2] = {0x75, 0x4e};
    expect(ds::je_target(0x14142a191, je) == 0x14142a1e1, "the je's target");
    expect(ds::je_target(0x14142a1a4, back) == 0x14142a170, "a backward je's target");
    expect(!ds::je_target(0x14142a191, other), "another instruction has no target");

    if (failures)
        return 1;
    std::printf("decal set guard: ok\n");
    return 0;
}
