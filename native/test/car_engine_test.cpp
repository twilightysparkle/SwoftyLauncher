#include "core/guards/session/car_engine_logic.hpp"

#include <cstdio>
#include <map>

static int failures;

#define CHECK(cond, msg)                                                                                                         \
    do {                                                                                                                         \
        if (cond) {                                                                                                              \
            printf("ok  : %s\n", msg);                                                                                           \
        } else {                                                                                                                 \
            printf("FAIL: %s\n", msg);                                                                                           \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

namespace ce = runtime::car_engine;

struct Mem {
    std::map<uint64_t, std::string> strings;
    std::map<std::string, ce::Row> engines;
    std::map<std::string, std::string> fields;

    bool text(uint64_t a, std::string &out)
    {
        auto it = strings.find(a);
        if (it == strings.end())
            return false;
        out = it->second;
        return true;
    }

    ce::Row engine_row(const std::string &label)
    {
        auto it = engines.find(label);
        return it == engines.end() ? ce::Row::missing : it->second;
    }

    std::string field(const std::string &row, const char *name)
    {
        auto it = fields.find(row + "." + name);
        return it == fields.end() ? std::string() : it->second;
    }
};

int main()
{
    Mem mem;
    mem.strings = {{0x1000, "entrants.vehicles"},
                   {0x1100, "vehicle_413"},
                   {0x2000, "entrants.vehicles"},
                   {0x2100, "vehicle_414"},
                   {0x3000, "Mercedes"},
                   {0x3100, "mes_toyota"},
                   {0x3200, "unread"},
                   {0x3300, ""}};
    mem.engines = {{"Mercedes", ce::Row::present},
                   {"Ferrari", ce::Row::present},
                   {"Ferrari_2026", ce::Row::present},
                   {"unread", ce::Row::unknown}};
    mem.fields = {{"entrants.vehicles.vehicle_413._metadata_", "myteam_mes_toyota"},
                  {"entrants.vehicles.vehicle_414._metadata_", "myteam_mes_toyota_2026"}};

    ce::Miss miss;
    CHECK(!ce::missing(mem, 0x1000, 0x3000, miss), "an engine with a row runs the game's lookup");
    CHECK(!ce::missing(mem, 0x1000, 0x3200, miss), "an unreadable database runs the game's lookup");
    CHECK(ce::missing(mem, 0x1000, 0x3100, miss), "an engine without a row is stood in for");
    CHECK(miss.car == "myteam_mes_toyota" && miss.engine == "mes_toyota" && miss.stand_in == std::string("Ferrari"),
          "the car, the engine and the stand-in are named");
    CHECK(ce::missing(mem, 0x2000, 0x3100, miss) && miss.stand_in == std::string("Ferrari_2026"),
          "a 2026 car gets the 2026 engine");
    CHECK(miss.car == "myteam_mes_toyota_2026", "every car is looked at, not only the first");
    CHECK(ce::missing(mem, 0x1000, 0x3300, miss) && miss.engine.empty(), "an empty label is stood in for");
    CHECK(ce::missing(mem, 0x1000, 0, miss), "no label is stood in for");
    CHECK(ce::missing(mem, 0x9000, 0x3100, miss) && miss.car == "(unnamed)", "a car whose label does not read is stood in for");
    CHECK(!miss.season_known, "a car that reads nothing is said to have an unknown season");
    mem.strings[0x4000] = "entrants.vehicles";
    mem.strings[0x4100] = "vehicle_415";
    mem.fields["entrants.vehicles.vehicle_415.vehicle_package"] = "mes248_f1_2026";
    CHECK(ce::missing(mem, 0x4000, 0x3100, miss) && miss.season_known && miss.stand_in == std::string("Ferrari_2026"),
          "without a label the car's package says the season");
    mem.engines.erase("Ferrari");
    CHECK(!ce::missing(mem, 0x1000, 0x3100, miss), "without the stock engine the game's lookup runs");

    ::career::calendar_needs::Owners rows;
    rows[1]["mildtdesign.more-engine-suppliers"] = {"myteam_mes_toyota"};
    rows[2]["some.other"] = {"myteam_mes_toyota"};
    rows[3]["swofty.core"] = {"myteam_core"};
    CHECK(ce::owners(rows, "myteam_mes_toyota", {"mildtdesign.more-engine-suppliers"}) == "mildtdesign.more-engine-suppliers",
          "the addon that is on owns the car");
    CHECK(ce::owners(rows, "myteam_mes_toyota", {}) == "mildtdesign.more-engine-suppliers, some.other",
          "with none on, every owner is named");
    CHECK(ce::owners(rows, "myteam_core", {}).empty() && ce::owners(rows, "myteam_ferrari", {}).empty(),
          "the core and stock cars have no addon");

    printf(failures ? "FAILED (%d)\n" : "all ok\n", failures);
    return failures ? 1 : 0;
}
