// struct: RaceSimCar (one block of URaceSimManager::cars)
// subsystem: race
// size: 0x10d8 L2 static:imul 0x10d8 everywhere the cars are indexed
// notes: only the fields proven statically; the rest of race.read's per-car list needs a runtime diff of blocks across sim seconds
struct RaceSimCar {
    /* 0x710 */ uint8_t index;        // L2 static:RaceSimCar_Init 0x225bc40
    /* 0x7f5 */ uint8_t releaseBlock; // L1 static:pit release handler refuses while != 0
    /* 0x804 */ uint8_t team;         // L2 static:RaceSimCar_Init stores index>>1
    /* 0x805 */ uint8_t index2;       // L2 static:RaceSimCar_Init
    /* 0x806 */ uint8_t
        controller; // L2 static:RaceSimCar_Init from RaceSim_ControllerForCar: 1/2 player team driver 1/2, 3/4 AI team driver 1/2
    /* 0x1038 */ void *sessionData; // L1 static:RaceSimCar_Init copies session+0x5d610
};
