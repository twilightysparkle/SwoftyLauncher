// struct: TyreAllocationGroup
// subsystem: live
// size: 0x28
// notes: The sets of one compound.
struct TyreAllocationGroup {
    /* 0x0000 */ int32_t compound;                                    // L2 decomp:own disasm 0x14178d720;xref:0x14178d80d the value next_compound takes
    /* 0x0010 */ TyreSet * sets_begin;                                // L2 decomp:own disasm 0x142d01e10,0x142e917a0;xref:0x142d0204f,0x142e91ad9 never resize
    /* 0x0018 */ TyreSet * sets_end;                                  // L2 decomp:own disasm 0x142d01e10,0x142e917a0;xref:0x142d02043,0x142e91add never write
};
