---
title: Handling values explained
description: The units and stock numbers of a handling file in F1 25, for the engine, fuel mixes, ERS, brakes, tyre wear and front wing damage.
---

# Handling values explained

This page helps you choose numbers for a car's **handling file** (`.vtf`): what a value is measured in, what the game's own cars have, and which values belong together. To change them, use a [handling record](/std/systems/car-physics#handling-records) or a [live layer](/std/systems/car-physics#changing-a-car-live).

::: warning Not tested in game
The stock numbers come from the game's 2025 and 2026 handling files. Rules marked "code" were read from the game's code (1.0.141). Test a change before you publish it.
:::

## Engine

`RevsPowerSpline` is the power in **watts** against the engine speed in **radians per second**. Two conversions help:

```text
rpm = rad/s x 9.549
PS  = W / 735.5
```

| Value | 2025 Ferrari | The same in rpm and PS |
|---|---|---|
| Highest power | 550,060 W at 1,191.5 rad/s | 748 PS at 11,378 rpm |
| `IdleRotationRate` | 418.9 rad/s | 4,000 rpm |
| `LimiterRotationRate` | 1,371.8 rad/s | 13,100 rpm |

This is the combustion engine alone. The electric power comes on top.

For another engine, start from its real power and engine speed and convert both. A power curve usually needs a value for the engine speeds above the peak too, up to the limiter.

## Fuel mixes

A car has four mixes, `Lean`, `Standard`, `Rich` and `Max`, each with its own factor for power and for fuel:

| Season | What the mixes change |
|---|---|
| 2025 | Only `Lean` differs: 0.7 of the fuel and 0.9 of the power |
| 2026 | `Lean`, `Rich` and `Max` are 1. The difference between the engine makers is in `Standard` alone |

These are the `Standard` factors of 2026:

| Engine | `FuelPowerScaleStandard` | `FuelBurnScaleStandard` |
|---|---|---|
| Mercedes | 1.023 | 0.978 |
| Red Bull Ford | 1.018 | 0.983 |
| Ferrari, Haas, Aston Martin and Cadillac | 1 | 1 |
| Audi | 0.988 | 1.01 |

By these numbers a 2026 car with a Mercedes engine has about 2 % less power in `Rich` than in `Standard`, and an Audi about 1 % more. To keep the difference between the makers in every mix, write the same two factors into all four.

## ERS

| Value | 2025 | 2026 |
|---|---|---|
| `MaxDeployPower` | 126.3 kW | 350 kW |
| `EnergyStoreCapacity` | 4 MJ | 4 MJ |
| MGU-H efficiency | 0.95 | 0 |

`DerateStartSpeed` belongs to a mode, in metres per second. The 2026 cars have 75, or 270 km/h, and 100, or 360 km/h, in the overtake mode.

Don't set `MaxDeployPower` to 0: the battery in the HUD then shows -2147483648 % (seen in game). For a car without ERS, [remove the section](/std/systems/car-physics#removing-a-section) instead.

## Mass

`Mass` in `Chassis` is the car without fuel. On the grid a car of 803 kg with 13.2 kg of fuel had 816.2 kg. This one was measured in game.

## Brakes

`BrakeFront` and `BrakeRear` are the torques in Nm at a brake bias in the middle: 3,105 and 2,295 on a 2025 car. Towards the ends of the bias range the game blends into a second pair of values, whose names end in `Forwards` and `Backwards`, and it multiplies the result by the brake pressure (code). Change all three pairs together, or the bias slider changes the total braking force too.

## Tyre wear

The wear of each step is a product (code):

```text
rate x UpgradeWearFactor x temperature factor x wetness factor x sliding work
```

The rate lies between the compound's `WearRateMin` and `WearRateMax` and depends on the tyre pressure. AI cars have one more factor, which the player's car doesn't have, so the two can wear at different speeds on the same tyre.

## Front wing damage

A hit adds damage to the left or the right side of the wing. `SideDetachScale` (stock 0.5) belongs to one side, `FullDetachScale` (stock 1) to both sides together. Each piece of the wing comes off at its own share of that value (code):

| Piece of the model | Comes off at |
|---|---|
| `frontwing_fl_01`, `frontwing_fr_01` | 0.25 x `SideDetachScale` on its side |
| `frontwing_fl_02`, `frontwing_fr_02`, `frontwingmoving_fl`, `frontwingmoving_fr` | 0.5 x `SideDetachScale` on its side |
| `frontflap_fl`, `frontflap_fr` | 0.75 x `SideDetachScale` on its side |
| `frontfin_fr` | 0.6 x `FullDetachScale` of both sides |
| `frontfin_fl` | 0.75 x `FullDetachScale` of both sides |
| `frontspoiler_fm` | 1 x `FullDetachScale` of both sides |

At the full `FullDetachScale` everything comes off. The names are nodes of the car's model, so a car of your own needs nodes with these names to lose the same pieces.

A car whose model has no front wing collects this damage too, and the AI drives to the pits for it (seen in game). See [Damage without a wing](/reference/mods/car-model-faults#damage-without-a-wing).

## Handling version

`HandlingVersion` in `Chassis` tells the game which year's rules a car follows. `handling2025` is a car of this game, and a file without a version counts as the oldest one. A car older than `handling2024` leaves out the extra grip loss at speed and in the wet, `SpeedDownslopeFactor` and `WetnessDownslopeFactor` (code). So a car taken from an older game can drive differently for that reason alone.

## See also

- [Car physics and handling](/std/systems/car-physics) for the ways to change these values.
- [Damage and mistake tables](/reference/gamedb/damage-tables) and [Tyre tables](/reference/gamedb/tyre-tables) for what the game database adds.
- [AI](/std/systems/ai) for how the AI drives the car.
