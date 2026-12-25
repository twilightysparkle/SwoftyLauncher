#pragma once
#include <cstdint>
#include <functional>
#include <string>

#include "platform.hpp"

// The camera of a restart after a red flag on a guest's screen. As a race goes back to its lights the game sets this view
// in the sim's own step, which a guest's game does not run. The rest of what the game shows then, its lights sequence
// and the lights page, stays out: the way back from that page needs a sim that runs. From reading the game, not seen
// running. Offsets: Steam and Epic 1.11.0 alike (rva 0x2286261 in the handler of event 0x57).
namespace f1m::restart {

// In the sim: its world and the kind of session.
inline constexpr uintptr_t WORLD = 0x98, KIND = 0x288;
inline constexpr uint8_t KIND_RACE = 6, KIND_SPRINT = 7;
inline constexpr uint8_t RESTART_VIEW = 0xd;

// The game's getter of its view manager and what sets the view, read from the calls its own handler makes.
struct Calls {
    uintptr_t views = 0, view = 0;
};
// Both 0 when the code at `site` (race.puppet.restart) is not laid out as expected.
Calls calls(Platform &p, uintptr_t site);

class Camera {
public:
    // Once a frame on the game's thread. `live`: the guest shows the host's race and this is on. Another `session` is
    // another one, also in the same sim.
    void follow(Platform &p, uintptr_t site, uintptr_t sim, unsigned session, bool live,
                const std::function<void(const std::string &)> &say);
    // Not followed for now: what the session does meanwhile begins nothing later.
    void leave() { before_ = 0; }

private:
    bool failed_ = false;
    uintptr_t sim_ = 0;
    unsigned session_ = 0;
    // The session's state a frame ago, 0 while it was not to be followed.
    uint8_t before_ = 0;
};

} // namespace f1m::restart
