// struct: ParticipantsComponent
// subsystem: session
// size: ?
// notes: The object RedFlagSystem +0x158 points at (Sess_RedFlagSystem_PerformRepairs reads its cars at +0x108..+0x110). It holds the session's ruleset.
struct ParticipantsComponent {
    /* 0x0f0 */ SessionRuleset * ruleset; // L2 decomp:re/decomp/143583cb0.c;xref:0x143583cb0 the ruleset the session runs: [[RedFlagSystem+0x158]+0xf0]
};
