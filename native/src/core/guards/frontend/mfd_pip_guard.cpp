#include "core/guards/frontend/mfd_pip_guard_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>

// MFD page pip guard (Vm_HudBaseViewModel_VSlot18, F1_25.exe+0x153e670 on Steam build 26566308).
//
// The HUD lights the pip of the open MFD page: holder = pips + page * 64, with no check against the six pips it has. The
// launcher's ADDONS MFD page is a seventh, so with it open the game writes "using_pip" through whatever follows the
// vector: ACCESS_VIOLATION at F1_25.exe+0x7b114e (Vm_Holder_SetCStr) when that memory is not empty. Core hands the game
// an empty holder for a page past the pips, which it sets nothing on; that page has no pip lit.
//
// SWOFTY_MFD_PIP_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace pip = runtime::mfd_pip;

const runtime::Sig S_COUNT_CHANGED{
    "mfd_pip_after_count", "48 C1 E1 06 48 03 8E F8 02 00 00 48 8D 15 ?? ?? ?? ?? E8 ?? ?? ?? ?? 8B 8E A0 02 00 00 39 CD 74",
    0x153dcc6};
const runtime::Sig S_PAGE_CHANGED{
    "mfd_pip_after_page", "89 AE A0 02 00 00 48 C1 E7 06 48 03 BE F8 02 00 00 48 8D 15 ?? ?? ?? ?? 48 89 F9 E8", 0x153dd06};

// Vm_Holder_SetCStr reads the node at +0x8 and does nothing with none.
uintptr_t empty_holder[pip::HOLDER_BYTES / sizeof(uintptr_t)];
std::atomic<bool> logged{false};
safetyhook::MidHook h_count;
safetyhook::MidHook h_leave;
safetyhook::MidHook h_page;

void redirect(const safetyhook::Context &c, uintptr_t &holder)
{
    uintptr_t end = *reinterpret_cast<const uintptr_t *>(c.rsi + pip::PIPS_END);
    if (!pip::past_pips(holder, end))
        return;
    if (!logged.exchange(true))
        swofty::log("[mfd] pip guard: MFD page %zu has no pip on the HUD; nothing is lit for it", pip::page_of(holder, end, 6));
    holder = reinterpret_cast<uintptr_t>(empty_holder);
}

void in_rcx(safetyhook::Context &c) { redirect(c, c.rcx); }

void in_rdi(safetyhook::Context &c) { redirect(c, c.rdi); }

void setup()
{
    char v[16] = {};
    if (guards::env_off("SWOFTY_MFD_PIP_GUARD", v)) {
        swofty::log("[mfd] pip guard off (SWOFTY_MFD_PIP_GUARD=%s)", v);
        return;
    }
    uintptr_t count = runtime::find(S_COUNT_CHANGED, "mfd pip guard", "mfd");
    uintptr_t page = runtime::find(S_PAGE_CHANGED, "mfd pip guard", "mfd");
    if (!count || !page) {
        swofty::log("[mfd] pip guard off: the pip update is not found on this build");
        return;
    }
    auto first = runtime::loader::install(h_count, count + pip::COUNT_HOOK_AT, S_COUNT_CHANGED.what, in_rcx);
    auto second = runtime::loader::install(h_leave, count + pip::LEAVE_HOOK_AT, S_COUNT_CHANGED.what, in_rcx);
    auto third = runtime::loader::install(h_page, page + pip::PAGE_HOOK_AT, S_PAGE_CHANGED.what, in_rdi);
    if (!first || !second || !third) {
        swofty::log("[mfd] pip guard: the hook failed: %s", (!first ? first : !second ? second : third).error.c_str());
        return;
    }
    swofty::log("[mfd] pip guard armed: an MFD page past the HUD's six pips lights none instead of writing past them");
}

}

namespace runtime {

void mfd_pip_guard_setup() { setup(); }

}
