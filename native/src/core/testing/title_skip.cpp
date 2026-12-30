#include "core/testing/title_skip.hpp"

#include "core/runtime/hook_errors.hpp"
#include "core/runtime/runtime.hpp"
#include "core/testing/title_login_logic.hpp"
#include "core/testing/virtual_pad.hpp"

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <mutex>

namespace {

// StateIntro's onStateUpdate (FeFlow_StateIntro_OnUpdate 0x1436da4d0, slot 9 of vt_Sess_Intro 0x14585bff0,
// L1) waits until the title's sync point (state+0xcd0, sync_points.boot; Vm_SyncPoint_IsComplete 0x1442626c0, a
// protector thunk, found through the update's own call) has both bool nodes true: the request node +0x80 and the
// UI's node +0xa0, which the title's UI sets on a button. Then it sends its own request (kind 0x2e), which loads the
// profile and whose callback (FeFlow_StateIntro_OnEngaged) sets +0xef4, and the next update returns the
// front-end link. The core sets the two nodes with Vm_NodeSet_Bool (0x140973e20, (node, &value, 0, 0) as the
// sync point's own writes do) once the title's view exists ([[state+0xc88]+0x140]+0x198), so the game's own
// path runs from there.
// Steam 26566308 (46009bd3): the update is the same 213 instructions, every StateIntro field above at the same place,
// Vm_NodeSet_Bool the same 171, and Vm_SyncPoint_IsComplete's body the same node checks (+0x80, +0xa0, vt+0x20, +0x58, holder
// +8 / +0x10 / +0x38) on the same empty handle and bool type (re/tools/sigport.py --compare, sigverify.py --disp). The sync
// point is found from the update's call to it: its thunk's filler differs per build.
// EA App 1.0.145 (not in VERIFIED_LAYOUT): on its decrypted dump with the core's patches put back from the live run's
// loader.log (sigverify.py --restore), the update is the same 213 instructions, every StateIntro field above at the
// same place, and Vm_NodeSet_Bool the same 171. The sync point's protector-relocated body is aligned 68 of 69 with
// +0x80, +0xa0, vt+0x20, +0x58 and the holder's +8 / +0x10 / +0x38 in equal instructions; the other one is the
// protector's xor with its own global, on ecx (dead there) on the KB build and into the global on EA.
const runtime::Sig SIG_INTRO_UPDATE{"fe_flow.state_intro_on_update",
                                    "41 57 41 56 56 57 53 48 83 EC 70 48 89 D6 48 89 CF 48 8B 89 F8 0B 00 00", 0x36da4d0};
const runtime::Sig SIG_NODE_SET_BOOL{"vm.node_set_bool",
                                     "41 56 56 57 55 53 48 81 EC 20 03 00 00 F6 41 26 01 0F 85 ?? ?? ?? ?? 44 89 CB 44 89 C7 49 "
                                     "89 D6 48 89 CE 48 8B 49 58 48 8B 01 FF 50 38 84 DB 75 0E 0F B6 08",
                                     0x973e20};
const runtime::Sig SIG_SYNC_COMPLETE{
    "vm.sync_point_is_complete", "48 8D 8F D0 0C 00 00 E8 ?? ?? ?? ?? 84 C0", 0x42626c0, runtime::Sig::rel32, 7, 8, 5};
const runtime::Sig SIG_INTRO_VT{
    "session.intro", "48 8D 05 ?? ?? ?? ?? 48 89 01 48 81 C1 E0 0D 00 00", 0x585bff0, runtime::Sig::riprel, 0, 3, 7};
const runtime::Sig SIG_BOOL_TYPE{
    "vm.bool_type_desc", "48 8D 0D ?? ?? ?? ?? FF 50 10 39 C3 75 17 48 8B 07", 0x6129dc0, runtime::Sig::riprel, 0, 3, 7};
const runtime::Sig SIG_EMPTY_NODE{"vm.empty_node_handle",
                                  "0F 85 ?? ?? ?? ?? 48 8B 1D ?? ?? ?? ?? C5 F8 57 C0 C5 F8 29 44 24 30 48 C7 44 24 40 00 00 00 "
                                  "00 48 8D 15 ?? ?? ?? ?? 4C 8D 05",
                                  0x6ca0e90,
                                  runtime::Sig::riprel,
                                  39,
                                  42,
                                  7};

constexpr size_t INTRO_SYNC = 0xcd0, SYNC_REQUEST = 0x80, SYNC_UI = 0xa0, INTRO_SENT = 0xef3, INTRO_ENGAGED = 0xef4;

using IntroUpdate_t = uint32_t *(void *state, uint32_t *link);
using NodeSetBool_t = void(void *node, const uint8_t *value, int a3, int a4);
using SyncComplete_t = bool(void *sync);

struct Resolved {
    uintptr_t intro_update = 0, node_set_bool = 0, sync_complete = 0, intro_vt = 0, bool_type = 0, empty_node = 0;
} ga;

std::once_flag once;
safetyhook::InlineHook h_intro;
std::atomic<void *> intro_state{nullptr};
std::atomic<bool> title_wanted{false}, title_engaged{false}, title_set{false};
std::atomic<uint32_t> title_view{0};
std::string title_why = "not set up";

// The title's view only comes up once a player signed in, which a key press starts: the title's key listener (UIKL
// splash.start_key_listener, any_key) raises its event `pressed`, whose signals start the login flow on splash.Player,
// stop the video's timer and switch the listener off. The listener looks for that key in its update
// (Vm_UiControllerPrompt_Update 0x14422f530), which the UI only runs while it takes keys: it takes the first key or
// button that is down on any device, and nothing while that is the same one as last time. So a press of the pad gets
// lost when the game does not read the pad, when another device comes first, and while the video plays.
// The core raises the same event from the same update instead, with the arguments the game's own sign-in without a key
// uses (player 0, controller -1), and the profile then loads as after a press. All 511 instructions of the update and
// all 106 of the raise are the same on Steam 26566308 and on both EA App builds (re/tools/sigport.py --compare).
const runtime::Sig SIG_LISTENER_UPDATE{"vm.ui_controller_prompt_update",
                                       "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 18 01 00 00 4C 89 C6", 0x422f530};
const runtime::Sig SIG_RAISE_EVENT{"vm.raise_node_event_with_arg_pairs",
                                   "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 38 4C 89 4C 24 28 48 89 54 24 30 48 8B 69 30",
                                   0x4204f70};

// Ids are the djb2 of the node's path and of the event's name.
constexpr size_t NODE_ID = 0x10;
constexpr uint32_t START_KEY_LISTENER = 0x4ee085f9, EVENT_PRESSED = 0xc28afa9b;

using ListenerUpdate_t = void(void *el, void *input, int *range);
using RaiseEvent_t = void(void *el, const uint32_t *event, const char *key1, const void *value1, const char *key2,
                          const void *value2);

safetyhook::InlineHook h_listener;
uintptr_t raise_event = 0;
runtime::title::Login login;
bool login_hooked = false;

void listener_detour(void *el, void *input, int *range)
{
    h_listener.call<void>(el, input, range);
    if (*reinterpret_cast<uint32_t *>(static_cast<uint8_t *>(el) + NODE_ID) != START_KEY_LISTENER || !title_wanted.load() ||
        title_engaged.load() || title_view.load() != 2 || runtime::pad::gate().blocked() || !login.listening(GetTickCount64()))
        return;
    const uint32_t event = EVENT_PRESSED, player = 0;
    const int32_t controller = -1;
    reinterpret_cast<RaiseEvent_t *>(raise_event)(el, &event, "player_index", &player, "controller_uid", &controller);
    swofty::log("[title] signing the player in through the title's own key listener (try %d)", login.tries());
}

// While the title is wanted and signing in did nothing, or could not, the virtual pad holds a for 250 ms and lets go for
// 1750 ms, or 350 ms in a test's start, until the title engages.
std::atomic<uint64_t> press_after{3000};
std::atomic<uint64_t> wanted_at{0};
runtime::pad::Presser presser;
std::atomic<runtime::title::Pace> pace{runtime::title::Pace::player};

void press_tick()
{
    uint64_t now = GetTickCount64(), since = wanted_at.load();
    if (!since || now - since < press_after.load() || !runtime::pad::why().empty())
        return;
    if (login_hooked && !login.pad_due(now, pace.load())) {
        presser.stop(runtime::pad::gate());
        return;
    }
    int before = presser.count();
    presser.tick(now, runtime::pad::gate(), runtime::pad::A,
                 pace.load() == runtime::title::Pace::test ? presser.TEST_GAP : presser.GAP);
    if (!before && presser.count())
        swofty::log("[title] pressing the virtual pad's a for the player: %d sign-in(s) through the title's key listener, "
                    "which updated %llu time(s); the game is %s",
                    login.tries(), (unsigned long long)login.updates(), runtime::game_in_front() ? "in front" : "not in front");
}

uint8_t *addr_of(uintptr_t a) { return reinterpret_cast<uint8_t *>(a); }

// A live bool node: not null, not the empty handle, not read-only (+0x26 bit 0), valid (vt+0x20) and
// holding the bool type (as the sync point's own checks).
bool bool_node(void *node)
{
    void *empty = *reinterpret_cast<void **>(ga.empty_node);
    if (!node || node == empty || !runtime::readable(node, 0x60) || (static_cast<uint8_t *>(node)[0x26] & 1))
        return false;
    auto **vt = *static_cast<void ***>(node);
    if (!runtime::readable(vt, 0x28) || !reinterpret_cast<bool (*)(void *)>(vt[4])(node))
        return false;
    void *holder = static_cast<void **>(node)[0xb];
    if (!holder || !runtime::readable(holder, 8))
        return false;
    auto **hvt = *static_cast<void ***>(holder);
    void *type = reinterpret_cast<void *(*)(void *)>(hvt[1])(holder);
    auto *bool_type = addr_of(ga.bool_type);
    auto **tvt = *reinterpret_cast<void ***>(type);
    auto **bvt = *reinterpret_cast<void ***>(bool_type);
    return reinterpret_cast<int (*)(void *)>(tvt[2])(type) == reinterpret_cast<int (*)(void *)>(bvt[2])(bool_type);
}

bool node_value(void *node)
{
    void *holder = static_cast<void **>(node)[0xb];
    auto **hvt = *static_cast<void ***>(holder);
    return *reinterpret_cast<const char *(*)(void *)>(hvt[7])(holder) != 0;
}

// The player manager (NePlayerManager, [[state+0xc88]+0x140]): +0x198 the primary player, which the title's
// press makes (sign-in state +0x1f0: 1 or 4 starts the platform sign-in, 3 completes it), +0x1b0 the lead local
// player, a player's +0x1c0 platform user handle and +0x1c8 flags (bit 0 user set, bit 1 logged in). Logged as it
// changes; with SWOFTY_DIRECT_SIGNIN=1 the title's first update starts the sign-in itself.
constexpr size_t PM_PRIMARY = 0x198, PM_LEAD = 0x1b0, PM_CANDIDATE = 0x1d0, PM_SIGNIN = 0x1f0, PL_USER = 0x1c0, PL_FLAGS = 0x1c8;

namespace bp = runtime::build_proof;

// Written only with SWOFTY_DIRECT_SIGNIN=1, and not checked on EA App 1.0.145.
constexpr bp::Proof SIGNIN_STATE{"the player manager's sign-in state at +0x1f0", bp::proofs::VERIFIED_LAYOUT.builds};
constexpr bp::Gate SIGNIN_WRITE{"SWOFTY_DIRECT_SIGNIN", &SIGNIN_STATE};
constexpr bp::Proof STATE_INTRO{"StateIntro's state layout (+0xcd0, +0xef3, +0xef4)",
                                bp::proofs::VERIFIED_LAYOUT.builds | bp::bit(bp::Build::ea_1_0_145)};
constexpr bp::Gate TITLE_HELPER{"the title helper", &STATE_INTRO};

constexpr bp::Proof LISTENER{"the title's key listener (id at +0x10) and the event it raises",
                             bp::proofs::VERIFIED_LAYOUT.builds | bp::bit(bp::Build::ea_1_0_145)};
constexpr bp::Gate TITLE_LOGIN{"signing in at the title", &LISTENER};

uint8_t *player_manager(uint8_t *state)
{
    void *a = *reinterpret_cast<void **>(state + 0xc88);
    if (!a || !runtime::readable(a, 0x148))
        return nullptr;
    auto *m = *reinterpret_cast<uint8_t **>(static_cast<uint8_t *>(a) + 0x140);
    return m && runtime::readable(m, PM_SIGNIN + 8) ? m : nullptr;
}

void player_probe(uint8_t *state)
{
    static std::string last;
    static bool signin_tried = false;
    uint8_t *m = player_manager(state);
    if (!m)
        return;
    auto *primary = *reinterpret_cast<uint8_t **>(m + PM_PRIMARY);
    auto *lead = *reinterpret_cast<uint8_t **>(m + PM_LEAD);
    uint64_t user = 0;
    uint32_t flags = 0;
    if (lead && runtime::readable(lead, PL_FLAGS + 4)) {
        user = *reinterpret_cast<uint64_t *>(lead + PL_USER);
        flags = *reinterpret_cast<uint32_t *>(lead + PL_FLAGS);
    }
    uint32_t signin = *reinterpret_cast<uint32_t *>(m + PM_SIGNIN);
    void *candidate = *reinterpret_cast<void **>(m + PM_CANDIDATE);
    char line[200];
    snprintf(line, sizeof line, "sign-in state %u, candidate %p, primary %p, lead %p user %llx flags %x", signin, candidate,
             primary, lead, (unsigned long long)user, flags);
    if (last != line) {
        last = line;
        swofty::log("[title] player manager %p: %s", m, line);
    }
    char env[8] = {};
    if (!signin_tried && signin == 0 && !primary && GetEnvironmentVariableA("SWOFTY_DIRECT_SIGNIN", env, sizeof env) &&
        env[0] == '1' && runtime::holds(SIGNIN_WRITE)) {
        signin_tried = true;
        *reinterpret_cast<uint32_t *>(m + PM_SIGNIN) = 1;
        swofty::log("[title] SWOFTY_DIRECT_SIGNIN: player manager sign-in state set to 1");
    }
}

void title_nodes(uint8_t *state)
{
    void *view = nullptr;
    void *a = *reinterpret_cast<void **>(state + 0xc88);
    if (a && runtime::readable(a, 0x148)) {
        void *b = *reinterpret_cast<void **>(static_cast<uint8_t *>(a) + 0x140);
        if (b && runtime::readable(b, 0x1a0))
            view = *reinterpret_cast<void **>(static_cast<uint8_t *>(b) + 0x198);
    }
    title_view = view ? 1 : 2;
    if (!view)
        return;
    uint8_t *sync = state + INTRO_SYNC;
    const uint8_t one = 1;
    for (size_t off : {SYNC_REQUEST, SYNC_UI}) {
        void *node = *reinterpret_cast<void **>(sync + off);
        if (!bool_node(node) || node_value(node))
            continue;
        reinterpret_cast<NodeSetBool_t *>(ga.node_set_bool)(node, &one, 0, 0);
        swofty::log("[title] set the sync point's %s node (sync_points.boot) to true",
                    off == SYNC_REQUEST ? "request (+0x80)" : "ui (+0xa0)");
    }
    if (!title_set.exchange(true))
        swofty::log("[title] sync point complete -> %d; the title sends its own request next",
                    int(reinterpret_cast<SyncComplete_t *>(ga.sync_complete)(sync)));
}

// Where the title waits, once per change, so a log of a start that never passed it names the condition that was missing.
void log_state()
{
    static std::string last;
    std::string now = runtime::title::state();
    if (now == last)
        return;
    last = now;
    swofty::log("[title] %s", now.c_str());
}

uint32_t *intro_detour(void *state, uint32_t *link)
{
    auto *st = static_cast<uint8_t *>(state);
    if (intro_state.exchange(state) != state)
        swofty::log("[title] StateIntro %p", state);
    if (title_wanted.load() && !st[INTRO_ENGAGED]) {
        player_probe(st);
        title_nodes(st);
        press_tick();
        log_state();
    }
    uint32_t *r = h_intro.call<uint32_t *>(state, link);
    if (st[INTRO_ENGAGED] && !title_engaged.exchange(true)) {
        if (presser.count())
            runtime::pad::release();
        swofty::log("[title] engaged (StateIntro+0xef4 set by the title's request callback) after %d sign-in(s) through the "
                    "title's key listener and %d press(es) of the virtual pad's a; the front end comes next",
                    login.tries(), presser.count());
    }
    return r;
}

void login_setup()
{
    char env[8] = {};
    if (GetEnvironmentVariableA("SWOFTY_TITLE_LOGIN", env, sizeof env) && env[0] == '0') {
        swofty::log("[title] SWOFTY_TITLE_LOGIN=0: only the virtual pad presses the title");
        return;
    }
    uintptr_t update = runtime::find(SIG_LISTENER_UPDATE, "title", "title");
    raise_event = runtime::find(SIG_RAISE_EVENT, "title", "title");
    if (!runtime::proven(TITLE_LOGIN) || !update || !raise_event) {
        swofty::log("[title] the title's key listener is not known on this build; only the virtual pad presses the title");
        return;
    }
    auto h = safetyhook::InlineHook::create(addr_of(update), reinterpret_cast<void *>(listener_detour),
                                            safetyhook::InlineHook::StartDisabled);
    if (!h) {
        swofty::log("[title] hooking the title's key listener failed: %s; only the virtual pad presses the title",
                    runtime::hook_error(h.error()).c_str());
        return;
    }
    h_listener = std::move(*h);
    if (auto on = h_listener.enable(); !on) {
        swofty::log("[title] hooking the title's key listener failed: %s; only the virtual pad presses the title",
                    runtime::hook_error(on.error()).c_str());
        return;
    }
    login_hooked = true;
}

void title_setup()
{
    ga.intro_update = runtime::find(SIG_INTRO_UPDATE, "title", "title");
    ga.node_set_bool = runtime::find(SIG_NODE_SET_BOOL, "title", "title");
    ga.sync_complete = runtime::find(SIG_SYNC_COMPLETE, "title", "title");
    ga.intro_vt = runtime::find(SIG_INTRO_VT, "title", "title");
    ga.bool_type = runtime::find(SIG_BOOL_TYPE, "title", "title");
    ga.empty_node = runtime::find(SIG_EMPTY_NODE, "title", "title");
    if (!runtime::proven(TITLE_HELPER)) {
        title_why = "StateIntro's state layout (+0xcd0, +0xef3, +0xef4) is not verified on this build";
        return;
    }
    if (!ga.intro_update || !ga.intro_vt || !ga.node_set_bool || !ga.sync_complete || !ga.bool_type || !ga.empty_node) {
        title_why = "FeFlow_StateIntro_OnUpdate, Vm_NodeSet_Bool, Vm_SyncPoint_IsComplete or the bool node type did not "
                    "resolve on this build";
        return;
    }
    auto **vt = reinterpret_cast<void **>(ga.intro_vt);
    if (!runtime::readable(vt, 10 * 8) || vt[9] != addr_of(ga.intro_update)) {
        title_why = "vt_Sess_Intro slot 9 is not FeFlow_StateIntro_OnUpdate";
        return;
    }
    auto h = safetyhook::InlineHook::create(addr_of(ga.intro_update), reinterpret_cast<void *>(intro_detour));
    if (!h) {
        title_why = "the hook on FeFlow_StateIntro_OnUpdate failed";
        return;
    }
    h_intro = std::move(*h);
    title_why.clear();
    login_setup();
}

}

