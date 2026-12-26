#include "core/guards/guard.hpp"

#include <swofty/mixin.hpp>

#include <cstdint>

// Lobby tab guard (re/bindings/game/site_Game_FrontendLobbyTab_Release*.json).
//
// The tab of the online lobby makes its data when it opens, and only for a running session: with no multiplayer context
// it makes none. Game_FrontendLobbyTabVm_ReleaseOwnedObjects reads the data unchecked when the tab closes, so leaving a
// room lobby at the moment it opens can end the game reading 0x68 at F1_25.exe+0x221148e (EA 1.0.145; +0x221810e on
// Steam 1.0.145). That the leave cleared the context is inferred from the order in one log.
//
// For a tab without data the guard goes on where the function itself goes after data that is already gone: it releases
// the tab's second object and returns, and the tab closes. The tab's events are signed off before that read. Reads of
// the data while the tab is open are not covered.
//
// SWOFTY_LOBBY_TAB_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;

constexpr const char *MIXIN = "swofty_core.dll (lobby tab guard)";
constexpr const char *DATA = "site_Game_FrontendLobbyTab_ReleaseData";
constexpr const char *MODE = "site_Game_FrontendLobbyTab_ReleaseMode";
constexpr int LOG_FIRST = 4;

uintptr_t release_mode = 0;
guards::LogFirst<LOG_FIRST> skipped{"closes"};

void release_data(SwoftyContext *c)
{
    if (c->rdi)
        return;
    c->rip = release_mode;
    if (auto line = skipped.note())
        swofty::log("[lobby] the lobby tab closed before it had its data, so there was none to release%s", line.tail);
}

guards::SiteGuard guard{guards::CoreSetId::lobby_tab,
                        {
                            .set = MIXIN,
                            .name = "[lobby] tab guard",
                            .env = "SWOFTY_LOBBY_TAB_GUARD",
                            .keeps = {{MODE, &release_mode}},
                            .needs = {DATA, MODE},
                            .mixins = {{DATA, SWOFTY_MIXIN_SITE, 100, (void *)&release_data, nullptr}},
                            .armed = "a lobby tab that closes before it has its data skips releasing it instead of "
                                     "faulting",
                        }};

}
