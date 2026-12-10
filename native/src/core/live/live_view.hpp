#pragma once
#include <swofty_api.h>

#include "core/live/live_snapshot.hpp"

#include <algorithm>
#include <cstdint>
#include <iterator>

// The two views of one live snapshot. The wide view (SwoftyLive::wide, table version 10) answers for every vehicle id
// below SWOFTY_LIVE_CARS. The legacy view (the table SwoftyCoreLive returns) answers for ids below SWOFTY_LIVE_MAX_CARS
// only, so an addon built before version 10, whose arrays hold SWOFTY_LIVE_MAX_CARS cars, never sees a larger id or
// count. While every car's id is below SWOFTY_LIVE_MAX_CARS (every stock session) the legacy session is the snapshot's
// session byte for byte; past that it is the session of the cars below it: their order, their counts, and no player,
// watched car, subject or fastest lap holder at or above it.
namespace swofty_core::live::view {

constexpr uint32_t LEGACY = SWOFTY_LIVE_MAX_CARS;
constexpr uint32_t WIDE = capacity::VEHICLES;
static_assert(WIDE >= LEGACY && WIDE <= SWOFTY_LIVE_CARS);

inline bool fits_legacy(const Snapshot &s)
{
    for (uint32_t v = LEGACY; v < WIDE; v++)
        if (s.present[v])
            return false;
    return true;
}

inline uint32_t keep_below(const uint32_t *from, uint32_t n, uint32_t limit, uint32_t *to, uint32_t cap)
{
    uint32_t k = 0;
    for (uint32_t i = 0; i < n && k < cap; i++)
        if (from[i] < limit)
            to[k++] = from[i];
    return k;
}

inline SwoftyLiveSession legacy_session(const Snapshot &s)
{
    SwoftyLiveSession o = s.ses;
    if (fits_legacy(s))
        return o;
    uint32_t cars = 0, racers = 0;
    for (uint32_t v = 0; v < LEGACY; v++)
        if (s.present[v]) {
            cars++;
            racers += (s.cars[v].flags & SWOFTY_LIVE_CAR_RACER) ? 1 : 0;
        }
    o.cars = cars;
    o.racers = std::min(o.racers, racers);
    auto hide = [](int32_t &id) {
        if (id >= int32_t(LEGACY))
            id = -1;
    };
    hide(o.player);
    hide(o.watched);
    hide(o.subject);
    if (o.fastest_lap_vehicle >= LEGACY) {
        o.fastest_lap_vehicle = 0xff;
        o.fastest_lap_ms = 0;
        o.have &= ~SWOFTY_LIVE_SHAVE_FASTEST_LAP;
    }
    std::fill(std::begin(o.order), std::end(o.order), 0u);
    std::fill(std::begin(o.road_order), std::end(o.road_order), 0u);
    o.classified = 0;
    if (o.have & SWOFTY_LIVE_SHAVE_ORDER)
        o.classified = keep_below(s.order_all, std::min(s.classified_all, WIDE), LEGACY, o.order, LEGACY);
    o.on_track = 0;
    if (o.have & SWOFTY_LIVE_SHAVE_ROAD_ORDER)
        o.on_track = keep_below(s.road_all, std::min(s.on_track_all, WIDE), LEGACY, o.road_order, LEGACY);
    return o;
}

// SwoftyLive::order: the whole classification (SWOFTY_LIVE_ORDER_CLASSIFIED) or road order (SWOFTY_LIVE_ORDER_ROAD)
// of the view's cars, first place first; count is the full length, at most cap ids are written.
inline int order(const Snapshot &s, uint32_t limit, uint32_t which, uint32_t *ids, uint32_t cap, uint32_t *count)
{
    const bool road = which == SWOFTY_LIVE_ORDER_ROAD;
    if (!road && which != SWOFTY_LIVE_ORDER_CLASSIFIED)
        return SWOFTY_ASSET_INVALID;
    if (!(s.ses.have & (road ? SWOFTY_LIVE_SHAVE_ROAD_ORDER : SWOFTY_LIVE_SHAVE_ORDER)))
        return SWOFTY_ASSET_UNAVAILABLE;
    const uint32_t *from = road ? s.road_all : s.order_all;
    const uint32_t n = std::min(road ? s.on_track_all : s.classified_all, WIDE);
    uint32_t k = 0;
    for (uint32_t i = 0; i < n; i++) {
        if (from[i] >= limit)
            continue;
        if (ids && k < cap)
            ids[k] = from[i];
        k++;
    }
    *count = k;
    return SWOFTY_ASSET_OK;
}

}
