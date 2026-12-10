---
title: Physics materials and props
description: The game's physics material records by code, the loose barrier props' activation impulse, ropes and chain joints, the rigid-body and joint templates props are built from, and the car collision effects' thresholds.
---

# Physics materials and props

`swofty/systems/physics.hpp` tunes what the game's physics reads when cars meet the track's furniture: the physics material records, the loose barrier props, the templates those props are built from and the collision effects. It is experimental. Each part stays unavailable until its knowledge-base rows have independent verify rows (see [Status](#status)). Every call is safe from any thread, and a value is a plain store the game reads on its next use. [When a setting takes effect](#when-a-setting-takes-effect) says when that is for each one.

## Materials

```cpp
#include <swofty/systems/physics.hpp>

namespace ph = swofty::physics;

ph::set(ph::material("SCON"), ph::MaterialField::restitution, 0.15f);
auto friction = ph::get(ph::material("SCON"), ph::MaterialField::friction);
ph::reset(ph::material("SCON"));
```

The game parses one library of physics materials, each a four-character code (`ASPH`, `SCON`, `SMET`, `TYRW`, `CARB`, `CARW` ...) and these fields:

| `MaterialField` | Range | What |
|---|---|---|
| `restitution` | 0 to 1 | bounce |
| `friction` | 0 to 10 | |
| `cfm` | 0 to 1 | constraint force mixing: how far a contact may give |
| `correction_velocity` | 0 to 100 | the most speed (m/s) the solver uses to push bodies apart |
| `min_bounce_velocity` | 0 to 100 | the slowest approach (m/s) that bounces |
| `soft_k_min`, `soft_s_min` | 0 to 1e7 | contact stiffness and damping at low speed |
| `soft_k_max`, `soft_s_max` | 0 to 1e7 | the same at `speed_for_max_softness` and above |
| `speed_for_max_softness` | 0 to 500 | m/s |
| `damage_scale` | 0 to 100 | multiplies the body damage a car takes from a hit on this material (stock 1) |

Contacts point at the library's records, so a write reaches the next contact with that material, on every track. A write lasts until the game quits or `reset`. After a write, the core clears the solver workers' cached material pairs at the end of the physics step, so a pair combined before the write does not keep its old values. The core reaches the library through the game's racing vehicles module, which it sees as the game starts it, or else through a car on track. Until then, calls answer `Result::late`.

The record layout is read at run time, never assumed: the record stride and the offset of the block that holds `damage_scale` depend on the extensions the game registers. When the game refuses that block, `damage_scale` answers `Result::late`.

The game counts a hit on a static wall five times as hard as the same hit on a moving body (a loose TecPro block, a tyre stack piece), whatever `damage_scale` says.

A contact takes the geometric mean of its two materials' fields, so softness reaches a contact only when both sides have it: soft barriers also need soft car materials (`CARB`, `CARW`).

The game's pair cache recomputes softness only when a side has `soft_k_min` or `soft_s_min` above zero; otherwise a contact keeps the softness of the pair before it. `set` refuses (`Result::invalid`) a write that would leave any softness field above zero on a record whose two minimums are zero, so set `soft_k_min` or `soft_s_min` first and clear them last. Once an addon has written softness, the core recomputes the softness of every pair neither side gates.

`reset` puts back the values the record had before the first write. An unknown code reads empty and writes `Result::invalid`.

## Pair overrides

```cpp
ph::set_pair(ph::material("TYRW"), ph::material("CARB"),
             ph::MaterialPair()
                 .set(ph::MaterialField::soft_k_min, 1.0e7f)
                 .set(ph::MaterialField::soft_s_min, 2.28e5f)
                 .set(ph::MaterialField::soft_k_max, 7.0e6f)
                 .set(ph::MaterialField::soft_s_max, 2.0e5f)
                 .set(ph::MaterialField::speed_for_max_softness, 25.0f));
ph::reset_pair(ph::material("TYRW"), ph::material("CARB"));
ph::reset_all_pairs();
```

A contact takes the geometric mean of its two materials, so softening one pair by its records softens every other pair those records meet: a soft car body record makes car-vs-car contacts soft too. A pair override sets the combined values for one pair of different materials, in either order, and leaves both records and every other pair alone. The fields set in the `MaterialPair` replace the combined ones; any field left out stays the game's mean. Any field but `damage_scale` can be set, with the ranges above.

- A new `set_pair` for a pair replaces its override whole. Up to 32 pairs; a 33rd answers `Result::refused`.
- The solver gets a set or a `reset_pair` from the end of the running physics step, when the core also clears the workers' cached pairs. `reset_all_pairs` takes effect at once.
- The overrides go when a session unloads, so set them for each session (on `car.built`, for example).
- `Result::invalid` for the same code twice, an unknown code or a value out of range, and `Result::late` as for `set`.
- An override with softness also turns on the core's softness fix for the pairs neither side gates, so no other pair inherits its spring.

## Loose barrier props

```cpp
ph::set(ph::Prop::tecpro, ph::BreakableField::activation_impulse, 1200.0f);
ph::set(ph::Prop::tyre_wall, ph::BreakableField::rope_length, 1.6f);
ph::set(ph::Prop::tecpro, ph::BreakableField::chain_linear_scale, 2.0f);
```

TecPro blocks and tyre walls are breakable props: each piece stands still until a contact's impulse passes its activation impulse, then comes loose on a rope from where it stood, and TecPro blocks stay chained to their neighbours.

| `BreakableField` | Stock | Range | Applied |
|---|---|---|---|
| `activation_impulse` | 200 | 1 to 1e6 | every TecPro and tyre wall piece of the session, at once |
| `rope_length` | 0.3 m TecPro, 1.0 m tyre walls | 0.05 to 10 | as a piece comes loose |
| `chain_linear_scale` | 1 | 0.1 to 10 | TecPro only, as a piece comes loose: the chain joints' travel |
| `chain_angular_scale` | 1 | 0.1 to 10 | the chain joints' rotation and twist limits |
| `chain_stiffness_scale` | 1 | 0.1 to 10 | the chain joints' rotation and twist stiffness |

0 puts the stock value back (for `activation_impulse`, the value each piece was built with).

## Templates

```cpp
ph::set("_rbTyreWall", ph::BodyField::max_linear_speed, 25.0f);
ph::set("_rbTyreWall", ph::BodyField::linear_damping, 0.2f);
ph::set("cDeformableTyreWallLateral", ph::JointField::break_linear_impulse, 4000.0f);
ph::reset_body("_rbTyreWall");
ph::reset_all_templates();
```

The game builds each loose prop's bodies and joints from named templates it parses once as it starts: rigid-body templates (`_rbTyreWall`, `_rbDRUB`, ...) and constraint templates (`cDeformableTyreWallLateral`, ...). A template caps how a loose piece can move: stock tyre walls and TecPro blocks may not go faster than 3 m/s or turn faster than 1 to 2 rad/s, so even a piece that comes loose barely moves.

| `BodyField` | Game name | Range |
|---|---|---|
| `max_linear_speed` | maxLinSpeed | 0.01 to 1.9e19 m/s (stock barriers 3; 1.8e19 is the game's "no limit") |
| `max_angular_speed_x`, `_y`, `_z` | maxAngVelX..Z | 0.01 to 1.9e19 rad/s |
| `linear_damping` | linDamping | 0 to 100 |
| `angular_damping_x`, `_y`, `_z` | angDamping | 0 to 100 |

| `JointField` | Game name | Range |
|---|---|---|
| `break_linear_impulse`, `break_angular_impulse` | breakLinearImpulse, breakAngularImpulse | 1 to 1.9e19 (stock 1.8e19: never breaks) |
| `rotation_limit`, `twist_limit` | rotationLimitAngle, twistLimitAngle | 0 to 3.1416 rad |
| `linear_limit_min_x` .. `_max_z` | linearLimitAABBMin, Max | -10 to 10 m |

- `set` writes the template at once and again as every session load starts. The game copies a template into each prop as it builds a session's track, so the props of the next session load take it; the props already on track keep what they were built with.
- `reset` (one field), `reset_body`, `reset_joint` and `reset_all_templates` put the stock values back the same way. The templates outlive sessions, so a set value stays until it is reset.
- Up to 32 templates; a 33rd answers `Result::refused`.
- `get` answers the set value, else the template's own.
- Before the game has parsed its templates, `get` answers `Result::late` and `set` keeps the value for the next session load (also `Result::late`).
- `Result::invalid` for a name the parsed templates do not have, a rigid-body name given a `JointField` or the other way round, or a value out of range.
- As a session load starts, the core logs each template field it wrote with the stock value, and any name it could not find.

## Collision effects

```cpp
ph::set(ph::CollisionVfx::scrape_speed, 2.0f);
ph::set(ph::CollisionVfx::scrape_cooldown, 0.25f);
```

`scrape_speed` (0 to 100 m/s, stock 1.0) is the slide speed a contact needs to show the scrape effect, and `scrape_cooldown` (0 to 10 s, stock 0.2) the time between one car's scrape effects. They are written to the game's collision effects manager when set. The game builds that manager with the stock values when it starts its racing vehicles module, and the core writes the set values into every manager it builds. Before the core has seen one built, a `get` answers `Result::late` and a `set` is kept for it.

## When a setting takes effect

| Setting | Takes effect |
|---|---|
| Material fields | at the next contact with that material, on any track, from the moment the call returns `ok` |
| `activation_impulse` | at once, for every TecPro and tyre wall piece of the loaded session, and for every piece parsed later. The game reads it on every contact and writes it only as it builds a piece, so the order of the track load and `car.built` does not matter. Plastic and polystyrene props copy theirs at build time and are not covered |
| `rope_length`, chain scales | when a piece comes loose: the game builds its rope and chain joints at that moment, so a set reaches the next piece hit, mid-session included |
| Collision effects | at once, and again whenever the game builds its effects manager |
| Pair overrides | from the end of the running physics step, until `reset_pair`, `reset_all_pairs` or the session unloads |
| Templates | at the next session load: the game copies them into the props as it builds the track. The core writes them when set and again as `StateLoadSession` enters; a set made later than that, in a `flow.state` handler for that state included, reaches the session after |

Not offered: prop masses (they come from the shapes' density, not the templates) and the loose-piece pool sizes (60 TecPro, 10 others), which are code constants.

## Barrier log

The core logs what the loose barrier props do, so a test run shows whether a track has any and what woke them:

- As a session starts (`StateSession` entering), a `[physics] breakable props parsed for this session` line: how many TecPro, tyre wall and other breakable props the track built and the activation impulse each kind holds now, then one line for each of the first 40 TecPro and tyre wall props with its name and world position, and one line per other prop name with its count.
- Each piece that comes loose, for the first 20 of a session: its name, position and the activation impulse it needs, with the contact impulse that woke it and the two materials of that contact.
- As the session ends (`StateSession` exiting), one line with the contacts on breakable props and the hardest of them against the impulse its prop needed, how many pieces came loose, and how many rope and chain joints the game made and the core rewrote.


## State

```cpp
float v;
switch (ph::get(ph::material("SCON"), ph::MaterialField::friction, v)) {
case ph::Result::ok: /* v holds the value */ break;
case ph::Result::late: /* on, but nothing to read yet this session */ break;
case ph::Result::unavailable: /* off in this core */ break;
default: /* invalid: an unknown code or field */ break;
}
```

`physics::state(Part)` answers `Result::ok` when a part works now, `Result::late` when it is on but has nothing to work on yet (the library not reachable, no effects manager built), and `Result::unavailable` when the core has it off. The getters that take an `out` value return the same `Result`; the ones that return `std::optional` stay for code that only needs the value.

## Status

| Part | State |
|---|---|
| `Part::materials` | on: the module's library pointer, the library's world, the record array (base, count, stride), the solver workers' pair caches and `Ne_PhysMaterial_CombinePair` have independent agrees. The array's own pointer in the inner world is partial for want of a writer; every reader goes through it |
| `Part::damage_scale` | on: the module's MECHANICS index and the library's extension entries have independent agrees |
| `Part::ropes` | on: `site_Game_Breakable_RopeJointCreate_A` and `_B` and the descriptor's rest length and rope flag |
| `Part::chains` | on: `site_Game_Breakable_ChainJointCreate` and the descriptor's limit and stiffness fields |
| `Part::activation` | on: `Game_Breakable_ParseActivation` (`int (void *comp, void *props)`, comp+0xe8) |
| `Part::pairs` | on with the materials: the overrides apply in the `Ne_PhysMaterial_CombinePair` hook and clear the same pair caches |
| `Part::collision_vfx` | on: the manager is taken from `Game_RacingVehicles_Initialise`'s module after it returns, and its two fields have independent agrees |
| `Part::templates` | off until the template library's vector and names (`PhysicsTemplateLibrary.templates`) have an independent verify row: the library is taken from `Game_Read_PhysicsWorldConfig`'s module after it returns, the field offsets have agrees from both template parsers and the prop builder, and a template's kind is checked against its class before any write |

`physics::available()` is true once any part is on, and a part that is off answers `Result::unavailable`. At boot the core logs what each part still needs in a `[physics] ... off: needs ...` line, and a `[physics] physics operations armed: ...` line with every part's state.
