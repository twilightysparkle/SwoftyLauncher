// struct: MessageCarEnteredPitLane
// subsystem: live
// size: 0x18
// notes: Bus message that calls the crew out, posted by vehicleEnterPitLaneLimitZoneInternal. Dropping it keeps the crew in the garage; post a kept one on the game thread and only while the car is still in the lane, or a crew comes out for a car that left.
struct MessageCarEnteredPitLane {
    /* 0x0000 */ void * vtable;                                       // L2 decomp:own disasm 0x1434d0340;xref:0x1434d076b,0x1434d0772 vt_Game_MessageCarEnteredPitLane
    /* 0x0008 */ uint64_t reserved;                                   // L2 decomp:own disasm 0x1434d0340;xref:0x1434d0762 0
    /* 0x0010 */ uint8_t car;                                         // L2 decomp:own disasm 0x1434d0340;xref:0x1434d0777 vehicle id
};
