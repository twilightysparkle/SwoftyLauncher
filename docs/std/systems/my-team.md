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
std::optional<std::string> groups();                           // every data group a My Team career runs on
int adopt(std::string_view request);                           // {"team": ..., "teammate": ..., "driver": ...}
int adopt(const std::string &team, const std::string &teammate, const std::string &driver = {});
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

`team`, `teammate` and `driver` are stat ids or game database labels (`"ferrari"`, `"lewis_hamilton"`). The teammate is optional: without one the team's first listed driver stays. `driver` is optional too: the driver the player races as, who may be off the team. A career that starts in a past season uses it with a teamless teammate to give the adopted team that season's line-up (Progressive: Caterham 2014 races Kobayashi and Ericsson, not the stock grid team's drivers); the team's own drivers are released. A second `adopt` replaces the pending adoption.

## The data groups

`groups()` lists every career data group a My Team career can run on, so an addon that offers a choice of real teams (Existing Team) can register its tile for each one without hard-coding the list. It comes from the core export `SwoftyCoreMyTeamGroups` (`SwoftyMyTeamGroups`, version 1), separate from the My Team table.

```json
[{"group":"f1_career_2026","mode":"my_team_career_26","content":"game","owner":"","stock":true},
 {"group":"f1_career_2015","mode":"my_team_career_2015","content":"progressive_2015","owner":"swofty.progressive","stock":false}]
```

The stock career comes first, then each My Team content an addon registered with `content::add` (`careers` of `my_team` or both), in registration order. An addon's content is listed from its registration, whether or not the game has resolved its rows yet. Use the `group` with `grid_teams(group)`.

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

## Moving to another team

`switch_team` makes the player Team Principal of another team in a loaded My Team career (table version 2, so `switch_team` answers `nullopt` on an older core). It runs on the game's flow thread.

```cpp
auto r = mt::switch_team(ferrari_stat, mt::release_old);
if (r && r->ok)
    swofty::log("now at team %u, driving for driver %u", r->to_team, r->driver);
```

It moves the human identity (the entrant row's name, driver, vehicle, customisation and car number) to the destination team's non-human seat 0 (else 1), repoints the user to team owner maps (`+0x348`, `+0x3a8`) and hands the facilities `ai_auto` flag over: the old team goes back to the AI, the new one to the player. Everything keyed on a team stays with that team: bank, research points, R&D tree, facilities, sponsors, renown, and the cost cap. A move therefore changes the player's finances to the destination team's, and a move back returns to the old team's untouched ones. The destination's attributes are ensured and its unlocked sponsor offers are discovered and marked seen.

Any failure rolls the whole move back and returns the reason in `error` (`same_team`, `target_team_no_seat`, `entity_busy`, and so on).

`release_old` is for a team about to close: every row left on the old team is released to free agency afterwards, so a slot close finds no row of it. The release comes last and is not rolled back; a failed release is reported in `error` with `ok` still true.

A New Team (created, kind 1) player can move to a database team (kind 0). The created team is left owner-less and AI run, with its two rows, its facilities and its R&D tree: the grid keeps its team count. The reverse works the same way.

`offers` shows Team Principal offers in the game's own confirm popup, so it works with a pad and on a headless display.

```cpp
mt::Offers o;
o.title = "Team Principal offers";
o.forced = true;
o.offers = {{williams_stat, 0, "Williams", "a rebuild"}, {haas_stat, 0, "Haas", ""}};
uint32_t token = 0;
mt::offers(o, &token);
```

The offers come one at a time with the whole list in the text. The first button signs the offer on screen; the second goes on to the next. `forced` means there is no way out: the list comes round again until one is signed. A voluntary event ends on its last offer, whose second button is "Stay". An accepted offer calls `switch_team` with the event's `flags`; a failed move shows the reason and retries up to three times, then gives up. When the game cannot show the popup, a forced event signs its first offer. The outcome arrives as `my_team.offer_result` (switched, dismissed, failed or unavailable); every successful move, from `offers` or direct, fires `my_team.team_switched`.

## Reading the team

```cpp
if (auto t = mt::team(); t && t->adopted())
    swofty::log("My Team runs %s (%s)", t->label.c_str(), t->data_group.c_str());
```

`team()` answers for any loaded My Team career; `adopted()` is false for a created team.

## Limits

- Team HQ refuses its colours, badge, teamwear and car editors for an adopted team: the game edits only created teams.
- `SWOFTY_MYTEAM_ADOPT=0` turns adoption off. `SWOFTY_MYTEAM_BADGE=0` keeps the stock badge colours for an adopted team.
