// struct: URaceGameInstance (/Script/RaceGame.RaceGameInstance), partial: the way to its subsystems (the save handler)
// subsystem: ue
// size: unknown
// notes: UWorld+0x1b8 is OwningGameInstance (GameplayStatics_GetGameInstance 0x1442166f0 reads it after
//   GEngine->GetWorldFromContextObject). UWorld+0x150 is AuthorityGameMode. The world: GEngine (exe+0x798bdb0) +0x9a0
//   GameViewport -> +0x78 World. The USaveGameHandler is the subsystem keyed by its UClass (SaveGameHandler_StaticClass
//   0x14201c2a0; cached in exe+0x7707590): SubsystemCollection_GetSubsystemInternal(gi+0x100, cls), or walk the map by hand.
struct FSubsystemMapElement {
    /* 0x000 */ UClass *key;       // L2 static:GetSubsystemInternal compares [elem] with the class
    /* 0x008 */ USubsystem *value; // L2 static:returned on a match
    /* 0x010 */ int32_t hashNext;  // L2 static:-1 ends the chain
};
struct FSubsystemCollectionBase {
    /* 0x000 */ void *vtable; // L1 static:FGCObject
    /* 0x008 */ FSubsystemMapElement
        *elems;                  // L2 static:TMap<UClass*, USubsystem*> SubsystemMap (TSet sparse array data, 0x18-byte elements)
    /* 0x010 */ int32_t num;     // L2 static:GetSubsystemInternal returns null when num == numFree (+0x3c)
    /* 0x03c */ int32_t numFree; // L2 static:see num
    /* 0x040 */ int32_t hashInline; // L2 static:inline hash bucket, used while +0x48 is null
    /* 0x048 */ int32_t *hash;      // L2 static:bucket array (first element index per bucket, -1 empty)
    /* 0x050 */ int32_t hashSize;   // L2 static:bucket = murmur-finalised (UClass* >> 4) & (hashSize - 1)
};
struct URaceGameInstance {
    /* 0x000 */ UGameInstance base;
    /* 0x100 */ FSubsystemCollectionBase
        SubsystemCollection; // L2 static:the SaveGame handler does GetSubsystem(GetGameInstance(world)+0x100, StaticClass())
};
