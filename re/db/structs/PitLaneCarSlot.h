// struct: PitLaneCarSlot
// subsystem: live
// size: 0x10 L2 decomp:own disasm 0x1434b829c and 0x1434b82b3-0x1434b82ba index the system's car slots at +0x68 by shl 4;xref:0x1434b829c
// notes: 16-byte slot of PitLaneSystem.car_slots.
struct PitLaneCarSlot {
    /* 0x000 */ PitLaneCarState * state;                     // L2 decomp:re/decomp/142cfd6c0.c;xref:0x142cfd73e,0x142cfd7fa,0x142cfd85d;decomp:re/decomp/140813ee0.c
};
