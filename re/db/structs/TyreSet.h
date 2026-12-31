// struct: TyreSet
// subsystem: live
// size: 0x6c L2 decomp:own disasm 0x142e8c2cb reserves count*0x6c, 0x142e8c9de and 0x142e8ca50 index the sets by imul 0x6c, 0x142e8c9cc-0x142e8c9d3 counts them as (end-begin)/0x6c;xref:0x142e8c2cb
// notes: One tyre set of a car's allocation. The set's index is its position in its group.
struct TyreSet {
    /* 0x0000 */ uint32_t tag;                                        // L2 decomp:own disasm 0x142e88630;xref:0x142e8866e session tag the set is kept for, 0 for any
    /* 0x0004 */ int32_t compound;                                    // L2 decomp:own disasm 0x141f98480,0x141f98250;xref:0x141f984c7,0x141f982a6 indexes the compound tables
    /* 0x0009 */ uint8_t flags;                                       // L2 decomp:own disasm 0x142e917a0,0x141f98250;xref:0x142e91af0,0x141f9826f,0x142e8865b bit 0 set is not usable, bit 1 the saved copy of bit 0 that a restore puts back, bit 3 also excludes the set; a write changes which sets the pit menu and the AI may take
};
