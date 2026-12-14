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
    /* 0x080 */ CRITICAL_SECTION
    saveLock; // L2 static:ctor 0x124a8d60 InitializeCriticalSection(this+0x80) + SetCriticalSectionSpinCount; import 0x214f3f0 Enter/Leave
    /* 0x231 */ uint8_t importBlocked; // L1 static:the save-load caller 0x20814a0 imports only while this is 0
    /* 0x249 */ uint8_t
        careerImagePending; // L2 static:0x215def0 sets it to (count > 1) after reading a save (0x2151f10); the load path 0x20814a0 calls ImportCareer only while it is 1 and +0x231 is 0; import 0x214f3f0 clears it to 0 when LoadImage fails (no retry). 1 = a career image waits to be imported. Was misnamed importFailed
};
