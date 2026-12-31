// struct: EnginePartRef
// subsystem: career
// size: 0x10 L2 decomp:own disasm 0x1411d574c-0x1411d5757;xref:0x1411d5750
// notes: one {allocator, holder} entry of EnginePartsRecord.parts. Read holder only and never copy or write an entry.
struct EnginePartRef {
    /* 0x008 */ EnginePartHolder *holder;                // L2 decomp:own disasm 0x1411ccb28-0x1411ccc11;xref:0x1411ccb32 the holder, or 0; the 8 bytes before it are the entry's allocator
};
