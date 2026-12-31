// struct: EnginePartsRecord
// subsystem: career
// size: 0xa60 L2 decomp:own disasm 0x1411d5720-0x1411d5731;xref:0x1411d5720
// notes: one driver's power unit and gearbox parts in EngineManagementComponent.
struct EnginePartsRecord {
    /* 0x000 */ uint32_t driver;                         // L2 decomp:own disasm 0x1411d1560-0x1411d1600;xref:0x1411d1560 driver key
    /* 0x004 */ uint32_t team;                           // L2 decomp:own disasm 0x1411d6fdc save writer, 0x1411d79b0 loader;xref:0x1411d6fdc team key
    /* 0x010 */ EnginePartRef parts[7];                  // L2 decomp:own disasm 0x1411ccb28-0x1411ccc11,0x1411d5bb4-0x1411d5bbf;xref:0x1411ccb28,0x1411cf964 the seven parts
};
