#include "core/live/live_view.hpp"

#include <cstdio>
#include <cstring>

namespace lv = swofty_core::live;
namespace view = swofty_core::live::view;

static int failures;
#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

static_assert(SWOFTY_LIVE_MAX_CARS == 32 && SWOFTY_LIVE_CARS == 64 && view::WIDE == 64);

static lv::Snapshot grid(uint32_t cars)
{
    lv::Snapshot s{};
    s.valid = true;
    s.ses.version = SWOFTY_LIVE_VERSION;
    s.ses.size = sizeof s.ses;
    s.ses.cars = s.ses.racers = cars;
    s.ses.player = s.ses.watched = s.ses.subject = -1;
    s.ses.have = SWOFTY_LIVE_SHAVE_CARS | SWOFTY_LIVE_SHAVE_ORDER | SWOFTY_LIVE_SHAVE_ROAD_ORDER | SWOFTY_LIVE_SHAVE_PLAYER |
                 SWOFTY_LIVE_SHAVE_FASTEST_LAP;
    for (uint32_t v = 0; v < cars; v++) {
        s.present[v] = true;
        s.cars[v].vehicle = v;
        s.cars[v].flags = SWOFTY_LIVE_CAR_RACER;
    }
    // Classification: the last car leads, then every other car from the back; road order the reverse of it.
    for (uint32_t i = 0; i < cars; i++) {
        s.order_all[i] = cars - 1 - i;
        s.road_all[i] = i;
    }
    s.classified_all = s.on_track_all = cars;
    s.ses.classified = cars < 32 ? cars : 32;
    s.ses.on_track = s.ses.classified;
    std::memcpy(s.ses.order, s.order_all, sizeof s.ses.order);
    std::memcpy(s.ses.road_order, s.road_all, sizeof s.ses.road_order);
    s.ses.fastest_lap_ms = 81234;
    s.ses.fastest_lap_vehicle = uint8_t(cars - 1);
    return s;
}

static void stock_grid_is_unchanged()
{
    static lv::Snapshot s = grid(22);
    s.ses.player = 3;
    s.ses.subject = 3;
    SwoftyLiveSession legacy = view::legacy_session(s);
    CHECK(view::fits_legacy(s));
    CHECK(std::memcmp(&legacy, &s.ses, sizeof legacy) == 0);

    static lv::Snapshot full = grid(32);
    full.ses.player = 31;
    legacy = view::legacy_session(full);
    CHECK(std::memcmp(&legacy, &full.ses, sizeof legacy) == 0);
}

static void large_grid_hides_cars_past_32()
{
    static lv::Snapshot s = grid(60);
    s.ses.player = 45;
    s.ses.watched = 12;
    s.ses.subject = 12;
    CHECK(!view::fits_legacy(s));
    SwoftyLiveSession o = view::legacy_session(s);
    CHECK(o.version == s.ses.version && o.size == s.ses.size);
    CHECK(o.cars == 32 && o.racers == 32);
    CHECK(o.player == -1 && o.watched == 12 && o.subject == 12);
    CHECK(o.fastest_lap_vehicle == 0xff && o.fastest_lap_ms == 0 && !(o.have & SWOFTY_LIVE_SHAVE_FASTEST_LAP));
    CHECK(o.classified == 32 && o.on_track == 32);
    for (uint32_t i = 0; i < 32; i++) {
        CHECK(o.order[i] == 31 - i);
        CHECK(o.road_order[i] == i);
    }
    s.ses.subject = 50;
    o = view::legacy_session(s);
    CHECK(o.subject == -1 && o.watched == 12);

    s.ses.have &= ~SWOFTY_LIVE_SHAVE_ORDER;
    o = view::legacy_session(s);
    CHECK(o.classified == 0 && o.order[0] == 0 && o.on_track == 32);
}

static void order_call()
{
    static lv::Snapshot s = grid(60);
    uint32_t ids[64] = {}, count = 99;
    CHECK(view::order(s, view::WIDE, SWOFTY_LIVE_ORDER_CLASSIFIED, ids, 64, &count) == SWOFTY_ASSET_OK && count == 60);
    CHECK(ids[0] == 59 && ids[59] == 0);
    CHECK(view::order(s, view::LEGACY, SWOFTY_LIVE_ORDER_CLASSIFIED, ids, 64, &count) == SWOFTY_ASSET_OK && count == 32);
    CHECK(ids[0] == 31 && ids[31] == 0);
    uint32_t few[4] = {7, 7, 7, 7};
    CHECK(view::order(s, view::WIDE, SWOFTY_LIVE_ORDER_ROAD, few, 3, &count) == SWOFTY_ASSET_OK && count == 60);
    CHECK(few[0] == 0 && few[2] == 2 && few[3] == 7);
    CHECK(view::order(s, view::WIDE, SWOFTY_LIVE_ORDER_ROAD, nullptr, 0, &count) == SWOFTY_ASSET_OK && count == 60);
    CHECK(view::order(s, view::WIDE, 2, ids, 64, &count) == SWOFTY_ASSET_INVALID);
    s.ses.have &= ~SWOFTY_LIVE_SHAVE_ROAD_ORDER;
    CHECK(view::order(s, view::WIDE, SWOFTY_LIVE_ORDER_ROAD, ids, 64, &count) == SWOFTY_ASSET_UNAVAILABLE);
}

int main()
{
    stock_grid_is_unchanged();
    large_grid_hides_cars_past_32();
    order_call();
    if (failures) {
        std::printf("live_view_test: %d failure(s)\n", failures);
        return 1;
    }
    std::printf("live_view_test: ok\n");
    return 0;
}
