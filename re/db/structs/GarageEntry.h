// struct: GarageEntry
// subsystem: game
// size: ?
// notes: One team's garage in GarageSystem.entries, the `entry` Game_Garage_ReturnVehicleToGarage takes. Each holder slot
// points at a holder whose first qword is the car (CarLive): the thunk body (0x14d958ba0) picks the entry whose
// **(entry+0x58) or **(entry+0x68) has CarLive.vehicle_id (+0xe8) equal to the vehicle. Added by rf-b1 at L1.
struct GarageEntry {
    /* 0x058 */ CarLive **car_a;               // L2 decomp:re/decomp/14d958ba0.c;decomp:re/decomp/142a40800.c;xref:0x14d958cec,0x142a4094a holder of the first car; *holder = CarLive*
    /* 0x068 */ CarLive **car_b;               // L2 decomp:re/decomp/14d958ba0.c;decomp:re/decomp/142a40800.c;xref:0x14d958d01,0x142a40970 holder of the second car
};
