// struct: SessionClock
// subsystem: session
// size: ?
// notes: The session clock object at [RaceRuleset+0x2f0] and [RedFlagSystem+0x160]. Sess_SessionClock_SetTime (0x142ceaa70) writes it; the elapsed read is inlined where the ruleset computes the time remaining.
struct SessionClock {
    /* 0x028 */ int32_t mode;            // L2 decomp:re/decomp/14e70fbb0.c;decomp:re/decomp/14e710460.c;xref:0x14e70fd09,0x14e7105cc 0 offline, 1 local, 2 remote, 3 discarded; AddPauseReason and RemovePauseReason return with no change when mode > 1 (rf-b1)
    /* 0x060 */ double elapsed;          // L2 decomp:re/decomp/14e70b9f0.c;xref:0x142ccf012 elapsed session seconds while the running byte is clear
    /* 0x098 */ uint8_t running;         // L2 decomp:re/decomp/14e70b9f0.c;xref:0x142ccf012 non-zero: the elapsed time interpolates from the game timer (+0x70 + (now - +0x78) * +0x88)
    /* 0x09c */ uint32_t pause_reasons;  // L2 decomp:re/decomp/14e70fbb0.c;decomp:re/decomp/14e710460.c;xref:0x14e70fc2b,0x14e70fe2b,0x14e7104f4 bit n = pause reason n (0 Inactive, 1 GamePause, 2 StartLights, 3 EditMode, 4 RedFlag, 5 AllInactive, 6 OSQGarage); the first reason saves +0x88 in +0x90 and sets the rate 0, the last one removed restores it (rf-b1)
};
