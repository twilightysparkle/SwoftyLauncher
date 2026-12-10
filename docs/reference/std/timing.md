---
title: Timing tower
description: A deterministic timing tower model over plain structs, and the standard hud_tt tower leaves.
---

# Timing tower

`swofty/timing.hpp` turns the classification order into tower rows and publishes them as the standard tower leaves. The model is pure: the same inputs give the same rows, with no game access, so it runs in host tests.

The live state feeds the tower directly. `timing::update_from_live` reads the live session, the classification and each car, fills `timing::Car` and `timing::Session`, and updates the tower in one call:

```cpp
swofty::hud::Leaves L{"view_model_data.hud_tt_"};
timing::TowerLeaves leaves{L};
timing::Tower tower;

void on_frame(double now)
{
    timing::Config cfg;
    cfg.mode = timing::Config::Mode::compact;
    cfg.rows = 5;
    if (timing::update_from_live(tower, now, cfg))   // false, tower off, while the live state is unavailable
        leaves.publish(tower);
    L.flush();
}

// the pieces, for a custom order or a test
timing::Session session;
timing::from_live(*swofty::live::session(), session);
timing::Car car;
timing::from_live(*swofty::live::car(7), car, "ferrari");   // optional team key
```

What the adapter maps, by `have` bit. A bit that is clear leaves the field at its default:

```cpp
// Car
index          = vehicle                         position = position, status = result_status   (HAVE_CLASS)
lap            = lap (0 on lap 1)                (HAVE_PROGRESS)
pit_state      = pit_state, in_pit = live::in_pit(c)                                            (HAVE_PIT)
gap_ahead_ms / gap_leader_ms, with *_valid set only when live::gap_*_ms() has a value            (HAVE_GAP_*)
tyre           = tyre_letter                                                                    (HAVE_TYRE)
time_penalty_s, drive_through, stop_go                                                          (HAVE_PENALTIES)
team_key       = live::team_badge(vehicle)       (update_from_live only)
best_lap_ms, last_lap_ms, best_sector_ms   = live::car_detail(vehicle)   (HAVE_LAP_TIMES; the personal sector bests
                                             when the car has no valid lap yet; update_from_live, timed sessions only)

// Session
type = type, time_trial = game_mode is Time Trial, yellow_sectors = yellow_sectors
header: chequered, then red flag, then safety car, then VSC, then yellow sectors, else none
yellow_sector_unknown = the yellow group is not verified for this build
```

`code` is `live::name_code(vehicle)` (table version 9; empty for a car a human drives or on an older core). Not read by live, so left empty: `Session::laps_total`, `purple_lap`, `purple_sector`, `green_sector`. `update_from_live` reads `live::car_detail` for the lap times of practice and qualifying sessions (types 1 to 14); `timing::from_live(const live::CarDetail&, Car&)` does the same for your own order. A car whose lap times the live layer does not carry (a build where the lap times group is off, see [Live state](./live)) or that has no valid lap yet shows the gap as unavailable (`gap_na`). Fill those fields yourself after `from_live` if your addon has a source. The rows follow `live::order()`, so a session without `SWOFTY_LIVE_SHAVE_ORDER` gives a tower with no rows.

The tower alone, over structs you fill yourself:

```cpp
#include <swofty/timing.hpp>

namespace timing = swofty::timing;

swofty::hud::Leaves L{"view_model_data.hud_tt_"};
timing::TowerLeaves leaves{L};                    // declares the standard leaves, once
timing::Tower tower;

void on_frame(double now)
{
    timing::Session session;
    session.type = 15;                            // a race
    session.header = timing::Session::safety_car; // the flag header, priority resolved by the live layer

    std::vector<timing::Car> order = read_classification();   // first place first
    timing::Config cfg;
    cfg.mode = timing::Config::Mode::compact;     // full, compact (around the subject) or top N
    cfg.rows = 5;
    cfg.gap = timing::Config::Gap::autoswitch;    // interval, leader, or flip every auto_period_s

    tower.update(session, order, subject_vehicle, now, cfg);
    leaves.publish(tower);                        // globals, then each row as one atomic group
    L.flush();
}

// rows by hand
for (int i = 0; i < tower.rows(); i++) {
    const timing::Row &r = tower.row(i);          // pos, gap text, up/down arrow, tyre, pit, out, me
}
int row = tower.row_of_car(7);                    // the cVV_row map, -1 when not shown

auto rival = timing::car_ahead(order, subject);   // P1 sees P2; std::nullopt without a classification
```

- **Gaps:** in a race a leader shows `Leader` or `Interval`; others show `+5.1` from the game's gap when its valid flag is set and the car is running or finished, `PIT` in the pits, `+N LAP(S)` from the lap counters, `Out`/`DSQ`/`NC` for the retired. Timed sessions show the leader's best lap time and the others' best-lap difference to it when `best_lap_ms` is known, else the gap is unavailable (`gap_na`).
- **Arrows:** a position change lights up/down for `arrow_seconds` (4 s), cleared by `reset()`.
- **Tyre:** the letter is held for `tyre_hold_s` over a missing read.
- **Time Trial:** `session.time_trial` turns the tower off.
- **Large grids:** the tower holds up to `max_cars` (64) cars and `max_rows` (64) rows. The full mode shows the whole classification up to `cfg.full_rows` rows (24 by default, the whole tower before version 6), then a window of `full_rows` rows: centred on the subject, or without one a page at a time, turning every `cfg.page_s` seconds (6). `tower.start()` and `tower.count()` say which places the rows show.
- **Leaves:** the tower contract is Halo's, version 6: globals `on trial show rows start count lead race timed sess lap lapna hs sc vsc chq red yel ysec ysna` (`start`, the place index of row 0, and `count`, the cars in the classification, are new in 6), `cVV_row` for `cars` cars, and per row `rNN_{on,vid,pos,p1,up,dn,gap,gna,tyre,tS,tM,tH,tI,tW,tna,pit,pen,out,me,code,badge,bdg,cVV}`; `hs` is 0 none, 1 safety car, 2 VSC, 3 red, 4 chequered, 5 yellow. `TowerLeaves leaves{L, rows, cars}` declares `rows` rows (22 by default) and `cars` cars (24 by default, version 5's set); pass `timing::max_cars` for a larger grid. A tower template for a large grid binds the row leaves (`rNN_code`, `rNN_badge`) rather than a node per car per row, which grows as rows times cars.
- **Declared, empty until a source exists:** `purple_lap`, `purple_sector`, `green_sector`.

The tower model and leaf contract are ported from Project Halo's timing tower. Uses work from Project Halo by nyannoying, <https://github.com/nyannoying1337/f1-25-project-halo>.
