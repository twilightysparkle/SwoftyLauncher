// struct: EnginePartHolder
// subsystem: career
// size: 0x48 L2 decomp:own disasm 0x1411c95fc,0x1411ccb32 alloc(0x48, 0x10);xref:0x1411c95fc,0x1411ccb32
// notes: the units of one part for one driver. It owns its units: never copy it by value.
struct EnginePartHolder {
    /* 0x008 */ EnginePartUnit *units_begin;             // L2 decomp:own disasm 0x1411d8ae0 loader;xref:0x1411d8b9f,0x1411c905a the units, 0x10 bytes each
    /* 0x010 */ EnginePartUnit *units_end;               // L2 decomp:own disasm 0x1411d8ae0 loader;xref:0x1411d8bf4 end of the units
    /* 0x020 */ uint64_t pending_index;                  // L2 decomp:own disasm 0x1411d5740-0x1411d5757;xref:0x1411d5740 the unit a pending change selects
    /* 0x028 */ uint32_t pending_change;                 // L2 decomp:own disasm 0x1411d5720-0x1411d5799;xref:0x1411d5779,0x1411d577c 0 none, 1 a new unit is to be added, 2 a unit is to be selected; leave the part alone while not 0
    /* 0x030 */ uint64_t fitted_index;                   // L2 decomp:own disasm 0x1411cf930-0x1411cf990,0x1411c9040-0x1411c9070;xref:0x1411cf978 index of the fitted unit
    /* 0x03c */ float min_wear_per_lap;                  // L2 decomp:own disasm 0x1411d19bf-0x1411d1a43;xref:0x1411d1a0a lowest wear a lap adds
    /* 0x040 */ float max_wear_per_lap;                  // L2 decomp:own disasm 0x1411d19bf-0x1411d1a43;xref:0x1411d1a05 highest wear a lap adds
};
