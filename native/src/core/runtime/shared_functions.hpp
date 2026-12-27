#pragma once

#include "core/runtime/build.hpp"

namespace runtime {

// Game functions that more than one part hooks or looks up, each part on its own: another part of the core, or a plugin.
// The first hook replaces the bytes the others would search for. So these are found once, ahead of every hook, and
// runtime::find answers from that. A signature two parts declare for one function belongs here.
inline const Sig S_DISPATCH{"Vm_Dispatch_BindingMessage", "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 28 8B 42 14 48 85 C0",
                            0x42c00e0};

inline const Sig S_ADDTABS{"Game_F1WorldActivityContainer_AddTabs",
                           "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC F8 00 00 00 C5 F8 29 B4 24 E0 00 00 00 49 89 CF B1 02 "
                           "E8 ?? ?? ?? ?? 48 8B 05 ?? ?? ?? ?? 80 78 38",
                           0x1a76130};

inline const Sig *const SHARED_FUNCTIONS[] = {&S_DISPATCH, &S_ADDTABS};

}
