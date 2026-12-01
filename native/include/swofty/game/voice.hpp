#pragma once
#include <swofty/game/base.hpp>

namespace swofty::game {

struct VoiceRecogniserVtbl {
    void *destroy; // L2 experimental
    void *update; // L2 experimental
    void *add_keyword_list; // L2 experimental
    void *commit; // L2 experimental
    void *set_active_list; // L2 experimental
    void *has_active_list; // L2 experimental
    void *start_listening; // L2 experimental
    void *stop_listening; // L2 experimental
    void *kind; // L2 experimental
    void *config; // L2 experimental
};
static_assert(offsetof(VoiceRecogniserVtbl, destroy) == 0x0);
static_assert(offsetof(VoiceRecogniserVtbl, update) == 0x8);
static_assert(offsetof(VoiceRecogniserVtbl, add_keyword_list) == 0x10);
static_assert(offsetof(VoiceRecogniserVtbl, commit) == 0x18);
static_assert(offsetof(VoiceRecogniserVtbl, set_active_list) == 0x20);
static_assert(offsetof(VoiceRecogniserVtbl, has_active_list) == 0x28);
static_assert(offsetof(VoiceRecogniserVtbl, start_listening) == 0x30);
static_assert(offsetof(VoiceRecogniserVtbl, stop_listening) == 0x38);
static_assert(offsetof(VoiceRecogniserVtbl, kind) == 0x40);
static_assert(offsetof(VoiceRecogniserVtbl, config) == 0x48);
static_assert(sizeof(VoiceRecogniserVtbl) == 0x50);

struct VoiceRecognitionResult {
    uint8_t has_result; // L2 experimental
    uint8_t consumed; // L2 experimental
    uint8_t flag; // L2 experimental
    uint8_t _pad_0x3[0x5];
    uint64_t hash; // L2 experimental
    void *text_vtable; // L2 experimental
    uint64_t text_capacity; // L2 experimental
    char *text_ptr; // L2 experimental
    char text[64]; // L2 experimental
    float confidence; // L2 experimental
    uint8_t _pad_0x6c[0x4];
};
static_assert(offsetof(VoiceRecognitionResult, has_result) == 0x0);
static_assert(offsetof(VoiceRecognitionResult, consumed) == 0x1);
static_assert(offsetof(VoiceRecognitionResult, flag) == 0x2);
static_assert(offsetof(VoiceRecognitionResult, hash) == 0x8);
static_assert(offsetof(VoiceRecognitionResult, text_vtable) == 0x10);
static_assert(offsetof(VoiceRecognitionResult, text_capacity) == 0x18);
static_assert(offsetof(VoiceRecognitionResult, text_ptr) == 0x20);
static_assert(offsetof(VoiceRecognitionResult, text) == 0x28);
static_assert(offsetof(VoiceRecognitionResult, confidence) == 0x68);
static_assert(sizeof(VoiceRecognitionResult) == 0x70);

struct VoiceSpeechModule {
    uint8_t _pad_0x0[0x10];
    void *recogniser; // L2 experimental
    uint8_t _pad_0x18[0x18];
    int32_t language; // L2 experimental
    uint8_t _pad_0x34[0x4];
    int32_t recogniser_status; // L2 experimental
    uint8_t _pad_0x3c[0x12c];
    void *allocator; // L2 experimental
    uint8_t _pad_0x170[0x1c];
    int32_t listening; // L2 experimental
    float listen_seconds; // L2 experimental
    uint8_t _pad_0x194[0x4];
    void *on_audio_level; // L2 experimental
    void *on_result; // L2 experimental
    uint8_t _pad_0x1a8[0x86928];
    void *active_list; // L2 experimental
    uint8_t _pad_0x86ad8[0x48];
    void *on_ui_action; // L2 experimental
    void *on_ui_action_ctx; // L2 experimental
};
static_assert(offsetof(VoiceSpeechModule, recogniser) == 0x10);
static_assert(offsetof(VoiceSpeechModule, language) == 0x30);
static_assert(offsetof(VoiceSpeechModule, recogniser_status) == 0x38);
static_assert(offsetof(VoiceSpeechModule, allocator) == 0x168);
static_assert(offsetof(VoiceSpeechModule, listening) == 0x18c);
static_assert(offsetof(VoiceSpeechModule, listen_seconds) == 0x190);
static_assert(offsetof(VoiceSpeechModule, on_audio_level) == 0x198);
static_assert(offsetof(VoiceSpeechModule, on_result) == 0x1a0);
static_assert(offsetof(VoiceSpeechModule, active_list) == 0x86ad0);
static_assert(offsetof(VoiceSpeechModule, on_ui_action) == 0x86b20);
static_assert(offsetof(VoiceSpeechModule, on_ui_action_ctx) == 0x86b28);

using Voice_Build_CommandList_t = void(void *commands);
inline constexpr fn<"Voice_Build_CommandList", Voice_Build_CommandList_t> Voice_Build_CommandList{}; // L2 experimental
using Voice_Create_Recogniser_Thunk_t = void *(int *config, void *node);
inline constexpr fn<"Voice_Create_Recogniser_Thunk", Voice_Create_Recogniser_Thunk_t> Voice_Create_Recogniser_Thunk{}; // L2 experimental

}
