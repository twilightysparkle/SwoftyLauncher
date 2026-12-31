// struct: DriverCustomisationSlot
// subsystem: live
// size: 0x10 L2 decomp:own disasm 0x14caf39fe-0x14caf3a02,0x142466b10-0x142466b22;xref:0x142466b10
// notes: One entry of DriverCustomisationSlots.
struct DriverCustomisationSlot {
    /* 0x008 */ DriverCustomisationRecord *record;           // L2 decomp:own disasm 0x142466a10;xref:0x142466b19 element index = look stat id; the Wear_Get_DriverCustomisation body returns [begin + id*16 + 8]; null for an empty slot
};
