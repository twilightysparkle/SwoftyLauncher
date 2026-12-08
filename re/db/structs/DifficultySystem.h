// struct: DifficultySystem
// subsystem: live
// size: ?
// notes: vt_Game_DifficultySystem 0x1457891c0, registry key 0x14606ecf8 (k_Live_DifficultySystemKey). The UDP state's resolver 0x142cf5c00 keeps it at +0xd2b8 (0x142cf5fbd). Game_TelemetryUdp_UpdateRace reads the gearbox assist from its profile (0x142cfa5ec..0x142cfa62e); when +0x128 is set it clamps the value to the {min, max} a virtual call (+0x268, assist id 10) returns, which no memory read can repeat.
struct DifficultySystem {
    /* 0x030 */ AssistProfile *profile; // L2 decomp:re/decomp/142cf9820.c;decomp:re/decomp/142423a20.c;xref:0x142cfa5f3 the player's assist settings; Game_DifficultySystem_RebuildAssists 0x142423a20 reads the same ints from it
};
