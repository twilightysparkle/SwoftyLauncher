---
title: My Team
description: Start a My Team career with a real grid team instead of a created one, and read the loaded career's team. Experimental, standard library 1.11.
---

# My Team

Run a real grid team in My Team: the player owns and drives for that team, with its own car, livery, name and badge, next to one of its two real drivers. The other real driver leaves the grid the way the game releases a driver. Nothing changes for a My Team career that creates its own team.

## The header

```cpp
#include <swofty/my_team.hpp>

namespace swofty::career::my_team {

struct Team {
    uint32_t stat, kind;                 // the team's stat id; kind 0 = a game database team, 1 = created
    uint32_t vehicle_stat, vehicle_kind;
    uint32_t flags;                      // existing: an adopted grid team
    std::string data_group, label, name;
    bool adopted() const;
};

bool available();
std::optional<Team> team();                                    // the loaded My Team career's team
std::optional<std::string> grid_teams(const std::string &data_group);   // the teams a career can adopt
int adopt(std::string_view request);                           // {"team": ..., "teammate": ...}
int adopt(const std::string &team, const std::string &teammate);
std::optional<std::string> adoption();                         // pending, applied or loaded
bool clear_adoption();

namespace events {
struct Adopted {                                               // my_team.adopted (notify)
    uint32_t size, payload_version;
    uint32_t team;
    const char *data_group;
};
}

}
```

`team` and `teammate` are stat ids or game database labels (`"ferrari"`, `"lewis_hamilton"`). The teammate is optional: without one the team's first listed driver stays.

## The teams on offer

```cpp
namespace mt = swofty::career::my_team;

auto teams = mt::grid_teams("f1_career_2025");
```

```json
[{"team":1,"label":"ferrari","name":"Ferrari","drivers":[{"driver":9,"label":"charles_leclerc","name":"Charles Leclerc"},
                                                       {"driver":7,"label":"lewis_hamilton","name":"Lewis Hamilton"}]}, ...]
```

The list is the career's season grid (the first list its entrant list references: `f1_2025`, `f1_2026`), with the game's names in the current language.

## Adopting a team

Call `adopt()` from the handler of a wizard choice's pick, such as `my_team.team_picked`. Outside a pick it returns `SWOFTY_ASSET_LATE`.

```cpp
if (mt::adopt("ferrari", "lewis_hamilton") != SWOFTY_ASSET_OK)
    swofty::log("no adoption: %s", mt::available() ? "unknown team or driver" : "this build has no My Team support");
```

```json
// adoption() while the wizard runs
{"team":1,"team_label":"ferrari","teammate":7,"teammate_label":"lewis_hamilton","data_group":"f1_career_2025","state":"pending"}
```

The adoption belongs to the career being created in that wizard run, for the data group the wizard was opened with, and holds while the wizard holds the pick. A new content tile press, Back past the team icons step or another pick on that step drops it, and the career creates its own team. It ends when that career loads, or with `clear_adoption()`.

## What changes

- **The team.** The game builds the career with the adopted team as the player's team, the way it builds one of its own icon teams: the owner, the sponsor, R&D, facilities and standings all key on the real team. My Team 2025 goes through the game's team icons; My Team 2026 has none, so the game adds its created team as usual and the career takes the adopted team in its place.
- **The line-up.** The player races as the team's race driver who is not the picked teammate (the seat 0 driver when no teammate is picked), in the team's car, livery and badge. The teammate and the reserves stay; only a market driver the game added is released.
- **Money.** The career starts as a stock start with the same picks does: it signs the title sponsor the Corporate screen offers first (signing bonus, weekly payment and seasonal goal), and the bank charges the power unit deal for the team's own engine. The team pays no signing bonus for its own drivers, who are already under contract; drivers it signs later pay one as usual. The sponsor does not repaint the team: the real drivers keep their own suits and helmets. Weekly, the team pays its real drivers' salaries and its facilities' running costs.
- **The world.** An adopted career's sessions load the stock world (10 garages in 2025, 11 in 2026), not the 12-garage My Team world, so no garage is empty.
- **The Team HQ.** The setup made while the adoption is pending takes the team's colours, team wear colours and livery colours from the game database, so the HQ stripes, flags and teamwear follow the real team. The career's badge on the HQ building and lobby takes the team's colours: its background the team's colours, and its emblem the team colour that stands out most against the primary wall (at least 3:1, else white or black) with the next best for its other half. The team's logo (`#overrides.teams.driver_select_team_logos.<team>`) can't be drawn there, because a render badge layer takes badge textures, not UI slices, so the emblem shape is the career's own. The colours are only lent to the badge while the game sets it up, so the save keeps its badge. The badge keys off the core's adopted state, so a reload shows it without the addon.
- **Saves.** The career's team is the game database team. The created car, and in 2026 the created team, stay in the save unused. A loaded career is recognised as adopted from its own entrants, so it loads and plays without the addon that adopted it.

```text
[myteam] adopt armed: a My Team career can run a real grid team
[myteam] adopt: f1_career_2025 career takes ferrari through the team icon path
[myteam] adopt: ferrari signs title sponsor ... (...), the first of the ... the Corporate screen offers (signing bonus ...)
[myteam] adopt: lined up, ferrari rows: [player ... veh ...] [lewis_hamilton veh ...]
[myteam] world: ferrari is adopted; the career setup's team layers (...) are dropped so its sessions load the stock world
```

## Reading the team

```cpp
if (auto t = mt::team(); t && t->adopted())
    swofty::log("My Team runs %s (%s)", t->label.c_str(), t->data_group.c_str());
```

`team()` answers for any loaded My Team career; `adopted()` is false for a created team.

## Limits

- Team HQ refuses its colours, badge, teamwear and car editors for an adopted team: the game edits only created teams.
- `SWOFTY_MYTEAM_ADOPT=0` turns adoption off. `SWOFTY_MYTEAM_BADGE=0` keeps the stock badge colours for an adopted team.
