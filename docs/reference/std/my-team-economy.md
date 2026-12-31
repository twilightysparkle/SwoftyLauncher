---
title: My Team economy
description: The loaded career's player team's cash, resource points, facilities, renown and sponsor loyalty from swofty/my_team.hpp, read from the game and written the game's way.
---

# My Team economy

`swofty/my_team.hpp` reads and changes the economy of the loaded career's player team: the bank balance, the resource points wallet, the facility upgrades, renown and the primary sponsor's loyalty. Writes go through the game's own paths, so Team HQ, the bank history and the save follow them: cash is a My Team reward bank transaction, resource points go through the game's wallet adjust, renown and loyalty are the game's award messages, and a facility is built up by completing its upgrade nodes the way a finished build does. A reward addon pays out for a pole, a challenge addon starts a team with no money, and an editor sets a facility to a Phase.

`my_team::team()` gives the team itself: its stat id and kind (0 a database team, 1 a created team), its car, the career's data group, its name and its colours. A created team's `name` is the one typed in the career's setup, and for a new team `short_name` is that same string; `short_name` is empty for a database team. `has_colours()` says whether `primary_colour`, `secondary_colour` and `menu_colour` (the team's menu colour), each `0xRRGGBB`, were read from the game.

```cpp [native/src/rewards.cpp]
#include <swofty/events.hpp>
#include <swofty/my_team.hpp>

namespace my_team = swofty::career::my_team;

// career.hub runs on the flow thread: a = 1 when the Team HQ is entered
static void on_hub(const SwoftyEvent *ev, void *)
{
    if (!ev->a)
        return;
    std::optional<int64_t> cash = my_team::cash();
    std::optional<my_team::Renown> renown = my_team::renown();
    swofty::log("[rewards] cash %lld, renown %.0f (level %d)", (long long)cash.value_or(-1),
                renown ? renown->points : -1.0, renown ? renown->level : -1);
    if (cash && *cash < 1000000) {
        my_team::add_cash(2000000);
        my_team::add_resource_points(500);
        my_team::add_renown(250);
    }
    my_team::set_facility_phase("engineering", 2);
}

SWOFTY_ON_LOAD
{
    swofty::events::subscribe(SWOFTY_EVENT_CAREER_HUB, on_hub);
}
```

```cpp
namespace swofty::career::my_team {

std::optional<int64_t> cash();                        // the bank balance Team HQ shows
bool add_cash(int64_t amount);                        // non-zero, 32-bit; balance clamped to 0..INT32_MAX
std::optional<int64_t> resource_points();             // the team's RP wallet (the driver's in Driver Career)
bool add_resource_points(int64_t amount);             // clamped to 0..999999; false on an unlimited wallet
std::optional<std::string> facilities();              // JSON, below
int set_facility(std::string_view request);           // JSON, below; a SWOFTY_ASSET_* code or SWOFTY_REFUSED
int set_facility_phase(std::string_view facility, int phase);       // to the Phase Team HQ shows
int set_facility_level(std::string_view facility, int level);       // every upgrade up to node phase 1..4
int complete_facility_builds(std::string_view facility = {});       // finish the builds in progress
std::optional<Renown> renown();                       // {double points, int32_t level}
bool add_renown(double delta);                        // clamped to 0..100000
bool add_sponsor_loyalty(int32_t amount, LoyaltyReason reason = LoyaltyReason::race_weekend_primary);
std::optional<std::string> snapshot();                // everything above as one JSON object

}
```

Call them on the game's flow thread: an events callback or `on_frame`. From another thread, with no career loaded, or when the game did not apply a write as asked, a read is empty and a write false. Cash, facilities, renown and sponsors are My Team only. Resource points work in both modes: My Team keeps one wallet per team, Driver Career one per driver. The player team is the career's one human entrant, so an adopted existing team works the same as a created one.

## Facilities

