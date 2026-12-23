#pragma once
#include <cstdint>
#include <optional>
#include <string>

#include "events.hpp"
#include "platform.hpp"

// The game's replays of what just happened (URaceSimReplayManager). One has no
// recording of its own: the game keeps a list of clips, each the event it is of
// and the seconds of the race around it, sets the race's clock back into the
// sim's recording, plays it on and puts the clock where it was. A guest's
// recording is the host's, so its game can play the same clip once it has it in
// its list. Offsets: Steam 1.11.0, Epic 1.10.0 and 1.11.0 alike (rva 0x22cea40,
// 0x22d29b0).
namespace f1m::replay {

// In the notifications manager.
inline constexpr uintptr_t OF_MESSAGES = 0x450;
// In the replay manager: its sim, the list (data, count), the clip that is up,
// how far it is and whether it plays.
inline constexpr uintptr_t SIM = 0x118, CLIPS = 0x1b8, COUNT = 0x1c0, INDEX = 0x1d8, STATE = 0x1dd, RUNS = 0x1e0;
// In a clip, behind its event.
inline constexpr uintptr_t STRIDE = 0x38, START = 0x20, END = 0x24;
inline constexpr uint8_t LAST_STATE = 5;
inline constexpr int32_t MAX_CLIPS = 4096;
// How far apart, in seconds of the race, two games of a room may have the same
// clip.
inline constexpr float WITHIN = 3;
// Play's second argument when nothing plays before the clip.
inline constexpr uintptr_t PLAIN = 0xff;

struct Clip {
    uint8_t type = 0, car = events::NO_CAR, other = events::NO_CAR;
    float second = 0;
    bool operator==(const Clip &) const = default;
};

// The replay manager of the session on screen, 0 for none.
uintptr_t manager(Platform &p, uintptr_t messages, uintptr_t sim);
// Whether a replay is on screen, with its fades.
bool shows(Platform &p, uintptr_t manager);
// Whether the clip that is up plays and its end is still to come.
bool plays_on(Platform &p, uintptr_t manager);
// The clip that is up.
std::optional<Clip> current(Platform &p, uintptr_t manager);
// The clip this game has of what `like` is of: the nearest one of that event,
// else of anything else to that car then.
std::optional<int32_t> find(Platform &p, uintptr_t manager, const Clip &like);

// Ends the clip that is up by the game's own way: its tick ends one whose last
// second is over. The clip gets its end back once it is off the screen.
class Cut {
public:
    bool now(Platform &p, uintptr_t manager);
    void put_back(Platform &p, uintptr_t manager);
    // Whether a clip still waits for its end.
    bool pending() const { return index_ >= 0; }

private:
    uintptr_t manager_ = 0;
    int32_t index_ = -1;
    float end_ = 0;
};

} // namespace f1m::replay
