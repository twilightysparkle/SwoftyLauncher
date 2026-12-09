// The power-unit record plan after a seat move (native/src/core/career/ops/power_units_logic.hpp) on the host.

#include <cstdio>
#include <string>
#include <vector>

#include "core/career/ops/power_units_logic.hpp"

using namespace career::ops::pu;

static int failures = 0;
#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            ++failures;                                                                                                          \
        }                                                                                                                        \
    } while (0)

static uint32_t key(uint32_t id) { return id << 16; }
static Seat seat(uint32_t d, uint32_t t, bool car = true) { return {key(d) | 1, car ? key(t) | 1 : kNoKey, car}; }
static Record rec(uint32_t d, uint32_t t) { return {key(d) | 1, key(t) | 1}; }
static Label name(const char *p)
{
    return [p](uint32_t id) { return std::string(p) + std::to_string(id); };
}

int main()
{
    {
        std::vector<Seat> s = {seat(1, 10), seat(2, 20)};
        std::vector<Record> r = {rec(1, 20), rec(2, 10)};
        auto m = plan(s, r);
        auto after = rekeyed(r, m);
        CHECK(m.size() == 2);
        CHECK(same_key(after[0].driver, key(2) | 1) && same_key(after[1].driver, key(1) | 1));
        CHECK(unpowered(s, after).empty());
        CHECK(plan(s, after).empty());
    }
    {
        std::vector<Seat> s = {seat(1, 10), seat(3, 20)};
        std::vector<Record> r = {rec(1, 20), rec(2, 10)};
        auto m = plan(s, r);
        CHECK(m.size() == 2 && unpowered(s, rekeyed(r, m)).empty());
    }
    {
        std::vector<Seat> s = {seat(1, 10), seat(2, 10), seat(3, 10, false)};
        std::vector<Record> r = {rec(1, 10), rec(2, 10)};
        CHECK(plan(s, r).empty() && unpowered(s, r).empty());
    }
    {
        std::vector<Seat> s = {seat(1, 10), seat(5, 10)};
        std::vector<Record> r = {rec(1, 10), rec(4, 10)};
        auto m = plan(s, r);
        CHECK(m.size() == 1 && m[0].record == 1 && same_key(m[0].driver, key(5) | 1));
    }
    {
        std::vector<Seat> s = {seat(1, 10), seat(5, 10)};
        std::vector<Record> r = {rec(1, 10), rec(4, 30)};
        auto m = plan(s, r);
        CHECK(m.empty());
        auto miss = unpowered(s, r);
        CHECK(miss.size() == 1 && miss[0] == 1);
        std::string line = diagnostics_line("career load", s, r, miss, name("d"), name("t"));
        CHECK(line.find("2 record(s)") != std::string::npos);
        CHECK(line.find("driver 00050001 d5 seated at 000a0001 t10") != std::string::npos);
        CHECK(line.find("1 driver 00040001 d4 team 001e0001 t30") != std::string::npos);
    }
    {
        std::vector<Seat> s = {seat(1, 10)};
        std::vector<Record> r = {{key(1) | 0x5500 | 1, key(10) | 1}};
        CHECK(plan(s, r).empty() && unpowered(s, r).empty());
    }
    {
        std::vector<Seat> s = {seat(1, 10)};
        std::vector<Record> r = {rec(2, 10)};
        auto m = plan(s, r);
        CHECK(m.size() == 1);
        CHECK(move_line("seat move", m[0], r, name("d"), name("t")) ==
              "power units (seat move): d1 takes t10's record 0 (it was d2's)");
        CHECK(summary_line("career load", 1, 0, true) ==
              "power units (career load): 1 record(s) re-keyed, 0 seated driver(s) without a record");
    }
    if (failures)
        return 1;
    std::puts("power_units_test: ok");
    return 0;
}
