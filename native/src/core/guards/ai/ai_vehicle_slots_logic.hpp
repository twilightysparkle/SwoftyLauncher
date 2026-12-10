#pragma once

#include <array>
#include <cstddef>
#include <cstdint>

namespace runtime::ai_vehicle_slots {

constexpr uint32_t STOCK_NAMES = 30;
constexpr uint8_t STOCK_FIRST_ID = 0x3d;
constexpr uint8_t FIRST_SPARE_ID = 0x90;
constexpr uint8_t LAST_SPARE_ID = 0xfe;
constexpr uint32_t SPARE_IDS = LAST_SPARE_ID - FIRST_SPARE_ID + 1;
constexpr uint32_t MAX_SLOTS = STOCK_NAMES + SPARE_IDS;
constexpr uint64_t ENTRIES_BEGIN_AT = 0x18;
constexpr uint64_t ENTRIES_END_AT = 0x20;
constexpr uint64_t ENTRY_STRIDE = 0x688;
constexpr size_t MAX_ENTRIES = 1024;
constexpr uint64_t RECORDABLE_INDEX_AT = 0x10;
constexpr uint64_t RECORDABLE_ID_AT = 0x11;
constexpr size_t NAME_SIZE = 16;
constexpr int LOG_FIRST = 4;

using Read = bool (*)(uint64_t address, void *out, size_t n, void *user);

struct Names {
    std::array<std::array<char, NAME_SIZE>, SPARE_IDS> text{};
};

constexpr Names make_names()
{
    Names n{};
    constexpr char PREFIX[] = "AIVehicle_";
    for (uint32_t i = 0; i < SPARE_IDS; i++) {
        size_t at = 0;
        for (; PREFIX[at]; at++)
            n.text[i][at] = PREFIX[at];
        char digits[4] = {};
        int k = 0;
        for (uint32_t v = STOCK_NAMES + i; v || !k; v /= 10)
            digits[k++] = char('0' + v % 10);
        while (k)
            n.text[i][at++] = digits[--k];
        n.text[i][at] = 0;
    }
    return n;
}

inline constexpr Names NAMES = make_names();

enum class Outcome : uint8_t {
    stock,
    renamed,
    mismatch,
    full,
};

struct Fix {
    Outcome outcome = Outcome::stock;
    uint32_t index = 0;
    uint8_t stock_id = 0;
    uint8_t id = 0;
    const char *name = nullptr;
    bool registry_read = false;
};

struct UsedIds {
    std::array<bool, 256> used{};
    bool read = false;
};

inline UsedIds used_ids(uint64_t registry, Read read, void *user)
{
    UsedIds out;
    uint64_t begin = 0, end = 0;
    if (!registry || !read(registry + ENTRIES_BEGIN_AT, &begin, sizeof begin, user) ||
        !read(registry + ENTRIES_END_AT, &end, sizeof end, user))
        return out;
    if (end < begin || (end - begin) % ENTRY_STRIDE || (end - begin) / ENTRY_STRIDE > MAX_ENTRIES)
        return out;
    for (uint64_t e = begin; e < end; e += ENTRY_STRIDE) {
        uint8_t id = 0;
        if (!read(e, &id, 1, user))
            return UsedIds{};
        out.used[id] = true;
    }
    out.read = true;
    return out;
}

inline Fix decide(uint64_t registry, uint64_t rsi, uint64_t r9, Read read, void *user)
{
    Fix f;
    f.index = uint32_t(rsi & 0xff);
    f.stock_id = uint8_t(r9 & 0xff);
    if (uint8_t(f.index + STOCK_FIRST_ID) != f.stock_id) {
        f.outcome = Outcome::mismatch;
        return f;
    }
    if (f.index < STOCK_NAMES)
        return f;
    if (f.index >= MAX_SLOTS) {
        f.outcome = Outcome::full;
        return f;
    }
    UsedIds ids = used_ids(registry, read, user);
    f.registry_read = ids.read;
    uint32_t id = FIRST_SPARE_ID + (f.index - STOCK_NAMES);
    if (ids.read) {
        id = FIRST_SPARE_ID;
        while (id <= LAST_SPARE_ID && ids.used[id])
            id++;
        if (id > LAST_SPARE_ID) {
            f.outcome = Outcome::full;
            return f;
        }
    }
    f.outcome = Outcome::renamed;
    f.id = uint8_t(id);
    f.name = NAMES.text[f.index - STOCK_NAMES].data();
    return f;
}

}
