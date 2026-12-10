// struct: GameRacingVehicles
// subsystem: game
// size: ?
// notes: the racing vehicles module, [CarLive+0xd8] (Car_BodyDamage_OnCollision: CarLive = [rec+0] at 0x144651427,
// module load 0x144651607). Game_RacingVehicles_Initialise 0x14463adc0 fills the fields below.
struct GameRacingVehicles {
    /* 0xe0 */ void *collision_vfx;    // L2 decomp:re/decomp/14463adc0.c;xref:0x14463c5a6 the CarCollisionVfx manager (0x3bf60 bytes, allocated 0x14463bb91)
    /* 0xe8 */ void *physics;          // L1 decomp:re/decomp/14463adc0.c;xref:0x14463b77d physics module (read only seen); its +0x30 is the NePhysMaterialLibrary
    /* 0x120 */ void *material_library; // L2 decomp:re/decomp/14463adc0.c;decomp:re/decomp/1446512c0.c;xref:0x14463b788,0x14465160e cached NePhysMaterialLibrary ([physics+0x30])
    /* 0x128 */ int32_t mechanics_ext; // L2 decomp:re/decomp/14463adc0.c;decomp:re/decomp/1446512c0.c;xref:0x14463b7d8,0x144651615 index of the MECHANICS extension entry (-1 if registration was refused); entry = [lib+0x10] + idx*0x18, entry+0 = block offset; MECHANICS damage scale at record + offset + 0x5c
};