namespace runtime::title {

void setup() { std::call_once(once, title_setup); }

const std::string &why() { return title_why; }

void want(bool on, Pace for_whom)
{
    pace = for_whom;
    if (on == title_wanted.exchange(on))
        return;
    if (on) {
        runtime::pad::setup();
        runtime::pad::claim(runtime::pad::Owner::title, true);
        char env[16] = {};
        if (GetEnvironmentVariableA("SWOFTY_TITLE_PRESS_AFTER_MS", env, sizeof env))
            press_after = strtoull(env, nullptr, 10);
        wanted_at = GetTickCount64();
        if (!runtime::pad::why().empty())
            swofty::log("[title] the title is not pressed for the player, no virtual pad: %s", runtime::pad::why().c_str());
    } else {
        wanted_at = 0;
        runtime::pad::release();
        runtime::pad::claim(runtime::pad::Owner::title, false);
    }
}

bool wanted() { return title_wanted.load(); }

bool engaged() { return title_engaged.load(); }

std::string state()
{
    if (title_engaged.load())
        return "engaged";
    auto *st = static_cast<uint8_t *>(intro_state.load());
    if (!st)
        return "waiting: StateIntro has not updated since the title hook went in";
    if (title_view.load() != 1)
        return "waiting: the title's view ([[StateIntro+0xc88]+0x140]+0x198) is not up";
    if (st[INTRO_SENT])
        return "waiting: the title's request (kind 0x2e) has not called back (StateIntro+0xef3 set, +0xef4 not)";
    return title_set.load() ? "waiting: the sync point is set and StateIntro has not sent its request"
                            : "waiting: the sync point's nodes are not set yet";
}

uintptr_t node_set_bool() { return ga.node_set_bool; }

bool complete_sync(void *sync, const char *what)
{
    if (!ga.node_set_bool || !ga.sync_complete || !ga.bool_type || !ga.empty_node || !sync)
        return false;
    auto *s = static_cast<uint8_t *>(sync);
    const uint8_t one = 1;
    for (size_t off : {SYNC_REQUEST, SYNC_UI}) {
        void *node = *reinterpret_cast<void **>(s + off);
        if (!bool_node(node) || node_value(node))
            continue;
        reinterpret_cast<NodeSetBool_t *>(ga.node_set_bool)(node, &one, 0, 0);
        swofty::log("[title] set %s's %s node to true", what, off == SYNC_REQUEST ? "request (+0x80)" : "ui (+0xa0)");
    }
    return reinterpret_cast<SyncComplete_t *>(ga.sync_complete)(sync);
}

}
