#include "core/diagnostics/finish_stall_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>

static int failures;

#define CHECK(cond, msg)                                                                                                         \
    do {                                                                                                                         \
        if (cond) {                                                                                                              \
            printf("ok  : %s\n", msg);                                                                                           \
        } else {                                                                                                                 \
            printf("FAIL: %s\n", msg);                                                                                           \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

namespace fs = runtime::finish_stall;

static const fs::Flow SCENE{1, 0x100, "#cd454e36"}, WINNER{2, 0x200, "SessionStateWinnerSequence"},
    HUB{3, 0, "SessionStateCareerHubUpdate"}, LOAD{4, 0, "StateLoadSession"}, UNLOAD{5, 0, "StateUnloadSession"};

// Polls once a second from `from` for `seconds`; true when any poll was due.
template <class T> static bool run(T &watch, uint64_t &now, unsigned seconds, bool counting = true, bool seen = false)
{
    bool due = false;
    for (unsigned i = 0; i < seconds; ++i)
        due |= watch.poll(now += 1000, counting, seen);
    return due;
}

static void finish()
{
    uint64_t now = 1000;
    fs::Finish f;
    f.flow(SCENE, fs::ENTERING);
    CHECK(!run(f, now, 90), "without the flag nothing is due");
    f.flag(true);
    CHECK(!run(f, now, 90), "nor with no state Entering since the flag");
    f.flow(WINNER, fs::ENTERING);
    CHECK(!run(f, now, 90, true, true), "a cutscene longer than a minute says nothing");
    f.flow(WINNER, fs::UPDATING);
    f.flow(SCENE, fs::ENTERING);
    CHECK(!run(f, now, 90, false), "paused, loading and not drawing do not count");
    CHECK(!run(f, now, 50) && run(f, now, 15), "a state Entering for a minute is due");
    CHECK(f.stuck().name == "#cd454e36" && f.chain() == "#cd454e36", "and is the one named");
    CHECK(!run(f, now, 200), "once a session");
    f.flag(true);
    CHECK(!run(f, now, 90), "a flag that stays out does not arm again");

    fs::Finish g;
    g.flag(true);
    g.flow(SCENE, fs::ENTERING);
    g.flow(UNLOAD, fs::ENTERING);
    CHECK(!run(g, now, 90), "the session's end disarms it");

    fs::Finish r;
    r.flag(true);
    r.flow(SCENE, fs::ENTERING);
    r.flag(false);
    CHECK(!run(r, now, 90), "a restart takes the flag back in and disarms it");
}

static void hub()
{
    uint64_t now = 1000;
    fs::Hub h;
    CHECK(!run(h, now, 200), "a hub that never closed says nothing");
    h.left();
    h.flow(HUB, 0);
    h.flow(SCENE, fs::ENTERING);
    CHECK(!run(h, now, 170) && run(h, now, 15) && h.latest().name == "#cd454e36",
          "three minutes of nothing after the hub is due");
    CHECK(!run(h, now, 200), "once a session");
    h.flow(LOAD, fs::ENTERING);
    h.left();
    CHECK(!run(h, now, 90) && !run(h, now, 1, true, true) && !run(h, now, 200), "a scene after 90 s says nothing");
    h.flow(LOAD, fs::ENTERING);
    h.left();
    CHECK(!run(h, now, 10) && !run(h, now, 1, true, true) && !run(h, now, 200), "a cutscene or a driving camera ends the wait");
    h.left();
    h.flow(HUB, fs::ENTERING);
    CHECK(!run(h, now, 200), "so does the hub coming back");
    h.left();
    CHECK(!run(h, now, 200, false), "paused time does not count");
}

static void fields()
{
    std::map<uint64_t, uint8_t> memory;
    auto read = [&](uint64_t at, void *out, size_t n) {
        for (size_t i = 0; i < n; ++i) {
            auto it = memory.find(at + i);
            if (it == memory.end())
                return false;
            static_cast<uint8_t *>(out)[i] = it->second;
        }
        return true;
    };
    auto put = [&](uint64_t at, uint64_t v, size_t n) {
        for (size_t i = 0; i < n; ++i)
            memory[at + i] = uint8_t(v >> (8 * i));
    };
    CHECK(fs::class_of(0, 0, 0, 0) == fs::Class::other && fs::class_of(7, 0, 7, 0) == fs::Class::cutscene &&
              fs::class_of(8, 0, 7, 9) == fs::Class::other,
          "a class is its update function, and none where it was not found");
    CHECK(fs::fields(read, fs::Class::other, 0x1000).empty(), "another state has no fields");
    put(0x1000 + 0x1020, 2, 1);
    put(0x1000 + 0xee9, 1, 1);
    put(0x1000 + 0x1040, 0x8000, 8);
    put(0x8130, 2, 4);
    CHECK(fs::fields(read, fs::Class::cutscene, 0x1000) ==
              "SessionStateCutsceneLocationLoad 1020=2 1021=? 1028=? ee9=1 1040->130=2 134=?",
          "what does not read is a question mark");
    CHECK(fs::fields(read, fs::Class::on_track, 0x1000) ==
              "SessionStateOnTrackCutsceneLocationLoad 1020=2 1021=? 1028=? ee9=1 1040=0",
          "the on track state is a byte");
    CHECK(fs::rva_text(0x140001000, 0x140000000) == "0x1000" && fs::rva_text(0, 0x140000000) == "?", "addresses as rvas");
}

int main()
{
    finish();
    hub();
    fields();
    return failures ? 1 : 0;
}
