#pragma once
#include <swofty/game/base.hpp>

namespace swofty::game {

using Hud_Factory_CreateElement_Size2e8_t = void(void *factory, void *a2, void **name, void **a4, void *a5, void **a6);
inline constexpr fn<"Hud_Factory_CreateElement_Size2e8", Hud_Factory_CreateElement_Size2e8_t> Hud_Factory_CreateElement_Size2e8{}; // L2 experimental
using Hud_Factory_CreateElement_Size338_t = void(void *factory, void *a2, void **name, void **a4, void **a5, void *a6);
inline constexpr fn<"Hud_Factory_CreateElement_Size338", Hud_Factory_CreateElement_Size338_t> Hud_Factory_CreateElement_Size338{}; // L2 experimental
using Hud_Factory_CreateElement_Size350_t = void(void *factory, void *a2, void **name, void **a4, void *a5, void **a6, void *a7);
inline constexpr fn<"Hud_Factory_CreateElement_Size350", Hud_Factory_CreateElement_Size350_t> Hud_Factory_CreateElement_Size350{}; // L2 experimental
using Hud_Factory_CreateElement_Size3e8_t = void(void *factory, void *a2, void **name, void **a4, void *a5, void **a6, void *a7);
inline constexpr fn<"Hud_Factory_CreateElement_Size3e8", Hud_Factory_CreateElement_Size3e8_t> Hud_Factory_CreateElement_Size3e8{}; // L2 experimental
using Hud_Factory_CreateElement_Sizef58_t = void *(void *factory, void *a2, void *a3, void *a4, void **a5, void *a6, void **a7);
inline constexpr fn<"Hud_Factory_CreateElement_Sizef58", Hud_Factory_CreateElement_Sizef58_t> Hud_Factory_CreateElement_Sizef58{}; // L2 experimental
inline constexpr address<"Hud_HideReasons_Add"> Hud_HideReasons_Add{}; // L2 experimental
using Hud_MfdVm_RefreshPanelAvailability_t = void(void *vm);
inline constexpr fn<"Hud_MfdVm_RefreshPanelAvailability", Hud_MfdVm_RefreshPanelAvailability_t> Hud_MfdVm_RefreshPanelAvailability{}; // L2 experimental
inline constexpr address<"Hud_PitStartClutchPrompt_Update"> Hud_PitStartClutchPrompt_Update{}; // L2 experimental
inline constexpr address<"Hud_PushProIncidentPointsMessage"> Hud_PushProIncidentPointsMessage{}; // L2 experimental
inline constexpr address<"Hud_RaceStartClutchPrompt_Update"> Hud_RaceStartClutchPrompt_Update{}; // L2 experimental
inline constexpr address<"Hud_ReplayHudVM_OnScreenDeactivated"> Hud_ReplayHudVM_OnScreenDeactivated{}; // L2 experimental
inline constexpr address<"Hud_SpectatorScreenVM_OnScreenDeactivated"> Hud_SpectatorScreenVM_OnScreenDeactivated{}; // L2 experimental
inline constexpr address<"Hud_StoryRaceEvent_Begin"> Hud_StoryRaceEvent_Begin{}; // L2 experimental
inline constexpr site<"site_Hud_PitEditorVm_StintTyreIndex"> site_Hud_PitEditorVm_StintTyreIndex{}; // L2 experimental
inline constexpr site<"site_Hud_PitEditorVm_StintUnchanged"> site_Hud_PitEditorVm_StintUnchanged{}; // L2 experimental

}