```json
{"team": 51, "team_kind": 1,
 "facilities": [{"facility": "engineering", "phase": 1, "workforce": {"used": 160, "cap": 160}, "next_phase_at": 215,
                 "level": 1, "highest_phase_seen": 1, "nodes_total": 93, "nodes_built": 3, "nodes_available": 17,
                 "building": [{"node": 4021, "name": "...", "days": 14, "days_left": 6}],
                 "nodes": [{"node": 4020, "name": "...", "status": "built", "phase": 1, "workforce": 9,
                            "cost": 500000, "days": 14}]}],
 "teams": [{"team": 51, "team_kind": 1, "player": true, "phases": {"engineering": 1, "personnel": 1, "corporate": 1},
            "levels": {"engineering": 1, "personnel": 1, "corporate": 0}}]}
```

`phase`, `workforce` and `next_phase_at` are what Team HQ shows: "Phase 1", "Workforce 160 / 160" and "Phase 2 unlocks at Workforce 215". The cap is the facility's base workforce plus the workforce each built upgrade adds, and the Phase counts the game's thresholds the cap reaches. `used` is the workforce the team has now, which grows towards the cap day by day, so an upgrade raises the cap and not `used`. `level` is the highest node phase among the built upgrades, which is not the Phase: a new team's Engineering is at Phase 3 once every phase 1 and 2 upgrade is built. `highest_phase_seen` is the game's own record of the highest Phase, and `workforce_cap_override` appears only when the save pins the cap. `status` is `locked`, `available`, `building` or `built`. `teams` has every team's phases and levels, the AI teams' included.

```cpp
my_team::set_facility_phase("engineering", 3);                        // build upgrades until Team HQ shows Phase 3
my_team::set_facility(R"({"facility": "personnel", "level": 3})");   // build every personnel upgrade up to node phase 3
my_team::set_facility(R"({"complete": true})");                      // finish every build in progress
my_team::set_facility(R"({"facility": "engineering", "complete": true, "node": 4021})");   // one node
```

A phase request builds the upgrades a player could buy at the facility's current Phase, lowest phase first, and stops as soon as the cap reaches the requested Phase. A level request builds every unlocked upgrade up to that node phase, pass after pass as each build unlocks the next. Neither takes a facility down: a phase below the current one is refused.

## Snapshot

```json
{"mode": "my_team", "team": 51, "team_kind": 1, "driver": 197,
 "cash": {"balance": 5000000, "accounts": [{"category": 1, "balance": 5000000, "minimum": 0}],
          "history": [{"type": "initial_cash", "amount": 5000000, "day": 0}]},
 "resource_points": {"points": 1150, "per": "team", "unlimited": false},
 "renown": {"points": 0, "level": 1, "tiers": [0, 1000, 2500]},
 "facilities": {"engineering": 1, "personnel": 1, "corporate": 1},
 "facility_levels": {"engineering": 1, "personnel": 1, "corporate": 0},
 "sponsors": {"primary": 12, "list": [{"sponsor": 12, "name": "...", "active": true, "slot": 0, "loyalty": 0,
                                       "level": 0, "max_loyalty": 4000}]},
 "cost_cap": {"season": 0, "seasons": [{"season": 0, "expenses": 0, "cost_cap": 140000000, "modifier": 1}]}}
```

`history` is the last 20 cash transactions. `facilities` has each facility's Team HQ Phase and `facility_levels` its `level`. A part the mode does not have is `null`.

## Testing

`swofty test shell` reads and writes them through the test agent: `read my_team.snapshot` (or `cash`, `resource_points`, `renown`, `facilities`), and `{"cmd": "set", "args": {"path": "my_team.add_cash", "value": 1000000}}` (`add_resource_points`, `add_renown`, `add_sponsor_loyalty` with a number or `{"amount", "reason"}`, or `set_facility` with the request as its value: `set my_team.set_facility {"facility":"engineering","phase":3}`). A set answers with the snapshot after it.

## C table

`SwoftyMyTeam` from the core export `SwoftyCoreMyTeam` (standard library 1.11, experimental): `cash`, `add_cash`, `resource_points`, `add_resource_points`, `facilities`, `set_facility`, `renown`, `add_renown`, `add_sponsor_loyalty` and `snapshot`. `swofty_api.h` describes each call.
