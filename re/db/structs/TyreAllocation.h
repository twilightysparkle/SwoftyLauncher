// struct: TyreAllocation
// subsystem: live
// size: ?
// notes: A car's tyre sets grouped by compound, at most five groups.
struct TyreAllocation {
    /* 0x0010 */ TyreAllocationGroup groups[5];                       // L2 decomp:own disasm 0x142d01e10,0x142e8cab0;xref:0x142d01f58,0x142e8cb11 stride 0x28
    /* 0x00d8 */ uint64_t group_count;                                // L2 decomp:own disasm 0x142d01e10,0x142e8cab0;xref:0x142d01ff8,0x142e8cb15 never write
};
