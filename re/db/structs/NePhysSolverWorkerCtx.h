// struct: NePhysSolverWorkerCtx
// subsystem: core
// size: 0x3e0 L2 decomp:re/decomp/144104910.c;xref:0x144104c51 (allocation in Ne_PhysWorld_ResizeWorkerContexts)
// notes: per-worker solver context, vtable 0x145a5a9b0 (+0x18 0x1440f4c70 reset, +0x38 0x1440f5320 and +0x40
// 0x1440f5900 the two callers of Ne_Phys_BuildContactRows). Ne_PhysMaterial_CombinePair's one-pair cache lives here;
// only CombinePair reads it (callers 0x1440f73d9, 0x1440f9be9, r8 = ctx+0x20 from 0x1440f71a4), and only the
// constructor and the +0x18 reset clear it. Zero cache_mat to force a recompute after a material write.
struct NePhysSolverWorkerCtx {
    /* 0x20 */ void *cache_mat[2];     // L2 decomp:re/decomp/1440f4c70.c;xref:0x144104caf,0x1440f4c7c,0x1440f71a4 the material record pair of the cached combined record (zeroed by the ctor and reset)
    /* 0x30 */ uint32_t cache_code;    // L2 decomp:re/decomp/1440f4c70.c;xref:0x144104cb4,0x1440f4c81 combined record code, 'MIXD' (0x4458494d); the combined record is inline from +0x30
    /* 0x80 */ void *world;            // L2 decomp:re/decomp/144104910.c;xref:0x144104c71 the owning NePhysInnerWorld
    /* 0x88 */ uint32_t index;         // L2 decomp:re/decomp/144104910.c;xref:0x144104c78 worker index
};
