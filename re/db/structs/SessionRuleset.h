// struct: SessionRuleset
// subsystem: session
// size: ?
// notes: The session's ruleset object ([[RedFlagSystem+0x158]+0xf0]): RaceRuleset (vt_Sess_RaceRuleset) in a race, another class (all of them keep the time limit and clock at these offsets) in practice and qualifying. Read in game on Steam 26566308 against the UDP Session packet (re/research/live-steam-26566308.md).
struct SessionRuleset {
    /* 0x298 */ uint32_t time_limit_a;   // L2 decomp:re/decomp/142ccef80.c;xref:0x142ccef80;decomp:re/decomp/14e6dcca0.c time limit seconds as float bits xor +0x2a0; 0 or below is no limit
    /* 0x2a0 */ uint32_t time_limit_b;   // L2 decomp:re/decomp/142ccef80.c;xref:0x142ccef80;decomp:re/decomp/14e6dcca0.c key the limit's bits are xored with
    /* 0x2f0 */ SessionClock * clock;    // L2 decomp:re/decomp/142ccef80.c;xref:0x142ccf012 the session clock Sess_RaceRuleset_GetTimeRemaining reads; the same object as RedFlagSystem +0x160
    /* 0x358 */ uint32_t total_laps;     // L2 decomp:re/decomp/142d38cc0.c;xref:0x142d38cc0 RaceRuleset only: Sess_RaceRuleset_SetTotalLaps writes it, the lap message compares lap + 1 with it
};
