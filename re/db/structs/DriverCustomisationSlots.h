// struct: DriverCustomisationSlots
// subsystem: live
// size: ?
// notes: Vector of 0x10-byte {allocator, DriverCustomisationRecord *} entries indexed by the look stat id (the u16 at +2 of a packed look ref).
struct DriverCustomisationSlots {
    /* 0x008 */ DriverCustomisationSlot *begin;              // L2 decomp:own disasm 0x142466a10;xref:0x142466af1 Wear_Load_DriverCustomisations walks begin..end in 0x10 steps
    /* 0x010 */ DriverCustomisationSlot *end;                // L2 decomp:own disasm 0x142466a10;xref:0x142466af5 the Wear_Get_DriverCustomisation body checks id < (end - begin) >> 4 before reading
};
