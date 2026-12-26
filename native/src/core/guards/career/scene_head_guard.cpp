#include "core/guards/guard.hpp"

#include <swofty/mixin.hpp>

#include <cstdint>

// Career scene head guard (re/bindings/game/site_Game_CareerEvent_*.json).
//
// The scenes of the career hub send keys. SHOWDRIVERHEAD and HIDEDRIVERHEAD look for the player's driver in the world of
// the running career event, and Game_CareerEvent_OnEventKey hands that world on unchecked. When a key arrives while no
// event world is there, the game dies reading 0xa0 at F1_25.exe+0x72f0c10 (Steam 1.0.145) a few seconds after the hub
// opened.
//
// For a null world the guard goes on at the function's own end, where a key without a driver in the scene ends too. The
// rest of the scene runs. One cause is a driver look whose add-on is gone: the game then builds no scene for the
// player's driver. Others are not known. The guard does not bring the driver back into the scene.
//
// SWOFTY_SCENE_HEAD_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;

constexpr const char *MIXIN = "swofty_core.dll (career scene head guard)";
constexpr const char *SHOW = "site_Game_CareerEvent_ShowHeadWorld";
constexpr const char *HIDE = "site_Game_CareerEvent_HideHeadWorld";
constexpr const char *RETURN = "site_Game_CareerEvent_OnEventKeyReturn";
constexpr int LOG_FIRST = 4;

uintptr_t event_key_return = 0;
guards::LogFirst<LOG_FIRST> skipped{"skips"};

void head_world(SwoftyContext *c, const char *key)
{
    if (c->rcx)
        return;
    c->rip = event_key_return;
    if (auto line = skipped.note())
        swofty::log("[career] scene key %s skipped: the career event has no world%s", key, line.tail);
}

void show_head(SwoftyContext *c) { head_world(c, "SHOWDRIVERHEAD"); }
void hide_head(SwoftyContext *c) { head_world(c, "HIDEDRIVERHEAD"); }

guards::SiteGuard guard{guards::CoreSetId::scene_head,
                        {
                            .set = MIXIN,
                            .name = "[career] scene head guard",
                            .env = "SWOFTY_SCENE_HEAD_GUARD",
                            .keeps = {{RETURN, &event_key_return}},
                            .needs = {SHOW, HIDE, RETURN},
                            .mixins = {{SHOW, SWOFTY_MIXIN_SITE, 100, (void *)&show_head, nullptr},
                                       {HIDE, SWOFTY_MIXIN_SITE, 100, (void *)&hide_head, nullptr}},
                            .armed = "a career scene that shows or hides the driver's head without a world skips that "
                                     "step instead of faulting",
                        }};

}
