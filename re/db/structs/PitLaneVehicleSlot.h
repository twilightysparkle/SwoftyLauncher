// struct: PitLaneVehicleSlot
// subsystem: live
// size: 0x10 L2 decomp:own disasm 0x1434b829c-0x1434b82a0, 0x1434b75c6-0x1434b75ca and 0x1434b4d60-0x1434b4d64 index the slots at +0x938 by shl 4;xref:0x1434b829c
// notes: 16-byte slot of PitLaneTrack.vehicle_slots; the second qword is not read by the readers this lane covers.
struct PitLaneVehicleSlot {
    /* 0x000 */ PitLaneVehicle *lane;                        // L2 decomp:re/decomp/142cfd6c0.c;xref:0x142cfe2cb,0x142cfe384 loaded and dereferenced at +0x103
};
