---
title: Element keys
description: The stock elements of F1 Manager 2024's interface that a ui.element record can hide, replace or overlay, by key, with the screen each is on and the area an overlay draws in.
---

# Element keys

A [`ui.element`](/f1-manager-2024/registries/ui-element) record names a stock element by its key. Swofty Std knows on which screen each one is, how to find it, how to hide it, and where a replacement goes. An overlay draws in the element's [area](/f1-manager-2024/runtime/ui#areas).

| Key | Screen | Overlay area | What it is |
|---|---|---|---|
| `race.timing_tower` | race view | `weekend.left` | The live standings tower, with the lap counter at its top |
| `race.lap_counter` | race view | `weekend.top-left` | LAP n / N above the timing tower in the race and the sprint, with the flag strip under it |
| `race.session_timer` | race view | `weekend.top-left` | The time left above the timing tower in practice and qualifying (the same stock element as race.lap_counter, which it is in the race) |
| `race.flag_banner` | race view | `weekend.top` | The safety car, virtual safety car and red flag pop-ups together; std.race.session.flag says which flag it is. race.safety_car_banner and race.red_flag_banner are each one of them and win over it |
| `race.safety_car_banner` | race view | `weekend.top` | The safety car and virtual safety car pop-up |
| `race.red_flag_banner` | race view | `weekend.top` | The red flag pop-up |
| `race.drs_banner` | race view | `weekend.top` | The DRS enabled / disabled pop-up |
| `race.track_banner` | race view | `weekend.top` | The track conditions pop-up |
| `race.fastest_lap` | race view | `weekend.top` | The fastest lap pop-up, which the game shows only when one of the player's drivers sets the session's fastest lap. For every new fastest lap, use `overlay` and the `fastest-lap` event |
| `race.penalty_banner` | race view | `weekend.top` | The penalty pop-up |
| `race.chequered_banner` | race view | `weekend.top` | The chequered flag pop-up |
| `race.winner_banner` | race view | `weekend.top` | The pop-up for the winner as the session ends |
| `race.last_lap_banner` | race view | `weekend.top` | The last lap pop-up |
| `race.start_banner` | race view | `weekend.top` | The lights-out pop-up |
| `race.pit_card` | race view | `weekend.left` | The pit stop time card in the left column |
| `race.team_radio` | race view | `weekend.bottom` | The team radio message box (also in the strategy screens). Dilemma choices stay with the game's own panel |
| `race.results` | race view | `weekend.center` | The results table after practice, qualifying, sprint and race, and in the session overview |
| `race.starting_grid` | race view | `weekend.center` | The starting grid table in the session overview |
| `race.intro_banner` | race view | `weekend.top` | The round / circuit banner in the weekend cinematics |
| `race.weather` | race view | `weekend.right` | Time of day, air temperature and weather in the race view panel |
| `race.track_conditions` | race view | `weekend.right` | Track temperature, water, rubber and grip in the race view panel |
| `race.minimap` | race view | `weekend.right` | The live track map in the race view panel |
| `race.sim_speed` | race view | `weekend.top` | The pause / speed indicator shown when the sim speed changes |
| `menu.news` | main menu | `menu.right` | The news / DLC carousel on the right of the main menu |

<!-- TODO(docs): generated from the uicore lane's catalogue, games/f1_manager_24/core/std/elements.js (51356a712; places and the safety car, red flag, winner and last lap banners d6d1ac4f9); regenerate when it changes. -->

New keys come in later 1.x versions. A record with a key that isn't in the catalogue is left out, and the log says `there is no stock element <key>`.
