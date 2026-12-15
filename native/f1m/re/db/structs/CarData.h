// struct: FCarData (/Script/RaceSim.CarData), the per-car race state ACarActor keeps at +0x490
// subsystem: race
// size: 0x430 L2 static:the next ACarActor property (WheelActors) is at +0x8c0; reflected part ends at 0x3be
// notes: every offset below is the reflected property offset (ObjectDump of the running game, ref/ObjectDump.txt,
//   UE4SS 3.0.1, Steam 1.11.0), so L2 static:reflection. CarActor_UpdateCarData (0x142203c90) writes it every frame
//   from the sim. FVector/FQuat are UE5 doubles; position is world cm. Enums are 1 byte (values from the usmap).
//   [1] = mp first drop (race.read.fields), [2] = second drop. The level is raised to L3 by a box read-back in
//   notes/re.md "race.read.fields" (verify.tsv rows).
struct FCarData {
    /* 0x000 */ FQuat Orientation;                                       // L2 static:reflection [1]
    /* 0x020 */ FVector Forward;                                         // L2 static:reflection [1]
    /* 0x038 */ FVector position;                                        // L2 static:reflection [1]
    /* 0x050 */ float Fuel;                                              // L2 static:reflection [2]
    /* 0x054 */ float FuelDelta;                                         // L2 static:reflection [2]
    /* 0x058 */ bool FuelDeltaValid;                                     // L2 static:reflection
    /* 0x05c */ int32_t RPM;                                             // L2 static:reflection
    /* 0x060 */ int32_t SpeedKPH;                                        // L2 static:reflection [1]
    /* 0x068 */ FVector VelocityKPH;                                     // L2 static:reflection [1]
    /* 0x080 */ uint8_t /* EAccelerationState */ AccelerationState;      // L2 static:reflection
    /* 0x081 */ uint8_t /* EAccelerationState */ AudioAccelerationState; // L2 static:reflection
    /* 0x084 */ float AudioAccelerationRate;                             // L2 static:reflection
    /* 0x088 */ int32_t BrakeTemp;                                       // L2 static:reflection
    /* 0x08c */ int32_t EngineTemp;                                      // L2 static:reflection
    /* 0x090 */ uint8_t EngineTempState;                                 // L2 static:reflection
    /* 0x091 */ uint8_t /* EDRSState */ DRSState;                        // L2 static:reflection
    /* 0x094 */ int32_t Gear;                                            // L2 static:reflection
    /* 0x098 */ int32_t RacePos;                                         // L2 static:reflection [1]
    /* 0x09c */ int32_t LapCount;                                        // L2 static:reflection [1]
    /* 0x0a0 */ int32_t CurrentCornerNum;                                // L2 static:reflection
    /* 0x0a4 */ int32_t CurrentTrackNode;                                // L2 static:reflection
    /* 0x0a8 */ float BestLap;                                           // L2 static:reflection [2]
    /* 0x0ac */ float CarTimeDeltaFromLead;                              // L2 static:reflection [2]
    /* 0x0b0 */ float LastLapTime;                                       // L2 static:reflection [2]
    /* 0x0b4 */ float CurrentLapTime;                                    // L2 static:reflection [2]
    /* 0x0b8 */ float Sector1Time;                                       // L2 static:reflection [2]
    /* 0x0bc */ uint8_t /* ESectorState */ Sector1State;                 // L2 static:reflection [2]
    /* 0x0c0 */ float Sector2Time;                                       // L2 static:reflection [2]
    /* 0x0c4 */ uint8_t /* ESectorState */ Sector2State;                 // L2 static:reflection [2]
    /* 0x0c8 */ float Sector3Time;                                       // L2 static:reflection [2]
    /* 0x0cc */ uint8_t /* ESectorState */ Sector3State;                 // L2 static:reflection [2]
    /* 0x0d0 */ float LapProgress;                                       // L2 static:reflection [1]
    /* 0x0d4 */ uint8_t /* ERaceCompleteState */ RaceCompleteState;      // L2 static:reflection [1]
    /* 0x0d8 */ int32_t LapsLappedByLeader;                              // L2 static:reflection [2]
    /* 0x0dc */ int32_t ERSBatteryChargePercentage;                      // L2 static:reflection [2]
    /* 0x0e0 */ float ERSChargeAmount;                                   // L2 static:reflection [2]
    /* 0x0e4 */ float ERSDeployAmount;                                   // L2 static:reflection [2]
    /* 0x0e8 */ uint8_t /* EERSState */ ERSState;                        // L2 static:reflection [2]
    /* 0x0e9 */ uint8_t /* EF1Team */ TeamName;                          // L2 static:reflection
    /* 0x0ec */ FName DriverName;                                        // L2 static:reflection
    /* 0x0f4 */ FName DriverCode;                                        // L2 static:reflection
    /* 0x0fc */ int32_t DriverNumber;                                    // L2 static:reflection
    /* 0x100 */ int64_t DriverStaffID;                                   // L2 static:reflection
    /* 0x108 */ uint8_t /* WeekendTyreType */ TyreType;                  // L2 static:reflection [1]
    /* 0x109 */ uint8_t /* WeekendTyreType */ SimTyreType;               // L2 static:reflection
    /* 0x10a */ uint8_t /* ETyreType */ TyreCompound;                    // L2 static:reflection [1]
    /* 0x10b */ uint8_t TyreSetID;                                       // L2 static:reflection
    /* 0x10c */ uint8_t TyreTemperature;                                 // L2 static:reflection [2]
    /* 0x10d */ uint8_t TyreWearPercentage;                              // L2 static:reflection [1]
    /* 0x10e */ uint8_t LowestTyreWear;                                  // L2 static:reflection [2]
    /* 0x10f */ uint8_t /* ETyreWearStrategyStatus */ TyreWearStatus;    // L2 static:reflection
    /* 0x150 */ uint8_t EngineWearPercentage;                            // L2 static:reflection [2]
    /* 0x151 */ uint8_t GearboxWearPercentage;                           // L2 static:reflection [2]
    /* 0x152 */ uint8_t ERSWearPercentage;                               // L2 static:reflection [2]
    /* 0x153 */ uint8_t /* ETeamCarId */ TeamCarId;                      // L2 static:reflection
    /* 0x154 */ float SteeringAnimValue;                                 // L2 static:reflection
    /* 0x158 */ float SuspensionCompression;                             // L2 static:reflection
    /* 0x15c */ float PitchDelta;                                        // L2 static:reflection
    /* 0x160 */ float RollDelta;                                         // L2 static:reflection
    /* 0x164 */ float PitStopStartTime;                                  // L2 static:reflection
    /* 0x168 */ float PitStopTyresEndTime;                               // L2 static:reflection
    /* 0x16c */ float PitStopWingEndTime;                                // L2 static:reflection
    /* 0x170 */ float PitStopEndTime;                                    // L2 static:reflection
    /* 0x174 */ float PenaltyDuration;                                   // L2 static:reflection [2]
    /* 0x178 */ TArray PenaltyReasons;                                   // L2 static:reflection
    /* 0x188 */ TArray TimePenalties;                                    // L2 static:reflection [2]
    /* 0x198 */ int32_t GridPenalty;                                     // L2 static:reflection [2]
    /* 0x19c */ float PitStopPredictedJackTime;                          // L2 static:reflection
    /* 0x1a0 */ float PitStopPredictedTyreChangeTime;                    // L2 static:reflection
    /* 0x1a4 */ float PitStopPredictedLoosenTyresTime;                   // L2 static:reflection
    /* 0x1a8 */ float PitStopPredictedWheelsOffTime;                     // L2 static:reflection
    /* 0x1ac */ float PitStopPredictedWheelsOnTime;                      // L2 static:reflection
    /* 0x1b0 */ float PitStopPredictedWingAdjustmentTime;                // L2 static:reflection
    /* 0x1b4 */ float PitStopPredictedWingChangeTime;                    // L2 static:reflection
    /* 0x1b8 */ float PitStopPredictedTightenTyresTime;                  // L2 static:reflection
    /* 0x1bc */ float PitStopPredictedLowerCarTime;                      // L2 static:reflection
    /* 0x1c0 */ float PitStopPredictedReleaseTime;                       // L2 static:reflection
    /* 0x1c4 */ float PitLaneTimeCost;                                   // L2 static:reflection
    /* 0x1c8 */ float PitLaneTimeCoastSafetyCar;                         // L2 static:reflection
    /* 0x1cc */ float PitCrewJacksStat;                                  // L2 static:reflection
    /* 0x1d0 */ float PitCrewWingStat;                                   // L2 static:reflection
    /* 0x1d4 */ float PitCrewReleaseStat;                                // L2 static:reflection
    /* 0x1d8 */ float PitCrewCarSetupStat;                               // L2 static:reflection
    /* 0x1dc */ float PitCrewWheelGunStat;                               // L2 static:reflection
    /* 0x1e0 */ float PitCrewWheelOffStat;                               // L2 static:reflection
    /* 0x1e4 */ float PitCrewWheelOnStat;                                // L2 static:reflection
    /* 0x1e8 */ float PitCrewSpeedStat;                                  // L2 static:reflection
    /* 0x1ec */ float PitCrewFatigue;                                    // L2 static:reflection
    /* 0x1f0 */ float PitCrewJacksChanceOrError;                         // L2 static:reflection
    /* 0x1f4 */ float PitCrewWheelGunChanceOfError;                      // L2 static:reflection
    /* 0x1f8 */ float PitCrewRemoveOldTyresChanceOfError;                // L2 static:reflection
    /* 0x1fc */ float PitCrewReplaceNewTyresChanceOfError;               // L2 static:reflection
    /* 0x200 */ float PitCrewCarReleaseChanceOfError;                    // L2 static:reflection
    /* 0x204 */ float PitCrewReplaceWingChanceOfError;                   // L2 static:reflection
    /* 0x208 */ float RearWingAngle;                                     // L2 static:reflection
    /* 0x20c */ float WheelToe;                                          // L2 static:reflection
    /* 0x210 */ float WheelCamber;                                       // L2 static:reflection
    /* 0x214 */ float GarageRemainingConfigTime;                         // L2 static:reflection
    /* 0x218 */ uint8_t FrontWingReplacementsAvailable;                  // L2 static:reflection
    /* 0x219 */ uint8_t /* WeekendTyreType */ PitStopRequestedTyreType;  // L2 static:reflection
    /* 0x21a */ uint8_t PitStopEstimatedExitPosition;                    // L2 static:reflection
    /* 0x21b */ uint8_t /* ERacingIncident */ RacingIncident;            // L2 static:reflection
    /* 0x21c */ uint8_t /* ELapType */ LapType;                          // L2 static:reflection
    /* 0x220 */ float NextNodeMaxSpeed;                                  // L2 static:reflection
    /* 0x224 */ bool NextNodeIsAccelerate;                               // L2 static:reflection
    /* 0x228 */ float NextCornerDistance;                                // L2 static:reflection
    /* 0x22c */ float PreviousCornerDistance;                            // L2 static:reflection
    /* 0x230 */ float DistanceFromRacingLine;                            // L2 static:reflection
    /* 0x234 */ bool IsWarmingTyres;                                     // L2 static:reflection
    /* 0x235 */ bool AllowTeammatePastEnabled;                           // L2 static:reflection
    /* 0x236 */ uint8_t /* EDamageFaultState */ DamageFaultState;        // L2 static:reflection [2]
    /* 0x237 */ bool IsDisqualified;                                     // L2 static:reflection [1]
    /* 0x241 */ uint8_t /* EEngineManufacturer */ EngineManufacturer;    // L2 static:reflection
    /* 0x3bd */ uint8_t /* EPitStopState */ m_pitStopState;              // L2 static:reflection [1]
};
