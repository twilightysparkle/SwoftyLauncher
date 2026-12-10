// struct: NePhysInnerWorld
// subsystem: core
// size: 0xfa0
// notes: the inner physics world R = [world+8] (NePhysMaterialLibrary.world). Only the fields the barrier work
// reads are listed.
struct NePhysInnerWorld {
    /* 0x08 */ uint32_t worker_count;  // L2 decomp:re/decomp/144104910.c;xref:0x144104afe,0x144104b8b,0x144104bca number of solver worker contexts
    /* 0x20 */ void **workers;         // L2 decomp:re/decomp/144104910.c;xref:0x144104b2a,0x144104b70,0x144104be6 array of NePhysSolverWorkerCtx pointers, worker_count long
    /* 0x28 */ void *materials;        // L2 decomp:re/decomp/1440c3940.c;decomp:re/decomp/1440cfc90.c;xref:0x1440c3e9f,0x1440bf008,0x142f06748,0x1440cfde3,0x1440caefa NePhysMaterialArray, allocated (0x28 bytes, zeroed, +0 = this world) and stored by Ne_PhysWorld_InitFromConfig right after the 0xfa0 world (0x1440c3e6e-0x1440c3e9f)
};
