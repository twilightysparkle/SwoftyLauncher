// struct: PitStopSequence
// subsystem: live
// size: ?
// notes: The running animation sequence of one pit crew.
struct PitStopSequence {
    /* 0x005c */ float time;                                          // L2 decomp:own disasm 0x1403c06a0;xref:0x1403c0b7b,0x1403c0b80,0x1403c0c01 seconds, advanced by the pit stop update job which runs on job workers: write only from the job's own site; a write from elsewhere races it and can skip clip events
};
