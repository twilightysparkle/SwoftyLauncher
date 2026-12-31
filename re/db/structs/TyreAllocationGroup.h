// struct: TyreAllocationGroup
// subsystem: live
// size: 0x28 L2 decomp:own disasm 0x142e8c97e-0x142e8c982 and 0x142e8c9b7-0x142e8c9bb index the groups by i*5*8, 0x142e8f130 steps add 0x28;xref:0x142e8c97e
// notes: The sets of one compound.
struct TyreAllocationGroup {
    /* 0x0000 */ int32_t compound;                                    // L2 decomp:own disasm 0x14178d720;xref:0x14178d80d the value next_compound takes
    /* 0x0010 */ TyreSet * sets_begin;                                // L2 decomp:own disasm 0x142d01e10,0x142e917a0;xref:0x142d0204f,0x142e91ad9 never resize
    /* 0x0018 */ TyreSet * sets_end;                                  // L2 decomp:own disasm 0x142d01e10,0x142e917a0;xref:0x142d02043,0x142e91add never write
};
