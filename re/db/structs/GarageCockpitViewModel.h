// struct: GarageCockpitViewModel
// subsystem: game
// size: ?
// notes: The garage cockpit's view model (vtable 0x145739830; command handler Game_GarageCockpitViewModel_OnCommandRaised
// at cell 0x145739880, bind Game_GarageCockpitViewModel_VSlot13 at cell 0x145739898). The bind stores the local player's
// vehicle from Sess_Get_PlayerVehicleIndex([0x146044988], 0), and the handler posts that byte as the vehicle (+0x10) of
// MessageRequestVehicleExitGarage (vt 0x145751730) for its garage leaves. Same offsets on Steam 26566308: the handler
// (0x141bc6d30) reads byte [rsi+0x2f0] into the exit request at 0x141bc740a and 0x141bc7445. Added by the garage leave
// fix at L1 for the owner to raise.
struct GarageCockpitViewModel {
    /* 0x2c0 */ PitLaneSystem *pit_lane;       // L1 decomp:re/decomp/141bc0940.c;xref:0x141bc0a54,0x141bc0c3e Game_GarageCockpitViewModel_Refresh reads the player's pit state [[vm+0x2c0]+0x68+vehicle*0x10]+4 for vehicle < 0x1b
    /* 0x2f0 */ uint8_t player_vehicle;        // L1 decomp:re/decomp/141bc2910.c;decomp:re/decomp/141bc5130.c;xref:0x141bc30f6,0x141bc580a,0x141bc5845 written by the bind from Sess_Get_PlayerVehicleIndex(ctx, 0) (0xff none); the handler puts it in the exit request's +0x10 with request 1 (0x141bc580a) or 0 (0x141bc5845)
};
