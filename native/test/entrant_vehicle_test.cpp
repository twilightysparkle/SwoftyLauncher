#include "core/guards/session/entrant_vehicle_logic.hpp"

#include <cstdio>
#include <cstring>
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

    std::map<uint64_t, uint64_t> words;

    bool u64(uint64_t a, uint64_t &out)
    {
        auto it = words.find(a);
        if (it == words.end())
            return false;
        out = it->second;
        return true;
    }

    bool readable(uint64_t a, size_t) { return a == 0x9008; }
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

    // A pattern byte takes three characters.
    CHECK(std::strncmp(ev::TRACK_CALL + 3 * ev::TRACK_CALL_AT, "E8 ??", 5) == 0, "the call sits where the lookup reads it");
    CHECK(ev::TRACK_CALL_DISP_AT == ev::TRACK_CALL_AT + 1 && ev::TRACK_CALL_END == ev::TRACK_CALL_AT + ev::TRACK_CALL_LEN,
          "the displacement follows the E8 of a five byte call");

    CHECK(std::strncmp(ev::STAT_READ + 3 * ev::STAT_READ_AT, "48 8B 00", 8) == 0, "the hook sits on the slot read");
    mem.words = {{0x100, 0}, {0x200, 0x9000}, {0x300, 0xffffffffffffffff}};
    CHECK(!ev::faults(mem, 0x100), "an empty slot is left to the game");
    CHECK(!ev::faults(mem, 0x200), "a slot with a readable row is left to the game");
    CHECK(ev::faults(mem, 0x300), "a slot with an unreadable pointer would fault");
    CHECK(ev::faults(mem, 0x400), "an unreadable slot would fault");

    CHECK(!ev::stock_car(mem), "with no stock safety car there is none to use");
    mem.rows["safety_car_aml"] = ev::Row::present;
    CHECK(ev::stock_car(mem) && std::string(ev::stock_car(mem)) == "safety_car_aml", "a stock safety car that has a row");
    return failures ? 1 : 0;
}
