#include "core/guards/cars/audio_cue_route_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <vector>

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

namespace acr = runtime::audio_cue_route;

constexpr uint64_t CENTRE_LANE = 0x40, LEFT_LANE = 0x30, RIGHT_LANE = 0x38;
constexpr uint64_t FLOATS = 0x3ed746923ebce34a;

static uint64_t at(const void *p) { return reinterpret_cast<uint64_t>(p); }

static void put(std::vector<uint8_t> &m, uint64_t offset, uint64_t v) { std::memcpy(m.data() + offset, &v, sizeof v); }

struct World {
    std::vector<uint8_t> car = std::vector<uint8_t>(0x1d0), heap = std::vector<uint8_t>(6 * acr::ROUTE_SIZE);

    explicit World(uint64_t routes)
    {
        put(car, acr::CAR_ROUTES_BEGIN, at(heap.data()));
        put(car, acr::CAR_ROUTES_END, at(heap.data()) + routes * acr::ROUTE_SIZE);
        for (uint64_t r = 0; r < routes; ++r)
            for (uint64_t lane : {LEFT_LANE, RIGHT_LANE, CENTRE_LANE})
                put(heap, r * acr::ROUTE_SIZE + lane, lane_of(r, lane));
        put(heap, 3 * acr::ROUTE_SIZE + LEFT_LANE, FLOATS);
    }

    static uint64_t lane_of(uint64_t route, uint64_t lane) { return 0x3bca30000 + route * 0x4e0 + lane; }

    uint64_t lane(int64_t route, uint64_t which) const
    {
        return acr::word(at(heap.data()) + uint64_t(route) * acr::ROUTE_SIZE + which);
    }
};

int main()
{
    const World crash(2);
    CHECK(crash.lane(3, LEFT_LANE) == FLOATS, "the game's read of route 3 of 2 gives the crash's rcx");
    const acr::Choice c = acr::choose(at(crash.car.data()), 3);
    CHECK(c.replaced && c.routes == 2 && c.route == 0, "the car on no route gets the track's route");
    CHECK(crash.lane(c.route, LEFT_LANE) == World::lane_of(0, LEFT_LANE) &&
              crash.lane(c.route, RIGHT_LANE) == World::lane_of(0, RIGHT_LANE) &&
              crash.lane(c.route, CENTRE_LANE) == World::lane_of(0, CENTRE_LANE),
          "so all three lanes the cue reads are the track's");

    bool kept = true;
    for (int64_t route : {0, 1}) {
        const acr::Choice own = acr::choose(at(crash.car.data()), route);
        kept = kept && !own.replaced && own.route == route;
    }
    CHECK(kept, "a car on the track or in the pit lane keeps its own route");
    CHECK(acr::choose(at(crash.car.data()), 2).replaced && acr::choose(at(crash.car.data()), -1).replaced,
          "the first route past the table and a negative one are not read");

    const World one(1), four(4), none(0);
    CHECK(acr::choose(at(one.car.data()), 1).route == 0, "a track with no pit lane route has one route");
    CHECK(!acr::choose(at(four.car.data()), 3).replaced, "route 3 of a table that has it is the car's own");
    CHECK(!acr::choose(at(none.car.data()), 3).replaced, "a car with no routes is left to the game");
    std::vector<uint8_t> empty(0x1d0);
    CHECK(!acr::choose(at(empty.data()), 3).replaced, "so is one whose table is not built");
    return failures ? 1 : 0;
}
