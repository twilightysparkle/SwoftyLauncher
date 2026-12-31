// struct: VehicleTyreComponent
// subsystem: live
// size: ?
// notes: Per-vehicle tyre component (TyreSystem +0x110 vector, Halo V). Slot table and fitted set as read by Sess_Tyre_ShowFittedSet. Compound visual ids: Halo reads the visual record behind the slot (+0x10).
struct VehicleTyreComponent {
    /* 0x0020 */ CarPhysicsRecord *physics;                // L2 decomp:own capstone disasm 0x142ea2300-0x142ea2a82,0x142e90b80-0x142e91562;xref:0x142ea25ea,0x142e90c17 the vehicle's chassis-runtime component; [physics+0x58] is the CarLive, whose +0x580 SuspensionSystem holds the four CarWheels (0x142ea25fc, 0x142ea264e, 0x142ea2655; 0x142e90c24, 0x142e90c31, 0x142e90c39)
    /* 0x9950 */ int32_t fitted_compound;                             // L2 decomp:own disasm 0x142ea2300;xref:0x142ea25be,0x142ea25e3 compound of the fitted set, a copy of the current stint written by the tyre fit; do not write
    /* 0x9954 */ uint8_t fitted_set;                                  // L2 decomp:own disasm 0x142ea2300;xref:0x142ea25c7,0x142ea2a18 index of the fitted set in its compound group
    /* 0x9bc0 */ void * compound_class;                      // L2 decomp:re/decomp/142ea2a90.c;xref:0x142ea2acb,0x142ea2add,0x142ea2b85 the cached class the slot table was built for
    /* 0x9bd0 */ TyreSlot slots[5];                          // L2 decomp:re/decomp/142ea2a90.c;xref:0x142ea2aba stride 0x18: u32 option, +8 physical, +0x10 visual compound record
    /* 0x9c48 */ uint64_t slot_count;                        // L2 decomp:re/decomp/142ea2a90.c;xref:0x142ea2aec,0x142e9ebb1 at most 5; read and written as a qword (osd-vf V8955-V8962)
    /* 0x9c50 */ void * built_for;                           // L2 decomp:re/decomp/142ea2a90.c;xref:0x142ea2ad2
    /* 0x9c58 */ void * built;                               // L2 decomp:re/decomp/142ea2a90.c;xref:0x142ea2ac1,0x142e9ebce a pointer (stored by the rebuild tail, 0 when the class is null); 0 means the table is rebuilt first (0x142e9e6c0 per the caller)
    /* 0x9c68 */ TyreAllocation * allocation;                         // L2 decomp:own disasm 0x142d01e10;xref:0x142d01eb3,0x142e91a93 the car's tyre sets for the weekend; null until assigned
    /* 0x9c70 */ int32_t next_compound;                               // L2 decomp:own disasm 0x14178d720,0x142e94040;xref:0x14178d836,0x142e94106,0x142e94240 compound to fit at the next stop, -1 none; write it on the game thread only and together with next_set, the car takes it when it enters the pit lane; a write from another thread can give a compound with the wrong set
    /* 0x9c74 */ uint8_t next_set;                                    // L2 decomp:own disasm 0x14178d720;xref:0x14178d83d index of the next set in its compound group; write it with next_compound on the game thread; the writer seen stores 0 for an index past the group's count, what the reader does with such a value is not established
    /* 0x9c90 */ uint8_t * set_begin;                        // L2 decomp:re/decomp/142ea2a90.c;xref:0x142e94c13,0x142e901b9,0x142d00d16 0x78-byte set records (span / 0x78 at 0x142e94c13; agreed osd-vf V8959)
    /* 0x9c98 */ uint8_t * set_end;                          // L2 decomp:re/decomp/142ea2a90.c;xref:0x142ea2af3 the fitted set option is the dword at set_end - 0x6c
};
