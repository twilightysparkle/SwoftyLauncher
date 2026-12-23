#include "core/guards/overlay/pad_focus.hpp"

#include "core/frontend/view_state.hpp"
#include "core/guards/guard.hpp"
#include "core/hud/focus_hold.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <xinput.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <mutex>
#include <string>

// Pad focus hold (re/bindings/fe_input/site_FeInput_XInput_PollResult.json, re/bindings/game/Game_ScePad_ReadData.json).
//
// F1 25 reads a pad in one of three places. FeInput_XInput_PollState holds its only XInputGetState call, which Xbox pads
// and Steam Input's emulated pads go through; site_FeInput_XInput_PollResult is the instruction after it (eax = result,
// rsi = the object: user index at rsi+8, XINPUT_STATE at rsi+0xc). Game_ScePad_ReadData is
// libScePad's read of a PlayStation pad. Everything else is IDirectInputDevice8::GetDeviceState, which the overlay
// already hooks (core/hud/overlay/joy.cpp). Each is changed after the game's own read, so an addon's reads and the
// overlay's still see the controller. A wheel is never touched: an XInput device of the wheel subtype and a DirectInput
// device that is not a gamepad are passed through, and force feedback goes through none of these reads.
//
// Nothing is changed unless the focus holder asked (SwoftyOverlay::hold_pads), and nothing while the car can be driven:
// a session that is not paused.
//
// SWOFTY_PAD_FOCUS_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace fh = hud::focus_hold;

constexpr const char *MIXIN = "swofty_core.dll (pad focus hold)";
constexpr const char *PS_MIXIN = "swofty_core.dll (PlayStation pad focus hold)";
constexpr const char *ENV = "SWOFTY_PAD_FOCUS_GUARD";
constexpr const char *XINPUT_SITE = "site_FeInput_XInput_PollResult";
constexpr const char *SCE_READ = "Game_ScePad_ReadData";
constexpr size_t OBJ_USER = 0x8;
constexpr size_t OBJ_STATE = 0xc;
constexpr int LINES = 64;
constexpr int DEVICES = 16;

using SceRead = uint32_t(int handle, void *data);
SceRead *original_sce = nullptr;

struct Slot {
    uintptr_t id = 0;
    fh::Source source = fh::XINPUT;
    uint64_t seen = 0;
    fh::Device device;
    uint32_t checked = ~0u;
    bool exempt = false;
};

struct State {
    std::mutex lock;
    // Any addon's focus, for the log; and the focus of an addon that asked for controllers to be held.
    fh::Gate logged, gate;
    bool asked = false;
    fh::Period period;
    std::string owner;
    uint64_t began = 0;
    uint32_t reported = 0;
    Slot slots[DEVICES];
    int held_lines = 0, released_lines = 0;
    bool gamepad_seen = false;
    std::atomic<bool> watching{false};
};

State &state()
{
    static State *s = new State;
    return *s;
}

bool off()
{
    static const bool value = [] {
        char text[16];
        return guards::env_off(ENV, text);
    }();
    return value;
}

Slot &slot_of(State &s, fh::Source source, uintptr_t id, uint64_t now)
{
    Slot *oldest = &s.slots[0];
    for (Slot &slot : s.slots) {
        if (slot.seen && slot.source == source && slot.id == id) {
            slot.seen = now;
            return slot;
        }
        if (slot.seen < oldest->seen)
            oldest = &slot;
    }
    *oldest = Slot{id, source, now};
    return *oldest;
}

bool involved(State &s, const Slot &slot, uint64_t now)
{
    return s.logged.watching(now) || s.gate.watching(now) || slot.device.holding;
}

uint64_t decide(State &s, Slot &slot, uint64_t active, uint64_t now)
{
    bool drive = fh::may_drive(frontend::view::flow_seen(), frontend::view::in_session(), frontend::view::pause_reasons());
    fh::Verdict v = s.gate.read(slot.device, active, now, drive);
    if (s.logged.watching(now))
        s.period.buttons(slot.source, active, v.clear);
    unsigned long long index = slot.source == fh::DIRECTINPUT ? 0 : slot.id;
    if (v.began && s.held_lines < LINES) {
        s.held_lines++;
        swofty::log("[overlay] pad focus hold: %s pad %llu is held from the game while %s has focus",
                    fh::SOURCE_NAMES[slot.source], index, s.owner.c_str());
    }
    if (v.released && s.released_lines < LINES) {
        s.released_lines++;
        swofty::log("[overlay] pad focus hold: %s pad %llu is given back to the game (%s)", fh::SOURCE_NAMES[slot.source], index,
                    v.driving     ? "the car can be driven"
                    : v.timed_out ? "the time limit"
                                  : "everything released");
    }
    return v.clear;
}

bool xinput_wheel(DWORD user)
{
    using Caps = DWORD(WINAPI *)(DWORD, DWORD, XINPUT_CAPABILITIES *);
    static const Caps caps = [] {
        HMODULE m = GetModuleHandleW(L"xinput1_4.dll");
        return m ? reinterpret_cast<Caps>(GetProcAddress(m, "XInputGetCapabilities")) : nullptr;
    }();
    XINPUT_CAPABILITIES c{};
    return caps && caps(user, 0, &c) == ERROR_SUCCESS && c.SubType == 0x02;
}

