// struct: GarageSystem
// subsystem: game
// size: ?
// notes: cxx=GarageSystem, vtable 0x1457b9bc0 (Steam 26566308 0x1457bbd00), registry key k_Live_GarageSystemKey. The garage
// return thunk's body (0x14d958ba0), Game_GarageSystem_VSlot17 (0x142a40800) and Game_Garage_ReturnVehicleToGarage read the
// entry vector. Added by rf-b1 (red flags std lib) at L1 for the owner to raise.
struct GarageSystem {
    /* 0x000 */ void **vtable;                 // L2 decomp:re/decomp/142b0c930.c;xref:0x1457b9bc0 slot 0 Game_GarageSystem_GetTypeRecord 0x142b0c930 returns k_Live_GarageSystemKey
    /* 0x1f8 */ GarageEntry **entries;         // L2 decomp:re/decomp/14d958ba0.c;decomp:re/decomp/142a40800.c;xref:0x14d958cc0,0x142a40908 one pointer per garage entry (a team's garage)
    /* 0x200 */ GarageEntry **entries_end;     // L2 decomp:re/decomp/14d958ba0.c;decomp:re/decomp/142a40800.c;xref:0x14d958cc7,0x142a4090f
};
