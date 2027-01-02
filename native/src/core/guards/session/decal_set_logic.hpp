#pragma once

#include <cstdint>

namespace runtime::decal_set {

constexpr uint64_t SERVICE_VEHICLE = 0x10;
constexpr uint64_t SERVICE_DECALS = 0x98;
constexpr uint64_t DECALS_CATALOGUE = 0x250;
constexpr uint64_t CATALOGUE_PROVIDERS = 0x38;
constexpr uint64_t PROVIDER_STRIDE = 0x10;
constexpr uint64_t NODE_PREFIX = 0x8;
constexpr uint64_t NODE_KEY = 0x10;
constexpr uint16_t NO_SET = 0xffff;
constexpr uint8_t SHORT_JE = 0x74;

// The key object the game hands a provider's lookup: a decal node's own from +0x8.
struct Query {
    uint64_t prefix = 0;
    uint32_t key = 0;
    uint32_t pad = 0;
};

struct Check {
    bool missing = false;
    uint16_t set = NO_SET;
};

// Missing only when the game's own lookup was asked and gave no record. Anything not read leaves the decal to the game.
template <class Read, class Find> Check check(Read &read, Find &find, uint64_t service, uint64_t node)
{
    Check out;
    Query query;
    uint64_t decals = 0, catalogue = 0, provider = 0;
    if (!read(node + NODE_KEY, query.key))
        return out;
    out.set = uint16_t(query.key >> 16);
    if (out.set == NO_SET || !read(node + NODE_PREFIX, query.prefix) || !query.prefix)
        return out;
    if (!read(service + SERVICE_DECALS, decals) || !decals || !read(decals + DECALS_CATALOGUE, catalogue) || !catalogue)
        return out;
    if (!read(catalogue + CATALOGUE_PROVIDERS + (query.key & 0xff) * PROVIDER_STRIDE, provider) || !provider)
        return out;
    uint64_t record = 0;
    out.missing = find(provider, query, record) && !record;
    return out;
}

// Where the short `je` at `at` goes, or 0 when there is none there.
inline uint64_t je_target(uint64_t at, const uint8_t (&code)[2])
{
    return code[0] == SHORT_JE ? at + sizeof code + static_cast<int8_t>(code[1]) : 0;
}

}
