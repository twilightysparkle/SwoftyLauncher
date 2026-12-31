// struct: CareerSeasonDates
// subsystem: career
// size: 0x10 L2 decomp:own disasm 0x14a4c4270-0x14a4c4277;xref:0x14a4c4273
// notes: one season of CareerTimeComponent's list.
struct CareerSeasonDates {
    /* 0x000 */ int64_t start;                           // L2 decomp:own disasm 0x14a4c428f-0x14a4c429d;xref:0x14111dd30,0x14a4c428f first day, Unix seconds
    /* 0x008 */ int64_t end;                             // L2 decomp:own disasm 0x14a4c4293-0x14a4c429d,0x145347970-0x145347989;xref:0x14a4c4293 last day, Unix seconds
};
