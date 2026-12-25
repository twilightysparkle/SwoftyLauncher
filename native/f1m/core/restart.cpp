#include "restart.hpp"

#include <cstring>

#include "race.hpp"
#include "recording.hpp"

namespace f1m::restart {
namespace {

uintptr_t callee(Platform &p, uintptr_t at)
{
    uint8_t code[5] = {};
    int32_t rel = 0;
    if (!p.read(at, code, sizeof code) || code[0] != 0xe8)
        return 0;
    std::memcpy(&rel, code + 1, sizeof rel);
    return at + sizeof code + static_cast<intptr_t>(rel);
}

} // namespace

Calls calls(Platform &p, uintptr_t site)
{
    if (!site)
        return {};
    const Calls c{callee(p, site + 0x5f), callee(p, site + 0x6c)};
    return c.views && c.view ? c : Calls{};
}

void Camera::follow(Platform &p, uintptr_t site, uintptr_t sim, unsigned session, bool live,
                    const std::function<void(const std::string &)> &say)
{
    if (sim != sim_ || session != session_) {
        *this = {};
        sim_ = sim;
        session_ = session;
    }
    uint8_t state = 0, kind = 0;
    if (!live || !sim || !p.get(sim + sim::SESSION_TYPE, &state)) {
        before_ = 0;
        return;
    }
    const uint8_t before = before_;
    before_ = state;
    if (failed_ || before != recording::STATE_RACES || state != recording::STATE_LIGHTS || !p.get(sim + KIND, &kind) ||
        (kind != KIND_RACE && kind != KIND_SPRINT))
        return;
    const Calls c = calls(p, site);
    uintptr_t world = 0, views = 0, ret = 0;
    const char *why = !c.view                                         ? "the game's code for it is not laid out as expected"
                      : !p.get(sim + WORLD, &world) || !world         ? "the race has no world"
                      : !p.call(c.views, world, 0, 0, &views)         ? "the game's getter of its views faulted"
                      : !views                                        ? "the race has no views"
                      : !p.call(c.view, views, RESTART_VIEW, 0, &ret) ? "the game faulted as it set the view"
                                                                      : nullptr;
    failed_ = why;
    say(why ? std::string("race.puppet: the restart camera is off for this session: ") + why
            : "race.puppet: the restart camera is set");
}

} // namespace f1m::restart
