#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <functional>
#include <string>
#include <vector>

namespace career::ops::pu {

constexpr uint32_t kNoKey = 0x3fff0000u;
constexpr uint32_t kKeyMask = 0xffff00ffu;
constexpr uintptr_t kRecordsBegin = 0x2a0;
constexpr uintptr_t kRecordsEnd = 0x2a8;
constexpr uintptr_t kRecordSize = 0xa60;
constexpr uintptr_t kRecordDriver = 0x00;
constexpr uintptr_t kRecordTeam = 0x04;
constexpr size_t kMaxRecords = 256;
constexpr size_t kLogKeys = 40;

struct Seat {
    uint32_t driver = 0;
    uint32_t team = kNoKey;
    bool has_car = false;
};

struct Record {
    uint32_t driver = 0;
    uint32_t team = kNoKey;
};

struct Move {
    size_t record = 0;
    uint32_t driver = 0;
};

inline bool same_key(uint32_t a, uint32_t b) { return ((a ^ b) & kKeyMask) == 0; }

inline size_t find_record(const std::vector<Record> &records, uint32_t driver)
{
    for (size_t i = 0; i < records.size(); ++i)
        if (same_key(records[i].driver, driver))
            return i;
    return SIZE_MAX;
}

inline std::vector<Move> plan(const std::vector<Seat> &seats, const std::vector<Record> &records)
{
    struct Want {
        size_t record;
        uint32_t driver, team;
    };
    std::vector<Want> wants;
    std::vector<bool> owned(records.size());
    for (auto &s : seats) {
        size_t r = find_record(records, s.driver);
        if (r != SIZE_MAX)
            owned[r] = true;
        if (s.has_car ? r == SIZE_MAX || !same_key(records[r].team, s.team) : r != SIZE_MAX)
            wants.push_back({r, s.driver, s.team});
    }
    std::vector<size_t> pool;
    for (auto &w : wants)
        if (w.record != SIZE_MAX)
            pool.push_back(w.record);
    for (size_t i = 0; i < records.size(); ++i)
        if (!owned[i])
            pool.push_back(i);
    std::vector<Move> out;
    for (auto &w : wants) {
        for (size_t p = 0; p < pool.size(); ++p)
            if (same_key(records[pool[p]].team, w.team)) {
                if (!same_key(records[pool[p]].driver, w.driver))
                    out.push_back({pool[p], w.driver});
                pool.erase(pool.begin() + static_cast<std::ptrdiff_t>(p));
                break;
            }
    }
    return out;
}

inline std::vector<Record> rekeyed(std::vector<Record> records, const std::vector<Move> &moves)
{
    for (auto &m : moves)
        records[m.record].driver = m.driver;
    return records;
}

inline std::vector<size_t> unpowered(const std::vector<Seat> &seats, const std::vector<Record> &records)
{
    std::vector<size_t> out;
    for (size_t i = 0; i < seats.size(); ++i)
        if (seats[i].has_car && find_record(records, seats[i].driver) == SIZE_MAX)
            out.push_back(i);
    return out;
}

using Label = std::function<std::string(uint32_t)>;

inline std::string key_text(uint32_t key, const Label &label)
{
    char b[16];
    std::snprintf(b, sizeof b, "%08x", key);
    return std::string(b) + (label ? " " + label(key >> 16) : std::string());
}

inline std::string move_line(const std::string &why, const Move &m, const std::vector<Record> &records, const Label &drivers,
                             const Label &teams)
{
    const Record &r = records[m.record];
    return "power units (" + why + "): " + drivers(m.driver >> 16) + " takes " + teams(r.team >> 16) + "'s record " +
           std::to_string(m.record) + " (it was " + drivers(r.driver >> 16) + "'s)";
}

inline std::string summary_line(const std::string &why, size_t moved, size_t missing, bool wrote)
{
    return "power units (" + why + "): " + std::to_string(moved) + " record(s) " +
           (wrote ? "re-keyed" : "to re-key, not written") + ", " + std::to_string(missing) +
           " seated driver(s) without a record";
}

inline std::string diagnostics_line(const std::string &why, const std::vector<Seat> &seats, const std::vector<Record> &records,
                                    const std::vector<size_t> &missing, const Label &drivers, const Label &teams)
{
    std::string out = "power units (" + why + "): " + std::to_string(records.size()) + " record(s):";
    for (size_t i = 0; i < records.size() && i < kLogKeys; ++i)
        out += (i ? "; " : " ") + std::to_string(i) + " driver " + key_text(records[i].driver, drivers) + " team " +
               key_text(records[i].team, teams);
    if (records.size() > kLogKeys)
        out += "; ...";
    out += "; without a record:";
    for (size_t i = 0; i < missing.size(); ++i) {
        const Seat &s = seats[missing[i]];
        out += (i ? "; " : " ") + std::string("driver ") + key_text(s.driver, drivers) + " seated at " + key_text(s.team, teams);
    }
    return out;
}

}
