// struct: CarCollisionVfx
// subsystem: car
// size: 0x3bf60 L2 decomp:re/decomp/14463adc0.c;xref:0x14463bb91 (allocation in Game_RacingVehicles_Initialise)
// notes: the collision VFX manager, [[CarLive+0xd8]+0xe0] (stored 0x14463c5a6). +0x5a0..+0x5ac are copied once
// from .rdata 0x145bf6850 (1.0, 0.2, 2.2, 0.17) at 0x14463bc2b; no other store into a manager of this type was
// found. Read by Car_CollisionVfx_OnContact 0x144707cf0.
struct CarCollisionVfx {
    /* 0x5a0 */ float scrape_threshold; // L2 decomp:re/decomp/14463adc0.c;decomp:re/decomp/144705380.c;xref:0x14463bc33,0x1447058f8 tangential slide speed above which a scrape effect is spawned (stock 1.0)
    /* 0x5a4 */ float scrape_cooldown;  // L2 decomp:re/decomp/14463adc0.c;decomp:re/decomp/144705380.c;xref:0x14463bc33 seconds between scrape effects per car slot (stock 0.2), against the clock +0x5dc
    /* 0x24757 */ uint8_t scrape_enabled; // L2 decomp:re/decomp/14463adc0.c;decomp:re/decomp/144705380.c;xref:0x14463c644 gate for the scrape path; +0x24755..+0x24757 all set to 1 at init
};
