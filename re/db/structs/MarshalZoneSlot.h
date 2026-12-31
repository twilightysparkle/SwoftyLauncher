// struct: MarshalZoneSlot
// subsystem: live
// size: 0x10 L2 decomp:own disasm 0x142cfb750-0x142cfb799 index zones_begin by shl 4, read +8 and count them by sar 4;xref:0x142cfb750
// notes: Slot of MarshalZoneMonitor.zones.
struct MarshalZoneSlot {
    /* 0x008 */ MarshalZone * zone;                          // L2 decomp:re/decomp/142cfaec0.c;xref:0x142cfb43c,0x142cfb5d6,0x142cfb758
};
