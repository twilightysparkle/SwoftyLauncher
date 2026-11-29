// struct: SessionClock
// subsystem: session
// size: ?
// notes: The session clock object at [RaceRuleset+0x2f0] and [RedFlagSystem+0x160]. Sess_SessionClock_SetTime (0x142ceaa70) writes it; the elapsed read is inlined where the ruleset computes the time remaining.
struct SessionClock {
    /* 0x060 */ double elapsed;          // L2 decomp:re/decomp/14e70b9f0.c;xref:0x142ccf012 elapsed session seconds while the running byte is clear
    /* 0x098 */ uint8_t running;         // L2 decomp:re/decomp/14e70b9f0.c;xref:0x142ccf012 non-zero: the elapsed time interpolates from the game timer (+0x70 + (now - +0x78) * +0x88)
};
