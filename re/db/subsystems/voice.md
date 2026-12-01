# voice: the game's voice commands

Owner: see `subsystems.tsv`.

Static on d873a1c8 (2026-11-30, mfd-voicecmd). The voice commands are two modules: the speech recognition module
(vtable 0x145a91d30, built by `Voice_Construct_SpeechModule`) owns the keyword lists and a recogniser object, and
the voice commands system (`Game_VoiceCommands_*` in game.md; its +0x38 is the speech module) owns the Talk binding,
the MFD voice panel and the commands. Behind the recogniser is the Microsoft Speech Platform 11 runtime
(`x64_SpeechPlatformRuntime.msi`, recognisers SR_MS_<locale>_Kinect_11.0 / TELE under
`HKLM\SOFTWARE\Microsoft\Speech Server\v11.0`), which the Steam install script puts into the Proton prefix too.

## Setup
- `Game_Read_SpeechRecognitionConfig` (called once from the audio post-load init 0x140a249f0, which then sets
  module+0x86b81) reads `SpeechRecognition.enabled`; when on it zeroes the status module+0x38 and calls
  `Voice_Create_Recogniser_Thunk(&module->config, node)` (call at 0x144494b49), storing the result at module+0x10
  (null: recognition off). It parses `audio/2025/speech_recognition.xml` into the keyword lists (#lists), then calls
  the recogniser's slot 2 once per list with the list name and the current language's phrase of each keyword, and
  slot 3 once. It installs `Voice_Change_KeywordList` as the list change callback (+0x86b00, ctx +0x86b08).
- `Voice_Init_SpeechModule_Thunk` (module vtable slot +0x18) sets the result callback +0x1a0 =
  `Voice_Post_RecognitionResult`, the audio level callback +0x198 = `Voice_Post_AudioLevel` and the allocator +0x168.
  The config passed to the factory is module+0x30, so these are config+0x170, +0x168 and +0x138.
- The voice commands init 0x142f79650 sets module+0x86b20 = `Game_VoiceCommands_OnUiAction` and
  module+0x86b30 = `Game_VoiceCommands_OnGameAction`, each with ctx (+0x86b28, +0x86b38) = the voice commands system
  (instructions 0x142f79924-0x142f7994b).

## Recogniser interface
`vt_Voice_SpeechRecogniser` 0x145cfe350, struct `VoiceRecogniserVtbl`. The module calls slot 1 every frame, slot 2
and 3 at setup, slot 4 on a list change, slot 7 to stop, slot 9 at shutdown; the voice commands call slot 5 and 6 to
start listening and slot 7 to stop. Slot 9 must return a pointer p with p+0x138 an allocator whose vtable +0x38
frees the recogniser after slot 0 ran (`Voice_Shutdown_SpeechModule`).

A recogniser reports a result by calling the module's result callback (config+0x170) with a
`VoiceRecognitionResult`: has_result 1, hash = FNV-1a 64 of the phrase's bytes with A-Z lowered (offset basis
0xcbf29ce484222325, prime 0x100000001b3; the empty string hashes to 0), the text, confidence 0..1. Hash 0 means not
recognised. The game's worker (`Voice_Run_RecogniserWorker`) posts SAPI's recognised phrase text this way, and posts
only once config+0x160 (the listen time) is above 2.0.

## Lists
- Up to 5 KeywordLists of 0x1ae88 bytes from module+0x220 (count +0x86ac8): +0x8 the name's hash, +0x20 the name
  (UTF-8), +0x68 the list kind passed to OnUiAction 4, 36 keywords of 0xbf0 bytes from +0xc8 (`VoiceKeyword`).
- A keyword: +0x0 its name as a hashed string (+0 the FNV hash, 0 for an empty keyword, which ends the panel
  builder's loop; +0x18 the name's char *, the telemetry noun passed to OnUiAction), +0x70 the display
  text object the voice panel shows, 10 per-language hashed strings of 0x60 from +0xb8 (+0 hash, +0x20 text) indexed by
  module+0x1a8, 5 actions of 200 bytes from +0x7d8 (+0 type: 1 changeKeywordList, 2 playSpeechVO, 3 UICommand,
  4 GameCommand; +8 the value), +0xbe0 the command id, +0xbe4 the confidence threshold in percent, +0xbe8 flags
  (bit 0 the default keyword, bit 2 enabled). The id is the djb2 hash of the keyword's name attribute (5381, then
  h * 33 + byte, no case folding: "Box" is 0x0b87da6e), written by `Game_Read_SpeechRecognitionConfig` beside the
  default bit (its stack keyword at +0x210: id at +0xdf0, flags at +0xdf8).
- The shipped grammar has Race, Race_F1W, Qualifying and Practice lists and "Change Strategy"; Race holds 34 keywords
  (the default included), so 2 of its 36 slots are free.

