// struct: UpgradesRegulationChangesComponent
// subsystem: career
// size: 0xd88 L2 decomp:own disasm 0x140d0786e;xref:0x140d0786e
// notes: the championship entity component of k_Career_UpgradesRegulationChangesComponentDesc. Static reading only, not tried in game.
struct UpgradesRegulationChangesComponent {
    /* 0x290 */ uint8_t system_status;                   // L2 decomp:own disasm 0x141247100-0x14124711b,0x141247780-0x141247a81;xref:0x14124710b,0x141246df2,0x1412477f8 the game's own regulation changes are on while 1: at 0 no upgrade is reported as affected, so none is announced, applied or confirmed; saved with the career ("system_status"), so it can be set back to 1; turning it back on in the middle of a season is untried
};
