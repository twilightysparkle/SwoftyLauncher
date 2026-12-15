// struct: ACarActor (/Script/RaceSim.CarActor), one per race car in the race world
// subsystem: race
// size: unknown (reflected properties go to 0xa98; Tick reads +0xb90) L1 static
// notes: find them through the sim: URaceSimManager+0x99abf0 holds ACarActor*[22] indexed by sim car id
//   (AudioContextManager_AudioGetCarData 0x1421d53e0, site race.read.car_actor_array). Slots past the car count are null.
//   CarActor_Tick (0x142237280, vtable override) calls CarActor_UpdateCarData (0x142203c90) first, which fills CarData
//   every frame while the race world runs; it skips the update while [sim+0xa045c0] == 5 (session type).
struct ACarActor {
    /* 0x000 */ AActor base;
    /* 0x480 */ uint8_t SimCarID;   // L2 static:reflection (ByteProperty SimCarID); the sim car index, = the slot in sim+0x99abf0
    /* 0x490 */ FCarData CarData;   // L2 static:reflection (StructProperty CarData, /Script/RaceSim.CarData, 0x430 bytes)
    /* 0x8c0 */ TArray WheelActors; // L2 static:reflection
    /* 0x8d0 */ UObject *RaceSimConstData; // L2 static:reflection
    /* 0x940 */ URaceSimManager
        *sim; // L2 static:CarActor_UpdateCarData reads the sim clock (+0x99af24) and session type (+0xa045c0) through it
};
