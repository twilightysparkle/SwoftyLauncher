// struct: MessageVehicleStatusRequest
// subsystem: live
// size: 0x18
// notes: Bus message asking for a car's result status; built on the stack by setLocalPlayersStatuses. Post it on the game thread; from another thread the handlers race the session, and outside a running session nothing checks the car.
struct MessageVehicleStatusRequest {
    /* 0x0000 */ void * vtable;                                       // L2 decomp:own disasm 0x142cea230;xref:0x142cea3a0,0x142cea3a7 vt_Game_MessageVehicleStatusRequest
    /* 0x0008 */ uint64_t reserved;                                   // L2 decomp:own disasm 0x142cea230;xref:0x142cea394 0
    /* 0x0010 */ uint8_t car;                                         // L2 decomp:own disasm 0x142cea230;xref:0x142cea374,0x142cea3af vehicle id
    /* 0x0011 */ uint8_t status;                                      // L2 decomp:own disasm 0x142cea230;xref:0x142cea32a,0x142cea380 result status
    /* 0x0012 */ uint8_t reason;                                      // L2 decomp:own disasm 0x142cea230;xref:0x142cea335,0x142cea384 result reason
    /* 0x0013 */ uint8_t set;                                         // L2 decomp:own disasm 0x142cea230;xref:0x142cea388 1 in the game's send
};
