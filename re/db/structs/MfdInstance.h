// struct: MfdInstance
// subsystem: live
// size: ?
// notes: One MFD of GameMfdSystem (osd_mfd for the player, osd_mfd's second-player twin, and the others Hud_GameMfdSystem_Request_PanelSwitch names). Its groups vector holds the panel groups Game_Mfd_Open opens by group hash.
struct MfdInstance {
    /* 0x068 */ MfdGroup **groups_begin; // L2 decomp:re/decomp/142cf9820.c;xref:0x142cfa3e0,0x142cfa458,0x142cfa500 pointer vector; null entries are skipped (0x142cfa3fc)
    /* 0x070 */ MfdGroup **groups_end;   // L2 decomp:re/decomp/142cf9820.c;xref:0x142cfa3e4,0x142cfa45c,0x142cfa504
    /* 0x0a0 */ MfdName *name;           // L2 decomp:re/decomp/142cf9820.c;xref:0x142cfa40f,0x142cfa443,0x142cfa52f may be null (0x142cfa416); its hash says which MFD this is
};
