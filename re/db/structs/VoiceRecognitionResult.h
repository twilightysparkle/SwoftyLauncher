// struct: VoiceRecognitionResult
// subsystem: voice
// size: 0x70 L2 decomp:re/decomp/1447d5e70.c (built on the worker's stack; Voice_Post_RecognitionResult copies up to +0x6c)
// notes: one recognition, as a recogniser hands it to the module's result callback (config+0x170) and as
// g_Voice_RecognitionResult holds it. text is an inline string (vtable 0x145613548, capacity 0x40, pointer to +0x28).
struct VoiceRecognitionResult {
    /* 0x00 */ uint8_t has_result;                  // L2 decomp:re/decomp/1447d5e70.c;decomp:re/decomp/1444949f0.c;decomp:re/decomp/144498780.c;kb:subsystems/voice.md#recogniser-interface 1 for a result
    /* 0x01 */ uint8_t consumed;                    // L2 decomp:re/decomp/1444949f0.c;decomp:re/decomp/144498780.c;kb:subsystems/voice.md#recogniser-interface cleared by the post, set by the update when it reads it
    /* 0x02 */ uint8_t flag;                        // L2 decomp:re/decomp/1447d5e70.c;decomp:re/decomp/144498780.c;kb:subsystems/voice.md#lists passed to OnGameAction and OnUiAction; 0 from the game's recogniser
    /* 0x08 */ uint64_t hash;                       // L2 decomp:re/decomp/1447d5e70.c;decomp:re/decomp/144498780.c;kb:subsystems/voice.md#recogniser-interface fnv1a_lower of the phrase, 0 not recognised
    /* 0x10 */ void *text_vtable;                   // L2 decomp:re/decomp/1447d5e70.c;kb:subsystems/voice.md#recogniser-interface 0x145613548
    /* 0x18 */ uint64_t text_capacity;              // L2 decomp:re/decomp/1447d5e70.c;kb:subsystems/voice.md#recogniser-interface 0x40
    /* 0x20 */ char *text_ptr;                      // L2 decomp:re/decomp/1447d5e70.c;kb:subsystems/voice.md#recogniser-interface points at text
    /* 0x28 */ char text[0x40];                     // L2 decomp:re/decomp/1447d5e70.c;decomp:re/decomp/1444949f0.c;kb:subsystems/voice.md#recogniser-interface the phrase, UTF-8, at most 63 bytes
    /* 0x68 */ float confidence;                    // L2 decomp:re/decomp/1447d5e70.c;decomp:re/decomp/144498780.c;kb:subsystems/voice.md#lists compared as (int)(confidence * 100) with the keyword's threshold
};
