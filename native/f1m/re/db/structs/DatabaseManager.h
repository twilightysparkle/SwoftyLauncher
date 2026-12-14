// struct: UDatabaseManager (/Script/RaceGame.DatabaseManager)
// subsystem: career
// size: 0x450 L2 static:GetPrivateStaticClassBody args at 0x1eb18b0
struct UDatabaseManager {
    /* 0x000 */ UObject base;
    /* 0x068 */ sqlite3
        *liveDb; // L2 static:init 0x1ee8310 opens ":memory:" into it; export backs it up to a file, import loads a file into it
    /* 0x1a0 */ TArray<void *> listeners; // L1 static:LoadImage body 0x11266d20 notifies them after the load
    /* 0x1c0 */ void *fileStore;          // L2 static:export/import write and read the ".tmp" image through it (vtable calls)
    /* 0x1c8 */ void
        *cache; // L2 static:ReleaseCache body 0x112771b0 frees it (0x710 bytes), RebuildCache body 0x1126fb90 recreates it
};
