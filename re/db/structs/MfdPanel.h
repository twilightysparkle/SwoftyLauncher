// struct: MfdPanel
// subsystem: live
// size: ?
// notes: A panel of an MFD group.
struct MfdPanel {
    /* 0x054 */ uint32_t index; // L2 decomp:re/decomp/142cf9820.c;xref:0x142cfa4be,0x142cfa4ca,0x142cfa5da the panel's index, stored at UDP state +0x6c (+0x70 for the second player) and sent as m_mfdPanelIndex
};
