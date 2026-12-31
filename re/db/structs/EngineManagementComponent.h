// struct: EngineManagementComponent
// subsystem: career
// size: 0x348 L2 decomp:own disasm 0x140d1439e alloc(0x348, 0x10);xref:0x140d1439e
// notes: the championship entity component of k_Career_EngineManagementComponentDesc: one EnginePartsRecord per driver. Static reading only, not tried in game. Game_EngineMgmt_AddGridPenalty takes this component and the record's driver. Never copy it by value.
struct EngineManagementComponent {
    /* 0x2a0 */ EnginePartsRecord *records_begin;        // L2 decomp:own disasm 0x1411d56e0-0x1411d5720;xref:0x1411d56f2 the drivers' records, 0xa60 bytes each
    /* 0x2a8 */ EnginePartsRecord *records_end;          // L2 decomp:own disasm 0x1411d56e0-0x1411d5720;xref:0x1411d56f9 end of the records
};
