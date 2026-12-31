// struct: PenaltyRecord
// subsystem: live
// size: 0x30 L2 decomp:own disasm 0x143564390-0x143564394 and 0x143566158 step the records by 0x30 while moving them, 0x143566165 pops one as end-0x30;xref:0x143564390
// notes: Penalty log record, stride 0x30.
struct PenaltyRecord {
    /* 0x008 */ uint8_t vehicle_id;                          // L2 decomp:re/decomp/142cfd6c0.c;xref:0x142cfd88a,0x142cfd959,0x142cfda82
    /* 0x009 */ uint8_t penalty_type;                        // L2 decomp:re/decomp/142cfd6c0.c;xref:0x142cfd963 5 = warning
    /* 0x00a */ uint8_t infringement;                        // L2 decomp:re/decomp/142cfd6c0.c;xref:0x142cfd96f track limits when infringement < 0x1e and (0x3e000380 >> infringement) & 1
    /* 0x000c */ int32_t time;                                        // L2 decomp:own disasm 0x143565bc0,0x143566070;xref:0x143565c60,0x1435660a4 the game's own name for it (the save key and the "Sending Penalty Log Record ... time: %d" message); also part of the record match; a write off the game thread races the rule manager, and records reach other players only when sent
};
