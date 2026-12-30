#include "core/guards/guard.hpp"
#include "core/guards/session/splitscreen_finish_logic.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>

// Split-screen finish guard (splitscreen_finish_logic.hpp; report 11414, a go-kart race won in split screen).
//
// One hook on the two instructions that write the finisher's gesture: with no component or no in-car driver both are
// skipped, and only the gesture is lost. Three more hooks note why InCarDriverComponent's spawn step made no driver;
// they only read, and the guard works without them.
//
// SWOFTY_SPLITSCREEN_FINISH_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace sf = runtime::splitscreen_finish;
namespace mem = swofty::mem;

// The site is the `mov rax,[rax+0x38]` 20 bytes in.
const runtime::Sig S_GESTURE{"split-screen finish gesture",
                             "F6 C1 01 74 0F 48 8D 15 ?? ?? ?? ?? 48 89 C1 E8 ?? ?? ?? ?? 48 8B 40 38 C7 80 D8 1A 00 00 14 00 "
                             "00 00",
                             0x2d8ebd9,
                             runtime::Sig::addr,
                             0,
                             20,
                             0};

// The spawn step's three refusals, each where its failure path starts. rsi is the step's this, ebp the car index.
const runtime::Sig S_NO_ENTRANT{"in-car driver spawn without an entrant",
                                "48 C1 E0 04 4C 8B 64 01 08 E9 ?? ?? ?? ?? 80 3D ?? ?? ?? ?? 01 0F 85 ?? ?? ?? ?? B8 4F 00 "
                                "00 00",
                                0x3a7468,
                                runtime::Sig::addr,
                                0,
                                14,
                                0};
// The driver is at [rsp+0x58], the team entry in r12.
const runtime::Sig S_NO_DRIVER{"in-car driver spawn without a driver",
                               "4C 8B 7C 01 08 EB ?? 80 3D ?? ?? ?? ?? 01 0F 85",
                               0x3a75c2,
                               runtime::Sig::addr,
                               0,
                               7,
                               0};
// Passed by every spawn that found both: r15 is the team's animation set, its name at [r12+0x18].
const runtime::Sig S_ANIMATION{"in-car driver spawn animation set",
                               "45 31 FF 80 3D ?? ?? ?? ?? 01 75 ?? B8 4F 00 00 00",
                               0x3a7626,
                               runtime::Sig::addr,
                               0,
                               3,
                               0};

safetyhook::MidHook h_gesture, h_no_entrant, h_no_driver, h_animation;
constinit sf::Notes notes;
constinit SRWLOCK notes_lock = SRWLOCK_INIT;
constinit std::atomic<bool> caught{false};
constinit uintptr_t resume_at = 0;

void note(const sf::Note &n)
{
    AcquireSRWLockExclusive(&notes_lock);
    notes.add(n);
    ReleaseSRWLockExclusive(&notes_lock);
}

void no_entrant(safetyhook::Context &c) { note({.self = c.rsi, .why = sf::Refusal::entrant, .car = uint32_t(c.rbp)}); }

void no_driver(safetyhook::Context &c)
{
    uintptr_t driver = 0;
    mem::read(c.rsp + 0x58, driver);
    note({.self = c.rsi,
          .why = sf::Refusal::driver,
          .car = uint32_t(c.rbp),
          .has_driver = driver != 0,
          .has_team_entry = c.r12 != 0});
}

void animation(safetyhook::Context &c)
{
    if (c.r15)
        return;
    sf::Note n{.self = c.rsi, .why = sf::Refusal::animation, .car = uint32_t(c.rbp)};
    uintptr_t name = 0;
    if (mem::read(c.r12 + 0x18, name)) {
        for (size_t i = 0; i + 1 < sf::kTeam && mem::read(name + i, n.team[i]) && n.team[i]; i++) {
        }
        n.team[sf::kTeam - 1] = 0;
    }
    note(n);
}

void gesture(safetyhook::Context &c)
{
    const auto *component = reinterpret_cast<const void *>(c.rax);
    if (!sf::driver_missing(component))
        return;
    c.rip = resume_at;
    if (caught.exchange(true))
        return;
    AcquireSRWLockShared(&notes_lock);
    const sf::Note n = notes.of(c.rax);
    ReleaseSRWLockShared(&notes_lock);
    char why[160];
    sf::describe(n, why, sizeof why);
    swofty::log("[splitscreen] finish guard: the finished car has no in-car driver to gesture with, so the gesture is "
                "skipped (component %p): %s; logged once",
                component, why);
}

bool note_on(safetyhook::MidHook &hook, const runtime::Sig &sig, safetyhook::MidHookFn fn)
{
    const uintptr_t at = runtime::find(sig, "finish guard driver note off", "splitscreen");
    if (!at)
        return false;
    const runtime::loader::Installed r = runtime::loader::install(hook, at, sig.what, fn);
    if (!r)
        swofty::log("[splitscreen] finish guard driver note off: the hook failed: %s", r.error.c_str());
    return bool(r);
}

void setup()
{
    char v[16] = {};
    if (guards::env_off("SWOFTY_SPLITSCREEN_FINISH_GUARD", v)) {
        swofty::log("[splitscreen] finish guard off (SWOFTY_SPLITSCREEN_FINISH_GUARD=%s)", v);
        return;
    }
    // A pattern that does not match exactly once is logged by find, in one line that says the guard is off.
    const uintptr_t at = runtime::find(S_GESTURE, "finish guard off", "splitscreen");
    if (!at)
        return;
    resume_at = at + sf::kResume;
    const runtime::loader::Installed r = runtime::loader::install(h_gesture, at, S_GESTURE.what, gesture);
    if (!r) {
        swofty::log("[splitscreen] finish guard off: the hook failed: %s", r.error.c_str());
        return;
    }
    const int noted = int(note_on(h_no_entrant, S_NO_ENTRANT, no_entrant)) + int(note_on(h_no_driver, S_NO_DRIVER, no_driver)) +
                      int(note_on(h_animation, S_ANIMATION, animation));
    swofty::log("[splitscreen] finish guard armed: a split-screen finisher with no in-car driver gets no finish gesture "
                "instead of closing the game (%d of 3 driver notes on)",
                noted);
}

}

SWOFTY_HOOK_GUARD(splitscreen_finish, "split-screen finish guard", setup)
