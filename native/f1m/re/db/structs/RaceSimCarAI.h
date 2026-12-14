// struct: URaceSimCarAI (/Script/RaceSim.RaceSimCarAI)
// subsystem: race
// size: 0xa0 L2 static:GetPrivateStaticClassBody args at 0x21b2240
struct URaceSimCarAI {
    /* 0x000 */ UObject base;
    /* 0x088 */ uint8_t mode;        // L1 static:RaceSimCarAI_Init 0x22634b0 sets 3 for player cars
    /* 0x09a */ uint8_t controlType; // L2 static:RaceSimCarAI_Init: 0 player (controller 1/2), 2 AI
    /* 0x09c */ uint8_t aiTrait;     // L1 static:random 0..n for AI, 1 for player
};
