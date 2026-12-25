---
title: Career R&D
description: Every team's R&D upgrades in both career modes from swofty/systems/rnd.hpp, read from the game and moved through the game's own research, development and fitting steps.
---

# Career R&D

`swofty/systems/rnd.hpp` reads and moves the R&D upgrades of every team in the loaded career, in My Team and in Driver Career, the AI teams' as well as the player's. Every write is one of the game's own R&D steps: research and development start the way the R&D screen starts them, fitting, unfitting and cancelling go through the screen's purchase request (so a cancel gets the game's refund), and a reset is the game's own. A catch-up addon finishes the AI teams' research, a challenge addon resets the player's car, and an editor fits an upgrade the moment it is developed.

```cpp [native/src/catch_up.cpp]
#include <swofty/events.hpp>
#include <swofty/systems/rnd.hpp>

namespace rnd = swofty::career::rnd;

// career.hub runs on the flow thread: a = 1 when the Team HQ is entered
static void on_hub(const SwoftyEvent *ev, void *)
{
    if (!ev->a)
        return;
    std::optional<std::string> teams = rnd::teams();
    swofty::log("[catch_up] %s", teams ? teams->c_str() : "no R&D");
    rnd::research(R"({"team": "player", "all": true, "department": "aerodynamics"})");
    rnd::research(R"({"team": "player", "name": "om_xm_floor_edge_winglets", "days": 7})");
}

SWOFTY_ON_LOAD
{
    swofty::events::subscribe(SWOFTY_EVENT_CAREER_HUB, on_hub);
}
```

```cpp
namespace swofty::career::rnd {

constexpr int64_t player = -1;
std::optional<std::string> teams();                     // every team, its upgrades counted by state
std::optional<std::string> upgrades(int64_t team = player);   // one team's upgrades: JSON, below
std::optional<std::string> last();                      // the upgrades the latest write touched, with reasons

int research(std::string_view request);                 // JSON request, below; a SWOFTY_ASSET_* code or SWOFTY_REFUSED
int research(int64_t team, uint32_t upgrade, int days = 0);   // 0 days is instant
int develop(std::string_view request);                  // My Team: the development after research
int develop(int64_t team, uint32_t upgrade, int days = 0);
int fit(std::string_view request);                      // a developed upgrade onto one car
int fit(int64_t team, uint32_t upgrade, int car);       // car 0 or 1
int unfit(std::string_view request);                    // a fitted upgrade back off
int unfit(int64_t team, uint32_t upgrade, int car);
int cancel(std::string_view request);                   // research or development in progress, refunded
int cancel(int64_t team, uint32_t upgrade, int car = -1);
int reset(std::string_view request);                    // back to unresearched
int reset(int64_t team, uint32_t upgrade);

}
```

Call them on the game's flow thread: an events callback or `on_frame`. From another thread or with no career loaded a read is empty and a write `SWOFTY_ASSET_LATE`. A write is also `SWOFTY_ASSET_LATE` while a new My Team career is still being set up and has no player in it: write again at `career.hub`. `team` is `player` (the career's one human entrant's team) or a packed team key from `teams()`. A write answers `SWOFTY_ASSET_OK` when every upgrade it names reached the step, `SWOFTY_REFUSED` when one did not, and `SWOFTY_ASSET_INVALID` for a bad request; `last()` says why each upgrade stopped.

## Requests

```json
{"team": "player", "upgrade": 2528654595}
{"team": 31195136, "name": "om_xm_floor_edge_winglets", "days": 10}
{"team": "player", "all": true, "department": "powertrain"}
{"team": "player", "upgrade": 2528654595, "car": 0}
```

A request names one upgrade by its `upgrade` hash or its `name`, or every upgrade with `"all": true`, optionally in one `department`. In My Team each of the team's two cars has its own R&D tree, the same upgrades in each: `car` (0 or 1) picks one, and without it a request takes both. In Driver Career a team has one tree, car 0. The game researches and develops an upgrade for both cars together and fits it one car at a time, as ASSIGN UPGRADES does, so `fit` and `unfit` need `car`. `days` (0..365) is how long research or development runs; 0 or none finishes it now. Research and development do not charge resource points: use `swofty/my_team.hpp` for the wallet. An upgrade already in progress is cancelled and started again with the new length. `fit`, `unfit` and `cancel` take one upgrade on one car.

The R&D lifecycle is the career's. In My Team an upgrade is researched, then developed, then fitted: `research` stops at `pending_development`, `develop` at `pending_fitting`, and `fit` puts it on the car (`completed`). In Driver Career research is the only step and the game fits the upgrade itself, so `research` ends at `completed` and `develop`, `fit` and `unfit` are refused.

An upgrade does not move when the game would not move it either. The reasons in `last()`:

| reason | why |
|---|---|
| `prerequisites` | an earlier upgrade in its tree is not researched |
| `facility_locked` | it needs a higher facility level |
| `adaptation_pending` | the car is still adapting to a fitted upgrade |
| `needs_fitting` | it is developed and waits for `fit` |
| `lifecycle` | the step is not in this career's lifecycle |
| `dept_unsupported` | a Tyres upgrade without the Tyres addon, or a step the game refused for it |
| `game_refused` | the game's step ran and left the upgrade where it was |
| `invalid`, `no_state` | the upgrade is not part of this team's R&D |

## Upgrades

```json
{"team": 1, "team_stat": 0, "player": true, "mode": 2, "owner": 12910592, "day": 0,
 "lifecycle": "research_develop_fit",
 "upgrades": [{"upgrade": 2528654595, "car": 0, "name": "om_xm_front_wing_turning_vanes", "department": "aerodynamics",
               "department_id": 0, "state": "in_progress", "state_id": 2, "fitted": false, "start_day": 0, "end_day": 13,
               "progress": 0, "cost": 650, "days": 13, "develop_cost": 310000, "develop_days": 20,
               "facility_locked": false}]}
```

`state` is `unavailable`, `available`, `in_progress` (research), `pending_development`, `in_development`, `pending_fitting`, `completed` (fitted), `failed` or `invalid`. `start_day`, `end_day` and `progress` appear while research or development runs, in career days. `name` is the game's internal upgrade name. `cost` is the research cost in resource points and `develop_cost` the development cost in cash, `facility_level` the facility level the upgrade needs when it needs one, and `reason` why it cannot move now, as above. `department` is `aerodynamics`, `chassis`, `durability`, `powertrain` or `tyres`; Tyres upgrades are listed only when an addon such as the Tyres R&D addon has enabled them.

`teams()` lists each team with its key, `player`, `mode` (0 Driver Career, 1 or 2 My Team), `owner` and `counts` of its upgrades by state, both cars counted. A new My Team career lists 302 upgrades per team, 151 per car, and a Driver Career 151 per team; the rows marked `shared` come with the team's engine supplier.

## Testing

`swofty test shell` reads and writes them through the test agent: `read rnd.teams`, `read rnd.upgrades` (the player's team) or `read rnd.upgrades.<team key>`, `read rnd.last`, and `set rnd.research {"name":"om_xm_floor_edge_winglets"}` (`develop`, `fit`, `unfit`, `cancel` or `reset`, with the request as the value). A set answers with the touched upgrades after it.

## C table

`SwoftyCareerRnd` from the core export `SwoftyCoreCareerRnd` (standard library 1.11, experimental): `teams`, `upgrades`, `research`, `develop`, `fit`, `unfit`, `cancel`, `reset` and `last`. `swofty_api.h` describes each call.
