// struct: AssistProfile
// subsystem: live
// size: ?
// notes: The player's assist settings: one int per assist id at +0x210 + id * 4 (Game_DifficultySystem_RebuildAssists 0x142423a20).
struct AssistProfile {
    /* 0x238 */ int32_t gearbox_assist; // L2 decomp:re/decomp/142cf9820.c;xref:0x142cfa5fe,0x142cfa62e assist id 10; 2 is Manual with Suggested Gear, the only value the builder sends m_suggestedGear for (else 0)
};
