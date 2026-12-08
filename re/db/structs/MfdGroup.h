// struct: MfdGroup
// subsystem: live
// size: ?
// notes: A panel group of an MfdInstance. The UDP builder counts a group as open while both pointers below are set, and takes the panel index from the first group (null entries skipped) whose panel is set.
struct MfdGroup {
    /* 0x050 */ void *open_ref;  // L2 decomp:re/decomp/142cf9820.c;xref:0x142cfa401,0x142cfa481,0x142cfa521 null while the group is not open
    /* 0x060 */ MfdPanel *panel; // L2 decomp:re/decomp/142cf9820.c;xref:0x142cfa408,0x142cfa4b5,0x142cfa5d1 the panel the group shows; null while none
};
