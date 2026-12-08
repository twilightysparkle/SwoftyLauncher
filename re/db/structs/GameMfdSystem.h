// struct: GameMfdSystem
// subsystem: live
// size: ?
// notes: Registry key 0x146079ae8 (k_Live_GameMfdSystemKey), vtable vt_Game_GameMfdSystem 0x1457bd660. The UDP state's resolver 0x142cf5c00 keeps it at +0xd2b0 (0x142cf5fa5), and Game_TelemetryUdp_UpdateRace 0x142cf9820 reads m_mfdPanelIndex from it (0x142cfa395..0x142cfa5e9): the first instance whose name hash is osd_mfd (0x77c8bd01; the second player's 0x7acaf3a6) with an open group gives the index of the panel of its first group that has one, and 0xff when no such instance is open. The same instructions on Steam 26566308 (0x142cfc925) and in the EA 1.0.145 and older EA dumps.
struct GameMfdSystem {
    /* 0x098 */ MfdInstance **instances_begin; // L2 decomp:re/decomp/142cf9820.c;xref:0x142cfa39c,0x142cfa4ce pointer vector of the MFD instances; the builder walks begin to end, entries non-null
    /* 0x0a0 */ MfdInstance **instances_end;   // L2 decomp:re/decomp/142cf9820.c;xref:0x142cfa3a3,0x142cfa4d5
};
