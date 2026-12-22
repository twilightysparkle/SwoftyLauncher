#include "core/guards/engine/ui_root_children_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/pages.hpp"
#include "core/runtime/runtime.hpp"

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstring>

// UI root children guard (Ui_LayoutTrees_RemoveRoot, F1_25.exe+0x4168d50 on Steam build 26566308).
//
// A registered UI tree is flattened into 16-byte slots and every element keeps a pointer to its slot (+0x1a8), but a
// slot keeps its child count in one byte. Removing the tree walks the slots by those counts, so under an element with n
// children it forgets the slot pointer only of the first n % 256 and their subtrees, then frees the slots. An element
// it missed writes into the freed buffer when it is released: ACCESS_VIOLATION at F1_25.exe+0x133db6e2 or +0x43700c6 as
// a session ends, or a silent heap write. Seen with an add-on's wheel screen of 303 children under one element.
//
// Before the game removes a tree with such an element, core reads the tree's own slots, which still hold every child it
// was flattened with, and clears the slot pointer of each element that still points at its slot. A tree with up to 255
// children under every element is only read.
//
// Not covered: the walk that lays a changed tree out again (Ui_LayoutTree_Walk) frees the old buffer without clearing
// the pointer of an element taken off the tree since it was flattened.
//
// SWOFTY_UI_ROOT_CHILDREN_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace rc = runtime::ui_root_children;

constexpr char REMOVE_ROOT[] =
    "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 88 02 00 00 C5 79 7F 8C 24 70 02 00 00 C5 79 7F 84 24 60 02 00 00 C5 F9 7F "
    "BC 24 50 02 00 00 C5 F9 7F B4 24 40 02 00 00 48 89 D6 49 89 CF 48 8B 41 40 48 8B 49 48";

const runtime::Sig S_REMOVE{"ui_root_children_remove_root", REMOVE_ROOT, 0x4166780};

std::atomic<bool> logged{false};
safetyhook::MidHook h_remove;

void remove_root(safetyhook::Context &c)
{
    auto readable = [](uintptr_t p, size_t n) { return runtime::readable(reinterpret_cast<const void *>(p), n); };
    rc::Result r = rc::release(readable, c.rcx, c.rdx);
    if (r.cleared && !logged.exchange(true))
        swofty::log("[ui] root children: cleared the slot pointer of %llu element(s) before tree %d was freed (root %llx, "
                    "%llu children under one element, past the 255 the game counts)",
                    (unsigned long long)r.cleared, r.tree, (unsigned long long)r.root, (unsigned long long)r.widest);
}

void setup()
{
    char v[16] = {};
    if (guards::env_off("SWOFTY_UI_ROOT_CHILDREN_GUARD", v)) {
        swofty::log("[ui] root children guard off (SWOFTY_UI_ROOT_CHILDREN_GUARD=%s)", v);
        return;
    }
    uintptr_t at = runtime::find(S_REMOVE, "root children guard", "ui");
    if (!at) {
        swofty::log("[ui] root children guard off: %s is not found on this build", S_REMOVE.what);
        return;
    }
    auto hooked = runtime::loader::install(h_remove, at, S_REMOVE.what, remove_root);
    if (!hooked) {
        swofty::log("[ui] root children guard: the hook failed: %s", hooked.error.c_str());
        return;
    }
    swofty::log("[ui] root children guard armed: removing a UI tree also releases the elements past the 255 children its "
                "slots count");
}

}

namespace runtime {

void ui_root_children_flow(uint32_t to, const char *name)
{
    if (to == 1 && name && !std::strcmp(name, "StateLoadSession"))
        logged = false;
}

}

SWOFTY_HOOK_GUARD(ui_root_children, "UI root children guard", setup)