## Listening
- `Game_VoiceCommands_UpdateState` polls the Talk action; with the panel idle and `Voice_Is_CommandsAllowed` it opens
  the panel and `Voice_Start_Listening` sets module+0x18c, calls slot 5 and, when it is true, slot 6, and zeroes the
  listen time. Listening ends (+0x18c = 0, slot 7, HUD event set_voice_control_button_released) on the listen timer,
  when the panel closes, when OnUiAction gets Recognised or RecognisedHidden, and while the speech VO plays (state 4
  Paused, resumed with `Voice_Start_Listening`). `Game_VoiceCommands_OnCommand` ignores a command while speech VO plays.
- `Voice_Update_SpeechModule` consumes g_Voice_RecognitionResult on every frame, whether or not it is listening, and
  runs the matched keyword's actions through the callbacks (see its row). A result matches the enabled non-default
  keyword whose phrase hash for the language (keyword+0xb8 + module+0x1a8 * 0x60) equals its hash, when its
  confidence * 100 reaches keyword+0xbe4; hash 0 or no match runs the default keyword. Before that, a non-zero
  module+0x86b60 names a keyword id: the update writes that keyword's hash and text as a result of confidence 1.0
  and clears the field (no writer among the decompiled voice functions; not searched further).
- Same offsets on Steam 1.0.145: the update (0x14449ad50) reads +0x1a8, keyword+0xb8 (list+0x180) and the phrase
  text pointer at keyword+0xd0 with the same instructions (sigverify --disp and --dis of the slot 4 loop).

## Panel
- `Voice_Build_CommandList` fills the panel from the active list: for a standard list, every keyword of the 36 (until
  one whose name hash is 0) with flags bit 2 (enabled), not bit 0 (the default keyword) and a display name (`char *`
  at keyword+0x70) becomes `Ui_Append_SelectableRow_DisplayNameTick(commands+0x90, id (keyword+0xbe0), display
  name)`. A `query_strategy` list (the engineer's "Change Strategy" question: "confirm change", "keep current") resets
  the rows once and builds the strategy rows instead. Same code and offsets on Steam 1.0.145 (0x142f7fb40).
- `Ui_Append_SelectableRow_DisplayNameTick` writes a row node keyed by the djb2 hash of its decimal index with
  `selected` false, `number` index+1, `id`, `display_name` and `show_tick` false. The rows are paged, 10 a page: at
  10 rows 0x142f77e00 opens page `List<p>` under view model+0x70, points the row list (+0xa8) at it and sets the page
  count (+0x1a0); earlier pages keep their rows and there is no total cap (V188001, V188000).
  `Game_VoiceCommands_OnCommand` walks every page, selects the row whose `id` matches and moves the page index
  (commands+0x258) to it.
- The core's voice commands wrap `Voice_Build_CommandList` and append every addon command (ids with bit 31 set) after
  the game's rows, so they fill the game's last page and go on to new ones. A question's list gets no addon rows.
- `Game_VoiceCommands_OnUiAction` kind 1 Recognised(id) runs `Game_VoiceCommands_OnCommand` (ignored while speech VO
  plays or while a command is already recognised, then `Game_VoiceCommands_CommandRecognised`); kind 2
  RecognisedHidden runs `CommandRecognised` directly. After both (tail 0x142f7a313) it stops listening (+0x18c = 0,
  slot 7), sends set_voice_control_button_released when the status is above 3 and commands+0x300 bit 0x10 is set,
  returns to the previous list when module+0x86ad8 is set (the list change callback), and reports the interaction to
  telemetry (verb from the flag, noun from the char * argument, tail jump to 0x1406d5c20).

## Run
- The core's `swofty::voice::run` finds a command of the active list by its name (the id above) or its phrase in the
  speech language, and posts a result with that keyword's phrase hash and confidence 1.0 through config+0x170, so the
  update runs it as a spoken one. With the core's recogniser it posts from the recogniser's slot 1 on the speech
  update, with the game's own recogniser from the caller's thread, as the Speech Platform worker does (the post takes
  the result's critical section).

## Inbox
- 2026-12-01 04:18 L3-voice: In game (Steam 1.0.145, r4 2026-12-01, Bahrain race): Voice_Is_CommandsAllowed (0x142f7d350) is 0 through the grid intro (the device chain at sess..+0x4b8+0x80 is null), 1 once the race runs with the player car under player control, 0 while the harness drives the player car (CarLive.is_ai set) and 0 after the player is disqualified. Participant +0x18 is 2 for all 20 cars in every one of those states, so 2 is not 'player in control'. enable_voice_commands (branding entry +0x124) is 1 on all 7 branding rows this fixture keeps; it is gamedb data, not a menu option or a save field. The game's voice command button is Radio / Voice Commands (RB on Xbox Preset 1); Push to Talk (R3) does not open the panel or start listening.
- 2026-12-01 04:18 L3-voice: Ui_Append_SelectableRow_DisplayNameTick display_name is a string id, not text: Voice_Build_CommandList passes the keyword's +0x70 field, and the row shows that id's language text (keyword Box, langdbId lng_voice_commands_box, shows 'Box This Lap', which is neither its name nor its en phrase; that +0x70 holds the langdbId is inferred from this, not read), and a row whose display_name has no language entry shows blank (seen in game for addon rows given raw phrase text, r4 2026-12-01).
