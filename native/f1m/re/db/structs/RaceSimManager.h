// struct: URaceSimManager (/Script/RaceSim.RaceSimManager)
// subsystem: race
// size: 0xa132f0 L2 static:GetPrivateStaticClassBody args at 0x21c19e0
// notes: the race simulation state; the car array is not reflected. Find the instance through GUObjectArray by class.
struct URaceSimManager {
    /* 0x000 */ UObject base;
    /* 0x140 */ void *simTask;        // L2 static:StepSecond 0x2271fc0 kicks it every sim second
    /* 0x148 */ int32_t stepSnapshot; // L2 static:StepSecond xchg's the sim second into it
    /* 0x1b0 */ RaceSession *session; // L2 static:SetupCars 0x2282470; car count byte at session+0x5d60c
    /* 0x24c */ uint32_t
        sessionFlags; // L1 static:pit release handler refuses while bit 0x100 is set (red flag / session hold, meaning unproven)
    /* 0x290 */ RaceSimTeam teams[]; // L1 static:stride 0x38 (s10_stride.py)
    /* 0x770 */ uint8_t driverCommands
        []
        [0x50]; // L2 static:GetDriverCommands 0x227bfe0: per car, +0x1 lift&coast, +0x3 pace, +0x5 ERS, +0x7 attack, +0x9 defend, +0xb clear air, +0xd avoid kerbs, +0xf ERS overtake, +0x19 allow team-mate past
    /* 0x95bc00 */ RaceSimCar cars[];    // L2 static:imul 0x10d8 + 0x95bc00 at 0x227142f and SetupCars 0x2282470
    /* 0x972e98 */ RaceSimCar *carPtr[]; // L2 static:SetupCars stores &cars[i] here
    /* 0x99abf0 */ ACarActor *carActors
        [22]; // L2 static:AudioContextManager_AudioGetCarData 0x1421d53e0 reads [sim+0x99abf0+id*8] for id < 22 (site race.read.car_actor_array); null past the car count (re)
    /* 0x99aca8 */ uint8_t playerTeam; // L2 static:SetupCars is_player_team = (car>>1) == playerTeam
    /* 0x99af1c */ float simSecond;    // L2 static:StepSecond adds 1.0 per step
    /* 0x99af24 */ float subSecond;    // L2 static:Tick 0x2298950 accumulates it and steps when a second is due
    /* 0xa045c0 */ uint8_t
        sessionType; // L1 static:DriverCommandPaceChange / SelectedTyreChanged / FuelLoadChange compare it with 5 (value meanings not mapped)
    /* 0xa129dc */ int32_t timeScaleLayerCount; // L1 static:SetLayerTimeScale 0x228e150 compares against it
};
