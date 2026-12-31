// struct: TeamSlot
// subsystem: live
// size: 0x10 L2 decomp:own disasm 0x1417600e5-0x1417600f9 count TeamSlots by sar 4 and read element +8 after shl 4;xref:0x1417600e5
// notes: One entry of TeamSlots.
struct TeamSlot {
    /* 0x008 */ TeamRecord *record;                          // L2 decomp:re/decomp/141760020.c;xref:0x1417600f9 element index = team word >> 16
};
