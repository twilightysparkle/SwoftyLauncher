// struct: DriverCustomisationSetRef
// subsystem: live
// size: 0x10 L2 decomp:own disasm 0x14caf39ce-0x14caf39d5;xref:0x14caf39d5
// notes: One look table reference of EntrantsSystem.look_sets: {allocator, slots}, the same shape as DriverSetRef.
struct DriverCustomisationSetRef {
    /* 0x008 */ DriverCustomisationSlots *slots;             // L2 decomp:own disasm 0x14246fde0,0x142466a10;xref:0x14246fe19,0x142466acb,0x142466ad3 loaded from system+0x298+domain*0x10; null for an unbuilt table (checked)
};
