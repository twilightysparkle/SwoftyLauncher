#include "core/guards/engine/ui_slots_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/files.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <string>

// UI tree size guard (the flatten at F1_25.exe+0x416d230 on Steam build 26566308).
//
// Before it walks a UI tree the game flattens it into 16-byte slots, a node's children named by 16-bit slot indices. A
// child placed past slot 65535 gets the low 16 bits of its index, so the walk reads an earlier slot in its place: a node
// it has walked already, until its stack fills (ui_walk_guard.cpp), or a slot holding another node's child indices, which
// it reads as a node (ACCESS_VIOLATION at +0x416a7af, report 10559 of ennis: a HUD of about 66466 slots).
//
// The flatten's loop over a node's children ends at the first child whose index does not fit: the node keeps the children
// before it, and the rest and everything under them have no slot, so they are not walked or drawn.
//
// The first drop of an opening of HUD customisation also shows a popup, naming the add-ons as the profile's last build did
// (hud_editor in the launcher's cache/overlay/<profile>/conflicts.json). The popup is a screen of its own.
//
// The loop is found by byte scan. SWOFTY_UI_SLOTS_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace slots = runtime::ui_slots;

const runtime::Sig S_CHILDREN{"ui_flatten_children",
                              "45 31 E4 49 8B 4D 00 44 89 E0 41 FF C4 66 45 89 74 47 0A 48 89 DA 45 89 F0 41 89 F9 E8 "
                              "?? ?? ?? ?? 41 89 C6 49 83 C5 08 49 39 ED 75 D6 0F B6 86 70 01 00 00 48 8B 54 24 20",
                              0x416d58d};

safetyhook::MidHook h_child;
uintptr_t exit_at = 0;
slots::Tally tally;
slots::Notice notice;

std::string hud_editor_text()
{
    json::Value doc;
    std::string index = runtime::read_file(runtime::under_swofty("registry/index.json"), size_t(16) << 20);
    const std::wstring &state = runtime::state_root();
    if (state.empty() || index.empty() || !json::parse(index, doc))
        return {};
    std::string profile = doc["profile"].str();
    if (profile.empty())
        return {};
    std::string report =
        runtime::read_file(state + L"cache\\overlay\\" + runtime::wide(profile) + L"\\conflicts.json", size_t(4) << 20);
    json::Value conflicts;
    if (report.empty() || !json::parse(report, conflicts))
        return {};
    return conflicts["hud_editor"].str();
}

void tell()
{
    if (notice.due(GetTickCount64()))
        runtime::popup_show(slots::TITLE, slots::body(hud_editor_text()), "swofty_core (HUD)");
}

void next_child(safetyhook::Context &c)
{
    if (slots::fits(static_cast<uint32_t>(c.r14)))
        return;
    size_t dropped = slots::drop(reinterpret_cast<const uintptr_t *>(c.r13), reinterpret_cast<const uintptr_t *>(c.rbp),
                                 reinterpret_cast<uint8_t *>(c.r15), static_cast<uint32_t>(c.r12));
    c.rip = exit_at;
    tell();
    uint64_t n = 0;
    if (tally.hit(n))
        swofty::log("[ui] tree size guard: a UI tree needs more than 65536 slots, the most the game can index; %zu of its "
                    "elements are not shown (stop %llu). Turn off the add-ons that add boards to the standings, such as TV "
                    "Timing Tower or Broadcast Eras",
                    dropped, (unsigned long long)n);
}

void setup()
{
    char v[16] = {};
    if (guards::env_off("SWOFTY_UI_SLOTS_GUARD", v)) {
        swofty::log("[ui] tree size guard off (SWOFTY_UI_SLOTS_GUARD=%s)", v);
        return;
    }
    uintptr_t at = runtime::find(S_CHILDREN, "ui tree size guard", "ui");
    if (!at) {
        swofty::log("[ui] tree size guard off: the flatten's child loop is not found on this build");
        return;
    }
    exit_at = at + slots::EXIT_AT;
    auto hooked = runtime::loader::install(h_child, at + slots::HOOK_AT, S_CHILDREN.what, next_child);
    if (!hooked) {
        swofty::log("[ui] tree size guard: the hook failed: %s", hooked.error.c_str());
        return;
    }
    swofty::log("[ui] tree size guard armed: a UI tree past 65536 slots leaves out what does not fit instead of crashing");
}

}

namespace runtime {

void ui_slots_guard_setup() { setup(); }

void ui_slots_menu_opened() { notice.opened(GetTickCount64()); }

}
