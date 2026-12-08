// struct: MfdName
// subsystem: live
// size: ?
// notes: The name of an MfdInstance: its first u32 is the djb2 hash of the MFD's name.
struct MfdName {
    /* 0x000 */ uint32_t hash; // L2 decomp:re/decomp/142cf9820.c;xref:0x142cfa41b,0x142cfa44f,0x142cfa53b;imm:0x77c8bd01 compared with djb2("osd_mfd") for the player and 0x7acaf3a6 for the second player
};
