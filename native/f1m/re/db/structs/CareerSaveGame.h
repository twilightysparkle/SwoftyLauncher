// struct: UCareerSaveGame (/Script/RaceGame.CareerSaveGame)
// subsystem: career
// size: 0x290 L2 static:GetPrivateStaticClassBody args at 0x1ff0840
struct UCareerSaveGame {
    /* 0x000 */ USaveGame base;
    /* 0x0e8 */ TArray<uint8_t>
        dbImage; // L2 static:export caller 0x12603e30 stores DatabaseManager_ExportImage's bytes here; import 0x214f3f0 copies it out (data +0xe8, num +0xf0)
};
