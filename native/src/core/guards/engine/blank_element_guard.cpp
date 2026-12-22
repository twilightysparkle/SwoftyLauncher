#include "core/guards/engine/blank_element_logic.hpp"
#include "core/guards/mid_hook.hpp"
#include "core/runtime/pages.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstdio>
#include <mutex>
#include <string>
#include <utility>

// Blank UI element guard (re/db/functions.tsv Vm_Instantiate_ElementDefTree).
//
// The UI builds a screen's elements from a tree of definitions, asking a table of factories for the one that handles a
// definition's 16-byte type name and calling it with no check that there is one. A definition whose slot was never
// filled has an empty type name, so the lookup misses and the call reads address 0: ACCESS_VIOLATION at
// F1_25.exe+0x4165afd on Steam build 26566308, seen while a race session built its HUD.
//
// At the miss (r13 = the factory) the guard takes the function's own return, whose result still holds no element. Most
// callers take that: the one element is missing and the rest of the screen builds. Three calls in the screen builder
// (returns at +0x417ca3e, +0x417ccea and +0x417cfb8) go on to use the element as a root or as a parent; where its
// result is empty there, the guard takes the builder's exit for a definition it cannot look up (+0x417d2fb), so the
// rest of that screen is not built. The two crashes this was written for came through the call at +0x417df8e, which
// takes a missing element.
//
// The log names each missing definition once per screen: its name, type and id, the path of definitions above it
// (parent at +0x38, name at +0x50) and how many of its parent's definitions are blank. The screen is the newest one the
// game opened (ui.cpp's open hook), which is what tells an add-on's screen from the game's.
//
// The sites are found by byte scan and the return is checked byte for byte before any hook goes in; the factory call is
// only hooked once the three callers are.
// SWOFTY_BLANK_ELEMENT_GUARD=0 turns it off.

namespace {

namespace be = runtime::blank_element;

const runtime::Sig S_FACTORY{"site_Ui_ElementFactoryCall",
                             "45 31 ED 48 89 D9 E8 ?? ?? ?? ?? 49 8B 45 00 4C 89 E9 FF 50 08 48 89 C3",
                             0x416352d,
                             runtime::Sig::addr,
                             0,
                             0xb,
                             0};

const runtime::Sig S_ROOT{"site_Ui_ElementRootResult",
                          "4C 8B 6C 24 68 49 8B 45 00 4C 89 E9 FF 50 28 48 89 D9 4C 89 EA 49 89 E8 E8",
                          0x417a46e,
                          runtime::Sig::addr,
                          0,
                          0,
                          0};

const runtime::Sig S_ATTACH{"site_Ui_ElementChildAttach",
                            "48 89 D9 4C 89 EA 49 89 E8 E8 ?? ?? ?? ?? 48 8B 53 48",
                            0x417a782,
                            runtime::Sig::addr,
                            0,
                            0,
                            0};

const runtime::Sig S_PATH{
    "site_Ui_ElementPathResult", "48 8B 4C 24 68 49 89 CD 48 8B 01 FF 50 28", 0x417a9e8, runtime::Sig::addr, 0, 0, 0};

const runtime::Sig S_STOP{"site_Ui_ElementBuildStop",
                          "4C 8B 74 24 48 49 8B 06 48 8D 94 24 A0 00 00 00 4C 89 F1 FF 50 20",
                          0x417ad2b,
                          runtime::Sig::addr,
                          0,
                          0,
                          0};

uintptr_t exit_at = 0;
uintptr_t stop_at = 0;
std::mutex lock;
char screen[be::NAME_BYTES + 1] = "none yet";
be::Cases left_out;
be::Cases stopped;
safetyhook::MidHook h_factory;
safetyhook::MidHook h_root;
safetyhook::MidHook h_attach;
safetyhook::MidHook h_path;

void stop_without(safetyhook::Context &c, uint64_t element)
{
    if (!be::has_no_element(element))
        return;
    {
        std::lock_guard<std::mutex> held(lock);
        if (stopped.first(be::case_key(screen)))
            swofty::log("[session] blank UI element: the screen \"%s\" cannot be built without the missing element, so "
                        "the rest of it is left out",
                        screen);
    }
    c.rip = stop_at;
}

void root_result(safetyhook::Context &c) { stop_without(c, *reinterpret_cast<const uint64_t *>(c.rsp + 0x68)); }

void attach_child(safetyhook::Context &c) { stop_without(c, c.r13); }

void path_result(safetyhook::Context &c) { stop_without(c, *reinterpret_cast<const uint64_t *>(c.rsp + 0x68)); }

bool hook_callers(uintptr_t root_at, uintptr_t attach_at, uintptr_t path_at)
{
    auto root = safetyhook::MidHook::create(reinterpret_cast<void *>(root_at), root_result);
    auto attach = safetyhook::MidHook::create(reinterpret_cast<void *>(attach_at), attach_child);
    auto path = safetyhook::MidHook::create(reinterpret_cast<void *>(path_at), path_result);
    if (!root || !attach || !path)
        return false;
    h_root = std::move(*root);
    h_attach = std::move(*attach);
    h_path = std::move(*path);
    return true;
}

void factory_call(safetyhook::Context &c)
{
    if (!be::has_no_factory(c.r13))
        return;
    const be::Definition d =
        be::describe(c.r14, [](uintptr_t at, size_t n) { return runtime::readable(reinterpret_cast<const void *>(at), n); });
    {
        std::lock_guard<std::mutex> held(lock);
        if (left_out.first(
                be::case_key(std::string(screen) + '\n' + d.path + '\n' + d.name + '\n' + d.type + '\n' + std::to_string(d.id))))
            swofty::log("[session] blank UI element: left out \"%s\" (type \"%s\", id 0x%08x) under \"%s\" on screen "
                        "\"%s\"; %u of the %u definitions there have no type",
                        d.name.c_str(), d.type.c_str(), d.id, d.path.c_str(), screen, d.blank, d.siblings);
    }
    c.rip = exit_at;
}

uintptr_t site()
{
    uintptr_t at = runtime::find(S_FACTORY, "blank UI element guard", "session");
    if (!at || !be::is_exit(reinterpret_cast<const void *>(at + be::EXIT_FROM_SITE))) {
        swofty::log("[session] blank UI element guard off: needs %s and the return after it, which this build does not "
                    "resolve",
                    S_FACTORY.what);
        return 0;
    }
    uintptr_t root_at = runtime::find(S_ROOT, "blank UI element guard", "session");
    uintptr_t attach_at = runtime::find(S_ATTACH, "blank UI element guard", "session");
    uintptr_t path_at = runtime::find(S_PATH, "blank UI element guard", "session");
    stop_at = runtime::find(S_STOP, "blank UI element guard", "session");
    if (!root_at || !attach_at || !path_at || !stop_at || !hook_callers(root_at, attach_at, path_at)) {
        swofty::log("[session] blank UI element guard off: the callers that need the element could not be guarded");
        return 0;
    }
    exit_at = at + be::EXIT_FROM_SITE;
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[session] blank UI element guard",
    .env = "SWOFTY_BLANK_ELEMENT_GUARD",
    .site = site,
    .destination = factory_call,
    .hook = h_factory,
    .armed = "a UI definition with no known type is left out of its screen instead of faulting",
};

}

namespace runtime {

void blank_element_screen(const char *name)
{
    if (!name || !*name)
        return;
    std::lock_guard<std::mutex> held(lock);
    std::snprintf(screen, sizeof screen, "%s", name);
}

}

SWOFTY_MID_HOOK_GUARD(blank_element, "blank UI element guard", spec)
