---
title: Contacts and impulses
description: Car-vs-world contacts as the game's contact modifier passes them to the solver, impulses an addon adds to a car at the end of the physics step, and a scale for the damage each hit does.
---

# Contacts and impulses

`swofty/systems/contacts.hpp` reads every contact between a car and anything that is not a car, adds impulses to a car, and scales the damage each damage system takes from a hit. It is experimental. Each part stays unavailable until its knowledge-base rows have independent verify rows (see [Status](#status)).

## Contacts

```cpp
#include <swofty/systems/contacts.hpp>

namespace ct = swofty::contacts;

std::atomic<uint32_t> concrete_hits[32];

void on_contact(void *, const ct::WorldContact *c)
{
    if (c->material == ct::material("SCON") && c->car < 32)
        concrete_hits[c->car].fetch_add(1, std::memory_order_relaxed);
}

ct::Subscription sub = ct::on_world_contact("my.addon", &on_contact);
```

The game passes every contact with a car's body (`CARB`) or wheel (`CARW`) on one side to its contact modifier, `Car_Contact_ModifyVehicle`, before its solver resolves it. The core reads the record where that function returns and calls each handler with:

| Field | What |
|---|---|
| `car`, `handle` | the car's vehicle id and its `CarLive` |
| `material` | the other side's physics material code: `SCON`, `SMET`, `TYRW`, `DRUB`, `CAR_` (a loose car part) ... |
| `part` | the car's own: `CARB` or `CARW` |
| `point` | world space |
| `normal` | world space, unit length, pointing from the other side toward the car |
| `velocity` | the car's velocity at the point minus the other side's; static track counts as still |
| `centre`, `arm` | the car's world centre of mass, and `point - centre` |
| `inverse_mass`, `inverse_inertia` | the car body's, as the game's own impulse function reads them (the inertia is world space, three rows) |
| `effective_mass` | the mass the car presents at the point along the normal: `1 / (inverse_mass + (arm x normal) . inverse_inertia (arm x normal))` |

The game's record holds its normal from one side into the other, and either side can be the car. The core turns it so it always points toward the car: an impulse of `+k * normal` at `point` pushes the car away from what it hit. With `effective_mass`, the impulse that changes the closing speed along the normal by `dv` is `effective_mass * dv`, so a handler never needs to read the car's body itself.

A car-vs-car contact is not passed, nor one the game drops before its solver (a dropped loose piece, for example). At most eight handlers subscribe at once. `on_world_contact` returns an empty `Subscription` for a ninth, and destroying the `Subscription` unsubscribes.

A handler runs on the game's physics job threads, several at once, and a crash can bring thousands of contacts a second. Keep it leaf code: no locks, allocations, logging or settings reads. Keep per-car state in fixed arrays indexed by `car`, and copy settings into atomics when they change.

## Impulses

```cpp
const float j[3] = {-800.0f, 0.0f, 0.0f};   // N s, world space
ct::add_impulse(c->car, c->handle, j, {c->point[0], c->point[1], c->point[2]});
```

`add_impulse` queues an impulse on the car's rigid body at a world point. The core applies it with the game's `Ne_PhysBody_ApplyImpulse` once the running physics step ends (`Ne_PhysUpdateStage_FinishStepNotifyBodies`). The next step integrates it, and no body is written while a step works on it. It is safe from any thread, a contact handler included.

- `Result::invalid`: a value that is not finite, or an impulse over 2e5 N s.
- `Result::refused`: 512 impulses already wait for the step's end.
- An impulse is dropped if its car has left its slot by the step's end, or if its point is more than 10 m from the car's centre of mass.

## Damage hits

```cpp
float soften_walls(void *, const ct::DamageHit *h)
{
    if (h->material == ct::material("TYRW"))
        return 0.5f;
    return 1.0f;
}

ct::DamageSubscription dmg = ct::on_damage("my.addon", &soften_walls);
```

Every car-vs-world hit goes to each of the car's damage systems through the game's per-system collision callbacks. A handler sees each one and returns a scale for the damage that system takes from it. The hit carries:

| Field | What |
|---|---|
| `car` | the vehicle id |
| `system` | `SWOFTY_DAMAGE_FRONT_WING`, `_SUSPENSION` or `_BODY` |
| `material`, `part` | the other side's material code (0 when the game gives none) and the car's own |
| `impulse` | the normal impulse the game computed for the hit |
| `point`, `normal` | world space; the normal is the game's, unit length, from the other side toward the car |
| `velocity` | the car's velocity at the point (the other side counts as still; a loose prop moves at most a few m/s) |

Each system's damage is linear in the impulse (the speed along the normal only sets how much of it the suspension takes), so the core scales the impulse that system reads and puts the game's value back after it. The effects, force feedback and camera listeners keep the game's impulse. The front wing also adds its overflow to the front suspension, scaled with the wing's own hit. Several handlers multiply. Each result, and the product, is held to 0 to 10, and a result that is not finite counts as 1. Handlers run on the same threads under the same rules as contact handlers, at most eight at once. Car-vs-car hits are not passed.

## State

`contacts::state(Part)` says whether a part works in this core: `Result::ok`, or `Result::unavailable` when the core has it off. A part is off when a KB row it needs has no independent verify row, or when a binding does not resolve. These parts never answer `Result::late`: a handler simply sees nothing until a car is on track. `contacts::available()` is true once any part is on.

## Status

| Part | State |
|---|---|
| `Part::contacts` | on: the exit site, the last-record slot, the record's flags, sides, tags, point and normal, the collider chains, and the body's velocities, centre and inverse mass have independent agrees |
| `Part::impulses` | on: `Ne_PhysBody_ApplyImpulse`, `Ne_PhysUpdateStage_FinishStepNotifyBodies` and the body's centre and handle have independent agrees |
| `Part::damage` | on (front wing and body): `Car_Collision_Dispatch`, its info record's normal and impulse, `Car_BodyDamage_OnCollision` and `Car_FrontWing_OnCollision` have independent agrees |
| `Part::suspension_damage` | on: `Car_SuspensionDamage_OnCollision`, its multiplier and its four wheel accumulators have independent agrees |

A part that is off answers `Result::unavailable`. At boot the core logs what each part still needs in a `[physics] ... off: needs ...` line, and a `[physics] physics operations armed: ...` line with every part's state.
