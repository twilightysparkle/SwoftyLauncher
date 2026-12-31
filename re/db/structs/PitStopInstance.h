// struct: PitStopInstance
// subsystem: live
// size: ?
// notes: One pit crew at work (Game_PitStopInstance_PlaySequence's self).
struct PitStopInstance {
    /* 0x0350 */ uint8_t car;                                         // L2 decomp:own disasm 0x1403c06a0,0x1403b77c0;xref:0x1403c0970,0x1403b7c04 the crew's car, valid only when car_count is not 0; do not write
    /* 0x0358 */ uint64_t car_count;                                  // L2 decomp:own disasm 0x1403c06a0;xref:0x1403c0966 do not write
    /* 0x03b0 */ PitStopSequence * sequence;                          // L2 decomp:own disasm 0x1403b36a0,0x1403c06a0;xref:0x1403b36b9,0x1403b37b6,0x1403c0779 replaced and freed by PlaySequence, never keep it across calls
    /* 0x03bc */ float rate;                                          // L2 decomp:own disasm 0x1403c06a0,0x1403bbda0;xref:0x1403c0add,0x1403bc081 factor on the job's frame step; the game rewrites it at clip changes, so a write does not last
};
