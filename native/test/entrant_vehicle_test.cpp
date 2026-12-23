#include "core/guards/session/entrant_vehicle_logic.hpp"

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

namespace ev = runtime::entrant_vehicle;

struct Mem {
    std::map<uint64_t, std::string> strings;
    std::map<std::string, ev::Row> rows;

    bool text(uint64_t a, std::string &out)
    {
        auto it = strings.find(a);
        if (it == strings.end())
            return false;
        out = it->second;
        return true;
    }

    ev::Row vehicle_row(const std::string &name)
    {
        auto it = rows.find(name);
        return it == rows.end() ? ev::Row::missing : it->second;
    }
};

int main()
{
    Mem mem;
    mem.strings = {{0x1000, "entrants.entrant_lists.entrant_list_88"},
                   {0x1100, "entrant_3"},
                   {0x2000, "mclaren_25"},
                   {0x3000, "gone_26"},
                   {0x4000, "unread_db"},
                   {0x5000, ""}};
    mem.rows = {{"mclaren_25", ev::Row::present}, {"unread_db", ev::Row::unknown}};

    ev::Miss miss;
    CHECK(!ev::missing(mem, 0x1000, 0x2000, miss), "a vehicle with a row runs the game's code");
    CHECK(!ev::missing(mem, 0x1000, 0x4000, miss), "an unreadable database runs the game's code");
    CHECK(!ev::missing(mem, 0x1000, 0x5000, miss), "an empty name runs the game's code");
    CHECK(!ev::missing(mem, 0x1000, 0x9000, miss), "an unreadable name runs the game's code");
    CHECK(!ev::missing(mem, 0x1000, 0, miss), "no name runs the game's code");
    CHECK(ev::missing(mem, 0x1000, 0x3000, miss), "a vehicle without a row is skipped");
    CHECK(miss.list == "entrants.entrant_lists.entrant_list_88" && miss.entrant == "entrant_3" && miss.vehicle == "gone_26",
          "the list, the entrant and the vehicle are named");
    CHECK(miss.key() == "entrants.entrant_lists.entrant_list_88.entrant_3=gone_26", "one log key per entrant and vehicle");
    CHECK(ev::missing(mem, 0x7000, 0x3000, miss) && miss.list == "(unreadable)" && miss.entrant == "(unreadable)",
          "an unreadable row cursor still skips");
    return failures ? 1 : 0;
}
