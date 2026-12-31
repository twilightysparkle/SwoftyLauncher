#include "core/guards/career/contract_talks_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/guards/skips.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/pages.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstring>

// Contract talks guard (the contract cards handler at F1_25.exe+0x2341c90 on Steam build 26566308, F1_25.exe+0x2340090 on
// the KB build).
//
// The handler is the release of the Driver Contracts screen's view model: it builds five cards, one for each of the screen's
// slots (ContractedDriver0, ContractedDriver1, ApproachedDriver0, ApproachedDriver1, SecretDriver), and posts them as
// ESDriverComsSlotsReported, which the game's analytics reads. For each slot the career has a record for, it asks the career
// (+0x1030, vtable +0x1c8) for the list of its entrants, looks the record's driver key (+0x5c) up in it and reads the team
// key at +0x58 of the entrant it found. A driver the list does not hold, or a record with no driver (0x3fff0000), leaves a
// null pointer that is read all the same: F1_25.exe+0x2342111 on Steam build 26566308 is the read for ContractedDriver1,
// reading 0x58 as the screen closes.
//
// A hook on each of the five reads hands a null read a stand-in entrant whose team key is a mark, and the handler runs on
// through its own release of the list. Once all five cards are built, a sixth hook makes each marked card the one the
// handler itself builds for a slot the career has no record for. The first such cards are logged.
//
// Each site is found by byte scan, and the guard installs nothing unless all six are found.
// SWOFTY_CONTRACT_TALKS_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace ct = runtime::contract_talks;

const runtime::Sig S_BUILT{"site_Career_ContractCards_Built",
                           "4C 8B 64 24 38 49 8B 84 24 C0 08 00 00 44 8B B0 B0 02 00 00",
                           0x2340b55,
                           runtime::Sig::addr,
                           0,
                           0,
                           0};

const runtime::Sig S_TEAM_0{"site_Career_ContractCards_TeamRead0",
                            "44 8B 52 58 0F B6 47 64 48 8D 0D ?? ?? ?? ?? 48 8B 04 C1",
                            0x2340337,
                            runtime::Sig::addr,
                            0,
                            0,
                            0};

const runtime::Sig S_TEAM_1{"site_Career_ContractCards_TeamRead1",
                            "8B 46 58 89 44 24 20 41 0F B6 44 24 64 48 8D 0D ?? ?? ?? ??",
                            0x2340511,
                            runtime::Sig::addr,
                            0,
                            0,
                            0};

const runtime::Sig S_TEAM_2{"site_Career_ContractCards_TeamRead2",
                            "44 8B 7A 58 41 0F B6 46 64 48 8D 0D ?? ?? ?? ??",
                            0x2340713,
                            runtime::Sig::addr,
                            0,
                            0,
                            0};

const runtime::Sig S_TEAM_3{"site_Career_ContractCards_TeamRead3",
                            "45 8B 76 58 41 0F B6 45 64 48 8D 0D ?? ?? ?? ??",
                            0x23408cf,
                            runtime::Sig::addr,
                            0,
                            0,
                            0};

const runtime::Sig S_TEAM_4{"site_Career_ContractCards_TeamRead4",
                            "45 8B 64 24 58 0F B6 45 64 48 8D 0D ?? ?? ?? ??",
                            0x2340aca,
                            runtime::Sig::addr,
                            0,
                            0,
                            0};

const ct::Entrant stand_in;
guards::LogFirst<ct::LOG_LIMIT> said("such cards");
safetyhook::MidHook h_built, h_team_0, h_team_1, h_team_2, h_team_3, h_team_4;

struct Game {
    bool read(uint64_t a, ct::Card &out) { return mem::read(static_cast<uintptr_t>(a), out); }

    bool write(uint64_t a, const ct::Card &card)
    {
        if (!runtime::pages::read_write_span(static_cast<uintptr_t>(a), sizeof card))
            return false;
        std::memcpy(reinterpret_cast<void *>(a), card.data(), sizeof card);
        return true;
    }
};

template <uintptr_t safetyhook::Context::*Entrant> void team_read(safetyhook::Context &c)
{
    if (!(c.*Entrant))
        c.*Entrant = reinterpret_cast<uintptr_t>(stand_in.bytes);
}

void cards_built(safetyhook::Context &c)
{
    Game game;
    ct::Emptied emptied = ct::empty_marked(game, c.rbx);
    for (size_t i = 0; i < emptied.count; i++)
        if (const guards::Line line = said.note())
            swofty::log("[career] %s%s", ct::line(emptied.drivers[i]).c_str(), line.tail);
}

bool place(safetyhook::MidHook &hook, uintptr_t at, const char *what, safetyhook::MidHookFn fn)
{
    const runtime::loader::Installed r = runtime::loader::install(hook, at, what, fn);
    if (!r)
        swofty::log("[career] contract talks guard: the hook failed: %s", r.error.c_str());
    return bool(r);
}

void setup()
{
    char v[16] = {};
    if (guards::env_off("SWOFTY_CONTRACT_TALKS_GUARD", v)) {
        swofty::log("[career] contract talks guard off (SWOFTY_CONTRACT_TALKS_GUARD=%s)", v);
        return;
    }
    const runtime::Sig *const sigs[] = {&S_TEAM_0, &S_TEAM_1, &S_TEAM_2, &S_TEAM_3, &S_TEAM_4, &S_BUILT};
    const safetyhook::MidHookFn reads[] = {team_read<&safetyhook::Context::rdx>, team_read<&safetyhook::Context::rsi>,
                                           team_read<&safetyhook::Context::rdx>, team_read<&safetyhook::Context::r14>,
                                           team_read<&safetyhook::Context::r12>};
    safetyhook::MidHook *const hooks[] = {&h_team_0, &h_team_1, &h_team_2, &h_team_3, &h_team_4};
    uintptr_t at[ct::CARDS + 1] = {};
    for (size_t i = 0; i <= ct::CARDS; i++) {
        at[i] = runtime::find(*sigs[i], "contract talks guard", "career");
        if (!at[i]) {
            swofty::log("[career] contract talks guard off: needs %s, which this build does not resolve", sigs[i]->what);
            return;
        }
    }
    if (!place(h_built, at[ct::CARDS], S_BUILT.what, cards_built))
        return;
    bool all = true;
    for (size_t i = 0; i < ct::CARDS; i++)
        all = place(*hooks[i], at[i], sigs[i]->what, reads[i]) && all;
    if (all)
        swofty::log("[career] contract talks guard armed: a contract card whose driver the career's entrant list does not hold "
                    "is left empty instead of faulting");
}

}

SWOFTY_HOOK_GUARD(contract_talks, "contract talks guard", setup)