void xinput_result(SwoftyContext *c)
{
    if (static_cast<DWORD>(c->rax) != ERROR_SUCCESS)
        return;
    DWORD user = *reinterpret_cast<DWORD *>(c->rsi + OBJ_USER);
    auto *pad = reinterpret_cast<fh::XPad *>(c->rsi + OBJ_STATE + sizeof(DWORD));
    State &s = state();
    std::lock_guard<std::mutex> g(s.lock);
    uint64_t now = GetTickCount64();
    Slot &slot = slot_of(s, fh::XINPUT, user, now);
    if (!involved(s, slot, now))
        return;
    if (slot.checked != s.logged.periods()) {
        slot.checked = s.logged.periods();
        slot.exempt = xinput_wheel(user);
    }
    if (!slot.exempt)
        fh::clear(*pad, decide(s, slot, fh::active(*pad), now));
}

uint32_t read_sce(int handle, void *data)
{
    uint32_t result = original_sce(handle, data);
    if (result != 0 || !data)
        return result;
    auto &pad = *static_cast<fh::ScePad *>(data);
    State &s = state();
    std::lock_guard<std::mutex> g(s.lock);
    uint64_t now = GetTickCount64();
    Slot &slot = slot_of(s, fh::PLAYSTATION, static_cast<uintptr_t>(handle), now);
    if (involved(s, slot, now))
        fh::clear(pad, decide(s, slot, fh::active(pad), now));
    return result;
}

// IDirectInputDevice8::GetCapabilities (vtable slot 3) into a DIDEVCAPS, whose third DWORD is the device type; the low
// byte 0x15 is DI8DEVTYPE_GAMEPAD (wheels are 0x16, joysticks 0x14).
bool gamepad(void *device)
{
    using GetCapabilities = HRESULT(WINAPI *)(void *, DWORD *);
    DWORD caps[11] = {sizeof caps};
    auto read = reinterpret_cast<GetCapabilities>((*static_cast<void ***>(device))[3]);
    return SUCCEEDED(read(device, caps)) && (caps[2] & 0xff) == 0x15;
}

guards::SiteGuard guard{
    guards::CoreSetId::pad_focus,
    {
        .set = MIXIN,
        .name = "[overlay] pad focus hold",
        .env = "SWOFTY_PAD_FOCUS_GUARD",
        .needs = {XINPUT_SITE},
        .mixins = {{XINPUT_SITE, SWOFTY_MIXIN_SITE, 100, (void *)&xinput_result, nullptr}},
        .armed = "for an addon that asks, the game reads an XInput pad as untouched while it has focus, never "
                 "while the car can be driven",
        .parts = {{.set = PS_MIXIN,
                   .name = "[overlay] PlayStation pad focus hold",
                   .needs = {SCE_READ},
                   .mixins = {{SCE_READ, SWOFTY_MIXIN_WRAP, 100, (void *)&read_sce, (void **)&original_sce}},
                   .armed = "for an addon that asks, the game reads a PlayStation pad as untouched while it has focus, "
                            "never while the car can be driven"}},
    }};

}

namespace pad_focus {

void focus(const std::string &owner, uint64_t until, bool pads, uint64_t pads_until, uint64_t now)
{
    State &s = state();
    std::lock_guard<std::mutex> g(s.lock);
    bool was = s.logged.on(now);
    s.logged.focus(!owner.empty(), until, now);
    s.gate.focus(pads, pads_until, now);
    if (!owner.empty()) {
        s.owner = owner;
        s.asked = s.asked || pads;
        if (!was && !s.began)
            s.began = now;
    }
    s.watching.store(s.logged.watching(now), std::memory_order_relaxed);
}

void key(uint32_t vk, bool release, bool withheld)
{
    State &s = state();
    if (!s.watching.load(std::memory_order_relaxed))
        return;
    std::lock_guard<std::mutex> g(s.lock);
    if (s.logged.watching(GetTickCount64()))
        s.period.key(vk, release, withheld);
}

void directinput(void *device, uint32_t size, void *data)
{
    if (!data || !fh::directinput_size(size) || off())
        return;
    State &s = state();
    std::lock_guard<std::mutex> g(s.lock);
    uint64_t now = GetTickCount64();
    Slot &slot = slot_of(s, fh::DIRECTINPUT, reinterpret_cast<uintptr_t>(device), now);
    if (slot.checked == ~0u) {
        slot.checked = 0;
        slot.exempt = !gamepad(device);
        if (!slot.exempt && !s.gamepad_seen) {
            s.gamepad_seen = true;
            swofty::log("[overlay] pad focus hold armed: a DirectInput gamepad's buttons and hats are held for an addon that "
                        "asks");
        }
    }
    if (slot.exempt || !involved(s, slot, now))
        return;
    auto *bytes = static_cast<uint8_t *>(data);
    fh::clear_directinput(bytes, size, decide(s, slot, fh::active_directinput(bytes, size), now));
}

void report(uint64_t now)
{
    State &s = state();
    std::lock_guard<std::mutex> g(s.lock);
    bool watching = s.logged.watching(now);
    s.watching.store(watching, std::memory_order_relaxed);
    if (watching || s.logged.periods() == s.reported)
        return;
    s.reported = s.logged.periods();
    const fh::Period &p = s.period;
    swofty::log(
        "[overlay] focus of %s (%llu ms, controllers %s): key presses kept from the game:%s, let through:%s; releases kept:%s, "
        "let through:%s; text key messages kept %u, let through %u; pad bits kept:%s, let through:%s",
        s.owner.c_str(), static_cast<unsigned long long>(s.logged.ended() - s.began), s.asked ? "asked for" : "not asked for",
        p.keys(p.kept).c_str(), p.keys(p.passed).c_str(), p.keys(p.kept_up).c_str(), p.keys(p.passed_up).c_str(), p.text_kept,
        p.text_passed, p.buttons(p.buttons_kept).c_str(), p.buttons(p.buttons_passed).c_str());
    s.period = {};
    s.began = 0;
    s.asked = false;
}

}
