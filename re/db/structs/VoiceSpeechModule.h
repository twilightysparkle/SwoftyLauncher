// struct: VoiceSpeechModule
// subsystem: voice
// size: ? L2 decomp:re/decomp/144494100.c (constructor writes up to +0x86b80)
// notes: the speech recognition module (vtable 0x145a91d30); the voice commands system holds it at +0x38. config
// (+0x30) is what Voice_Create_Recogniser_Thunk gets, so a recogniser sees these fields at offset - 0x30.
struct VoiceSpeechModule {
    /* 0x00000 */ void **vtable;                    // L2 decomp:re/decomp/144494100.c;xref:0x144494115 0x145a91d30
    /* 0x00010 */ void *recogniser;                 // L2 decomp:re/decomp/144494aa0.c;decomp:re/decomp/144498780.c;decomp:re/decomp/142f7e5b0.c;kb:subsystems/voice.md#setup vt_Voice_SpeechRecogniser object, null when recognition is off
    /* 0x00030 */ int32_t language;                 // L2 decomp:re/decomp/144494100.c;decomp:re/decomp/1447d5090.c;kb:subsystems/voice.md#setup config+0: the game language (-1 before setup); the recogniser picks its locale from it
    /* 0x00038 */ int32_t recogniser_status;        // L2 decomp:re/decomp/144494aa0.c;decomp:re/decomp/1447d5090.c;decomp:re/decomp/142f7e5b0.c;kb:subsystems/voice.md#setup config+8: zeroed before the factory call; the config reader and the recogniser's constructor write 1 while it initialises; its first update writes 3 failed, 4 ready, 5 ready with a fallback locale or 1 when its CLSID check fails (nothing writes 2); above 3 is ready and the voice commands send the HUD button events
    /* 0x00168 */ void *allocator;                  // L2 decomp:re/decomp/1444945c0.c;decomp:re/decomp/144498720.c;kb:subsystems/voice.md#setup config+0x138
    /* 0x0018c */ int32_t listening;                // L2 decomp:re/decomp/142f7e5b0.c;decomp:re/decomp/144498780.c;decomp:re/decomp/142f7b940.c;kb:subsystems/voice.md#listening config+0x15c: set by Voice_Start_Listening, cleared (atomic xchg) with every recogniser slot 7 call
    /* 0x00190 */ float listen_seconds;             // L2 decomp:re/decomp/142f7e5b0.c;decomp:re/decomp/144498780.c;decomp:re/decomp/1447d5e70.c;kb:subsystems/voice.md#listening config+0x160: zeroed on start, plus the frame time each update while listening
    /* 0x00198 */ void *on_audio_level;             // L2 decomp:re/decomp/1444945c0.c;decomp:re/decomp/1447d5090.c;kb:subsystems/voice.md#setup config+0x168 = Voice_Post_AudioLevel
    /* 0x001a0 */ void *on_result;                  // L2 decomp:re/decomp/1444945c0.c;decomp:re/decomp/1447d5090.c;decomp:re/decomp/1447d5e70.c;kb:subsystems/voice.md#recogniser-interface config+0x170 = Voice_Post_RecognitionResult(VoiceRecognitionResult *)
    /* 0x001a8 */ int32_t language_index;           // L2 decomp:re/decomp/144494aa0.c;decomp:re/decomp/144498780.c;kb:subsystems/voice.md#lists index of a keyword's 0x60-byte per-language phrase
    /* 0x00220 */ uint8_t lists[0x868a8];             // L2 decomp:re/decomp/144494100.c;decomp:re/decomp/144494aa0.c;kb:subsystems/voice.md#lists 5 VoiceKeywordList of 0x1ae88
    /* 0x86ac8 */ int32_t list_count;               // L2 decomp:re/decomp/144494aa0.c;kb:subsystems/voice.md#lists
    /* 0x86ad0 */ void *active_list;                // L2 decomp:re/decomp/144498780.c;decomp:re/decomp/142f7d5b0.c;kb:subsystems/voice.md#lists the list the update matches results against and the voice panel shows
    /* 0x86b00 */ void *on_change_list;             // L2 decomp:re/decomp/144494aa0.c;decomp:re/decomp/144498780.c;kb:subsystems/voice.md#setup Voice_Change_KeywordList
    /* 0x86b08 */ void *on_change_list_ctx;         // L2 decomp:re/decomp/144494aa0.c;decomp:re/decomp/144498780.c;kb:subsystems/voice.md#setup
    /* 0x86b10 */ void *on_speech_vo;               // L2 decomp:re/decomp/144498780.c;kb:subsystems/voice.md#lists playSpeechVO action: (ctx, &fnv1a_lower(VO name), 0)
    /* 0x86b18 */ void *on_speech_vo_ctx;           // L2 decomp:re/decomp/144498780.c;kb:subsystems/voice.md#lists
    /* 0x86b20 */ void *on_ui_action;               // L2 decomp:re/decomp/144498780.c;decomp:re/decomp/142f79fe0.c;xref:0x142f7992b;kb:subsystems/voice.md#setup Game_VoiceCommands_OnUiAction(ctx, kind, id, noun, flag)
    /* 0x86b28 */ void *on_ui_action_ctx;           // L2 decomp:re/decomp/144498780.c;xref:0x142f79932;kb:subsystems/voice.md#setup the voice commands system
    /* 0x86b30 */ void *on_game_action;             // L2 decomp:re/decomp/144498780.c;decomp:re/decomp/142f7a6b0.c;xref:0x142f79944;kb:subsystems/voice.md#setup Game_VoiceCommands_OnGameAction(ctx, action, flag)
    /* 0x86b38 */ void *on_game_action_ctx;         // L2 decomp:re/decomp/144498780.c;xref:0x142f7994b;kb:subsystems/voice.md#setup the voice commands system
    /* 0x86b40 */ int32_t list_change_pending;      // L2 decomp:re/decomp/1444985d0.c;decomp:re/decomp/144498780.c;kb:subsystems/voice.md#setup
    /* 0x86b48 */ uint64_t active_list_hash;        // L2 decomp:re/decomp/1444985d0.c;decomp:re/decomp/144498780.c;kb:subsystems/voice.md#recogniser-interface fnv1a_lower of the list name; slot 4 gets its address
    /* 0x86b60 */ int32_t forced_command;           // L2 decomp:re/decomp/144498780.c;kb:subsystems/voice.md#listening a keyword id the update turns into a result of confidence 1.0 for that keyword, then clears; no writer among the decompiled voice functions
    /* 0x86b81 */ uint8_t initialised;              // L2 decomp:re/decomp/144498780.c;decomp:re/decomp/144498720.c;xref:0x140a274fb;kb:subsystems/voice.md#setup set after Game_Read_SpeechRecognitionConfig
};
