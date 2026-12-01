// struct: VoiceRecogniserVtbl
// subsystem: voice
// size: 0x50 L2 decomp:re/decomp/1447d5090.c (vtable 0x145cfe350, 10 slots before the next table)
// notes: the interface the speech module and the voice commands call on module+0x10 (vt_Voice_SpeechRecogniser).
struct VoiceRecogniserVtbl {
    /* 0x00 */ void *destroy;                       // L2 decomp:re/decomp/1447d6a90.c;decomp:re/decomp/144498720.c;kb:subsystems/voice.md#recogniser-interface (rec, flags); the caller frees the memory
    /* 0x08 */ void *update;                        // L2 decomp:re/decomp/1447d6580.c;decomp:re/decomp/144498780.c;kb:subsystems/voice.md#recogniser-interface (rec, float dt: the frame time in xmm1) every frame; the return is the module update's
    /* 0x10 */ void *add_keyword_list;              // L2 decomp:re/decomp/1447d6670.c;decomp:re/decomp/144494aa0.c;kb:subsystems/voice.md#setup (rec, list_name, phrases[36])
    /* 0x18 */ void *commit;                        // L2 decomp:re/decomp/1447d6900.c;decomp:re/decomp/144494aa0.c;kb:subsystems/voice.md#setup (rec), once after the lists
    /* 0x20 */ void *set_active_list;               // L2 decomp:re/decomp/1447d6910.c;decomp:re/decomp/144498780.c;kb:subsystems/voice.md#recogniser-interface (rec, &list_hash, phrases, count)
    /* 0x28 */ void *has_active_list;               // L2 decomp:re/decomp/1447d4ee0.c;decomp:re/decomp/142f7e5b0.c;kb:subsystems/voice.md#listening (rec) -> bool; start listening needs true
    /* 0x30 */ void *start_listening;               // L2 decomp:re/decomp/1447d6930.c;decomp:re/decomp/142f7e5b0.c;kb:subsystems/voice.md#listening (rec)
    /* 0x38 */ void *stop_listening;                // L2 decomp:re/decomp/1447d6940.c;decomp:re/decomp/144498780.c;decomp:re/decomp/142f7b940.c;decomp:re/decomp/142f79fe0.c;kb:subsystems/voice.md#listening (rec)
    /* 0x40 */ void *kind;                          // L2 decomp:re/decomp/1447d6cf0.c;kb:subsystems/voice.md#recogniser-interface (rec) -> 2
    /* 0x48 */ void *config;                        // L2 decomp:re/decomp/1447d6a80.c;decomp:re/decomp/144498720.c;kb:subsystems/voice.md#recogniser-interface (rec) -> p with p+0x138 the allocator that frees rec
};
