// struct: USaveGameHandler (/Script/RaceGame.SaveGameHandler)
// subsystem: career
// size: 0x250 L2 static:GetPrivateStaticClassBody args at 0x201c2a0 (scratch/mp/re/classes.py)
// notes: reflected props from the codegen property params; the lock and result byte are native-only (ctor + import body)
struct USaveGameHandler {
    /* 0x000 */ UObject base;
    /* 0x038 */ UCareerSaveGame *CareerSave;                   // L2 static:property params "CareerSave" offset 0x38
    /* 0x040 */ USaveGame *PlayerSave;                         // L2 static:property params
    /* 0x048 */ USaveGame *ScenarioSave;                       // L2 static:property params
    /* 0x050 */ USaveGame *CustomisationSave;                  // L2 static:property params
    /* 0x060 */ UGameInstance *m_gameInstance;                 // L2 static:property params
    /* 0x068 */ UObject *m_dataStore;                          // L2 static:property params
    /* 0x070 */ UDatabaseManager *m_managementDatabaseManager; // L2 static:property params; import passes it to every step
    /* 0x078 */ UObject *m_telemetrySubsystem; // L2 static:ObjectDump ObjectProperty m_telemetrySubsystem o:78 (re)
    /* 0x080 */ CRITICAL_SECTION
    saveLock; // L2 static:ctor 0x124a8d60 InitializeCriticalSection(this+0x80) + SetCriticalSectionSpinCount; import 0x214f3f0 Enter/Leave
    /* 0x1c0 */ TBitArray<> savingKinds; // L1 static:SaveBody 0x142162c60 sets bit `kind` at start and clears it at the end (re)
    /* 0x230 */ uint8_t
        state; // L2 static:SaveBody refuses unless 0; 1 = writing "autosave", 2 = writing another slot; SetState 0x142167c90 writes it with +0x231 (re)
    /* 0x231 */ uint8_t importBlocked; // L1 static:the save-load caller 0x20814a0 imports only while this is 0
    /* 0x23c */ int32_t
        nextSaveNumber; // L2 static:N of the next new slot "save<N>" (SaveBody formats "{0}{1}" with SlotName_SavePrefix); 0x14215def0 keeps it above the slots found on disk (re)
    /* 0x249 */ uint8_t
        careerImagePending; // L2 static:0x215def0 sets it to (count > 1) after reading a save (0x2151f10); the load path 0x20814a0 calls ImportCareer only while it is 1 and +0x231 is 0; import 0x214f3f0 clears it to 0 when LoadImage fails (no retry). 1 = a career image waits to be imported. Was misnamed importFailed
    /* 0x24d */ uint8_t
        canSaveCareer; // L2 static:CanSaveCareer exec 0x14201f720 returns it; SetCanSave/SetCanSaveCareer exec 0x142020420 -> 0x1421651f0 writes it (re)
    /* 0x24e */ uint8_t
        autosaveEnabled; // L2 static:SaveBody: a kind-0 save to slot "autosave" with this 0 reports success and writes nothing (re)
};
