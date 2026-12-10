// struct: NePhysMaterialArray
// subsystem: core
// size: 0x28 L2 decomp:re/decomp/1440c3940.c;xref:0x1440c3e6e (allocation in Ne_PhysWorld_InitFromConfig)
// notes: the material record array, [NePhysInnerWorld+0x28] = [[[lib+0x28]+8]+0x28]. Record i = base + i*stride;
// record +0 is the u32 4-char code, +0x40 the contact-modify callback, extension blocks from +0x50 (offsets in
// NePhysMaterialLibrary.ext_entries). Geoms and track tiles hold record addresses taken from here at creation
// (Ne_PhysShape_InitConvexDefaults 0x1440cfde3-0x1440cff62, tiles 0x1440caefa-0x1440caf2e); a contact's tags[] are
// those pointers (Ne_PhysContact_Init_Body 0x152fa2227-0x152fa22b4), so a write to a record is seen by later contacts.
struct NePhysMaterialArray {
    /* 0x00 */ void *world;            // L2 decomp:re/decomp/1440c3940.c;decomp:re/decomp/1440bee90.c;xref:0x1440c3e81 the owning NePhysInnerWorld; ParseMaterials allocates the records through its +0x118 allocator
    /* 0x08 */ void *base;             // L2 decomp:re/decomp/1440bee90.c;decomp:re/decomp/1440cfc90.c;xref:0x1440bf543,0x1440bf014,0x142f0675d,0x1440cfdf4,0x1440caf09 first record; also the fallback record for an unknown code
    /* 0x10 */ uint32_t count;         // L2 decomp:re/decomp/1440bee90.c;decomp:re/decomp/1440cfc90.c;xref:0x1440bf524,0x1440bf018,0x142f06756,0x1440cfdf8,0x1440caf0d number of records
    /* 0x18 */ uint64_t stride;        // L2 decomp:re/decomp/1440bee90.c;decomp:re/decomp/1440cfc90.c;xref:0x1440bf520,0x1440bf00f,0x142f06770,0x1440cfe01,0x1440caf14 record stride in bytes, set by Ne_Phys_ParseMaterials to align16(lib.ext_bytes + 0x50); read it, do not hard-code
    /* 0x20 */ uint8_t ready;          // L2 decomp:re/decomp/1440bee90.c;decomp:re/decomp/1440cfc90.c;xref:0x1440bf51c,0x1440bf025,0x1440cfde7,0x1440caefe records allocated; 0 makes lookups return null
};
