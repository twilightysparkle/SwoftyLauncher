// struct: EnginePartUnit
// subsystem: career
// size: 0x10 L2 decomp:own disasm 0x1411d8c09-0x1411d8c20;xref:0x1411d8bf4
// notes: one unit of a part. Every wear step copies the unit's wear to the car, so a written value reaches a car on track at the next step, and extra wear can retire it. The game also copies a car's wear back over the fitted unit when it swaps the part. Write between sessions. Static reading only, not tried in game.
struct EnginePartUnit {
    /* 0x004 */ float wear;                              // L2 decomp:own disasm 0x1411d1a30-0x1411d1a43,0x1411cfac0-0x1411cfb00;xref:0x1411d1a43 0..1
    /* 0x008 */ float laps;                              // L2 decomp:own disasm 0x1411c9040-0x1411c9070;xref:0x1411c905e laps the unit has run
};
