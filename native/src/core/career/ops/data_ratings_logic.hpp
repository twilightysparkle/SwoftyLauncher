#pragma once
#include <cstdint>
#include <set>
#include <string>
#include <vector>

namespace career::ops::data_ratings {

struct Record {
    std::string id, season, driver;
    float experience = 0, racecraft = 0, awareness = 0, pace = 0;
};

constexpr uint16_t STAT_IDS[4] = {0, 1, 3, 4};

struct Plan {
    std::vector<Record> use;
    size_t other_seasons = 0;
};

inline Plan plan(const std::vector<Record> &records, const std::set<std::string> &seasons)
{
    Plan p;
    for (auto &r : records) {
        if (r.driver.empty() || !seasons.count(r.season)) {
            p.other_seasons++;
            continue;
        }
        p.use.push_back(r);
    }
    return p;
}

inline void values(const Record &r, float out[4])
{
    out[0] = r.experience;
    out[1] = r.racecraft;
    out[2] = r.awareness;
    out[3] = r.pace;
}

inline std::string summary(size_t set, size_t refused, size_t records)
{
    return std::to_string(set) + " driver(s) set, " + std::to_string(refused) + " refused, from " + std::to_string(records) +
           " career.driver_ratings record(s) of the season";
}

}
