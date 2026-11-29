---
title: Movement
description: Content.Movement for how chefs handle. A level-wide movement, a floor surface the editor places, or a pickup that boosts the chef who grabs it.
---

# Movement

```csharp
Content.Movement("hot-sauce")
    .Name("Hot Sauce")
    .Icon("icons/hot-sauce.png")
    .Pickup(5f, "models/hot-sauce.obj", "textures/hot-sauce.png", 2f)
    .Respawn(12f)
    .Speed(1.6f)
    .DashCooldown(0.5f)
    .Glow("#ff3a1a")
    .PlayAnimation("salsa-dance");

Content.Movement("salsa-spill")
    .Name("Salsa Spill")
    .Surface("#e2563f", "textures/salsa-spill.png")
    .Grip(0.15f)
    .Speed(1.1f);

Content.Movement("low-gravity")
    .Name("Low Gravity")
    .LevelWide()
    .DashPower(1.8f)
    .Acceleration(0.6f);
```

A chef who runs into the bottle runs 60% faster and dashes twice as often for five seconds, glowing red; the bottle comes back after twelve. Chefs slide on the salsa spill. A level that picks Low Gravity as its movement gives every chef long dashes for the whole level.

## MovementBuilder

```csharp
public sealed class MovementBuilder
{
    public MovementBuilder Name(string name);
    public MovementBuilder Icon(string png);
    public MovementBuilder LevelWide();                          // the default
    public MovementBuilder Surface(string tint = null, string png = null);
    public MovementBuilder Pickup(float seconds, string obj = null, string png = null, float scale = 1f);
    public MovementBuilder Respawn(float seconds);               // 1 to 600, 10 by default
    public MovementBuilder Speed(float multiplier);
    public MovementBuilder Acceleration(float multiplier);
    public MovementBuilder Grip(float multiplier);
    public MovementBuilder DashPower(float multiplier);
    public MovementBuilder DashCooldown(float multiplier);
    public MovementBuilder Glow(string hex);
    public MovementBuilder PlayAnimation(string animation);
}
```

- `LevelWide`: the level editor's **Movement** setting lists it; every chef has it from the start to the end of the level.
- `Surface`: a floor tile the editor places, tinted or textured. Chefs on it have the movement.
- `Pickup`: an item the editor places, a model or a red capsule, spinning over a ring in its `Glow` colour. The chef who touches it has the movement for `seconds` (0.5 to 120); it hides for `Respawn` seconds while its ring grows back. `scale` sizes the model: make it about as big as a kitchen ingredient or larger, so it reads at gameplay zoom (the hot-sauce bottle is 0.3 across and 0.85 tall at scale 2).
- Multipliers are against the game's own handling: 1 is unchanged, 0.05 to 10. `Speed` is running speed, `Acceleration` how quickly chefs turn, `DashPower` how far a dash goes, `DashCooldown` below 1 dashes more often.
- `Grip`: below 1 slides like the game's ice. A pickup's or level's grip applies off the game's own surfaces; on ice the ice wins.
- Several at once multiply: a hot-sauce chef on a salsa spill runs 1.6 × 1.1 as fast.
- `Glow`: the chef glows this colour while it applies, and a pickup's ring is this colour (else its tint, else yellow). `PlayAnimation`: an [animation](./content-animations) to play when it applies.

Each machine moves its own chefs, so movement needs no syncing online: every player sees the same surfaces and pickups.
