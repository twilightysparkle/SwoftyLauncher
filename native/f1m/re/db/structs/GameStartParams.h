// struct: FGameStartParams (native, unreflected): what the "LoadGame" handlers hand to GameFlow_StartGame
// subsystem: career
// size: 0x650 L2 static:ManagementGUIEvents_OnLoadGame 0x142373b50 builds it at rsp+0x20 and its stack cookie is at rsp+0x670
// notes: build with GameStartParams_InitLoad (0x142065e40, career.slots.load_params) and pass it to GameFlow_StartGame
//   (0x14206f9a0, career.slots.start_game) with a world context (a UWorld works). Destroy it the way the management handler
//   does: FMemory::Free (0x1423de870) the FString data at +0x630, +0x610 and +0x600, then 0x141eb8b80(p+0x500) and
//   0x141eb8d60(p+0x8). Leaking one is harmless.
struct FGameStartParams {
    /* 0x000 */ int32_t type;           // L2 static:InitLoad writes 2 (load a slot) after the base ctor (0x14205a8e0)
    /* 0x008 */ uint8_t body[0x4f8];    // L1 static:base-constructed by 0x14205a8e0, destroyed via 0x141eb8d60(p+0x8)
    /* 0x500 */ uint8_t part500[0x100]; // L1 static:destroyed via 0x141eb8b80(p+0x500)
    /* 0x600 */ FString str600;         // L1 static:freed by the management handler
    /* 0x610 */ FString str610;         // L1 static:freed by the management handler
    /* 0x628 */ int32_t flags628;       // L2 static:InitLoad stores 2*arg4 (both handlers pass 0)
    /* 0x630 */ FString
        slotName; // L2 static:InitLoad copies its FString arg here (0x140b369c0, FString copy ctor); "save31" loads SaveGames/save31.sav
    /* 0x644 */ uint8_t flag644; // L2 static:InitLoad stores arg3 (both handlers pass 0)
};
