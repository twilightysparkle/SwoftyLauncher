// struct: DriverSlot
// subsystem: live
// size: 0x10 L2 decomp:own disasm 0x14c970d31-0x14c970d42 count DriverSlots by sar 4 and read element +8 after shl 4, 0x142463c40 steps add 0x10;xref:0x14c970d31
// notes: One entry of DriverSlots.
struct DriverSlot {
    /* 0x008 */ DriverRecord *record;                        // L2 decomp:re/decomp/142f28c10.c;decomp:re/decomp/14246ddd0.c;xref:0x14c970d42 element index = driver stat id; the Ent_Get_Driver body returns [begin + id*16 + 8]
};
