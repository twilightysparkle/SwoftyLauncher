// struct: ExpectedGear
// subsystem: live
// size: ?
// notes: The suggested gear object, vt_Game_ExpectedGear 0x1457f9cf0 (type record 0x1460964b0), at VehicleHelperSystem +0x358. Two 0x20-byte player slots at +0x60 and +0x80; the zone resolver 0x142f5bb50 writes each slot's gear index at slot +0x18 (11 when no zone suggests one, 0x142f5bbe2) and Game_SuggestedGear_UpdateZones 0x142f5c3a0 runs it with no assist check. Game_TelemetryUdp_UpdateRace checks the object's type through slot 0 (0x142cfa641..0x142cfa683), then sends index - 1 for an index up to 10 and 0 otherwise (0x142cfa691..0x142cfa69f, 0x142cfabce).
struct ExpectedGear {
    /* 0x078 */ int32_t gear_index; // L2 decomp:re/decomp/142cf9820.c;xref:0x142cfa691,0x142f5bbe2,0x142f5bc3a,0x142f5bca9,0x142f5c244 the player's slot's gear index (1 neutral, 2 first gear, 11 none)
};
