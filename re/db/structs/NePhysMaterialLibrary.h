// struct: NePhysMaterialLibrary
// subsystem: core
// size: ? (header built in Game_Read_PhysicsWorldConfig 0x144457cc5-0x144457d28, capacity 10, entries 0xf0 bytes)
// notes: the physics material library. It is the physics module's +0x30 (Game_RacingVehicles_Initialise reads
// [[module+0xe8]+0x30] at 0x14463b77d-0x14463b784 and caches it at module+0x120, 0x14463b788). Records live in
// NePhysMaterialArray [[[lib+0x28]+8]+0x28] (0x1440bf000-0x1440bf008, 0x142f06740-0x142f06748).
struct NePhysMaterialLibrary {
    /* 0x00 */ uint32_t ext_capacity;  // L2 decomp:re/decomp/144457220.c;decomp:re/decomp/14463adc0.c;xref:0x144457ccd,0x14463b79d extension entry capacity (count < capacity before a registration)
    /* 0x04 */ uint32_t ext_count;     // L2 decomp:re/decomp/14463adc0.c;xref:0x14463b79a,0x14463b7b0 extension entries registered; a registration takes index = count and stores count+1
    /* 0x08 */ uint64_t ext_bytes;     // L2 decomp:re/decomp/14463adc0.c;xref:0x144457d28,0x14463b7c5,0x14463b7d1,0x1440bf503 bytes of extension blocks so far; the new entry's block offset is ext_bytes + 0x50, then ext_bytes grows by the block size (MECHANICS 0x80)
    /* 0x10 */ void *ext_entries;      // L2 decomp:re/decomp/144457220.c;decomp:re/decomp/14463adc0.c;xref:0x144457ce5,0x14463b7a4,0x14463b7cd,0x14465161b 0x18-byte entries: +0 block offset in a material record, +8/+0x10 parse/copy callbacks
    /* 0x18 */ uint8_t parsed;         // L2 decomp:re/decomp/1440bee90.c;decomp:re/decomp/14463adc0.c;xref:0x1440bf4e2,0x14463b794 set once materials are parsed; blocks new extensions (registration skipped, index -1)
    /* 0x28 */ void *world;            // L2 decomp:re/decomp/144457220.c;xref:0x144457cc9,0x1440bf000,0x142f06740 physics world 1 (module+0x20 at construction); [world+8] is the inner world (NePhysInnerWorld)
};
