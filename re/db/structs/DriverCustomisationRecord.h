// struct: DriverCustomisationRecord
// subsystem: live
// size: 0xc550 L2 decomp:own disasm 0x149b7bae7-0x149b7baf5;xref:0x149b7bae7
// notes: One loaded look (entrants.driver_customisations row), as Wear_Get_DriverCustomisation_Thunk (0x14246d940) returns it from EntrantsSystem.look_sets. The game owns it and it holds pointers: never copy one by value.
struct DriverCustomisationRecord {
    /* 0x0018 */ uint32_t helmet;                            // L2 decomp:own disasm 0x142466a10;xref:0x14246780b,0x142467888,0x141996b65,0x1425373ec,0x142e3069d helmet item key: item kind 1 in the low byte, item id in the high u16 (0xffff = none); the 16 bytes at +0x20 are read along with it and may be its colours (a guess, not shown); a write here leaves them as they are
    /* 0xc540 */ uint32_t look;                              // L2 decomp:own disasm 0x14246fde0;xref:0x14246fe72,0x140bac12a the record's own packed ref: domain in the low byte, look stat id in the high u16
};
