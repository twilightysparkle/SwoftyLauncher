#include "core/hud/focus_hold.hpp"
#include "core/hud/hud_input.hpp"

#include <cstdio>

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

namespace fh = hud::focus_hold;

constexpr uint64_t B = 0x2000, A = 0x1000;
constexpr uint32_t ESC = 0x1b;

static void controllers()
{
    fh::Gate g;
    fh::Device d;
    CHECK(g.read(d, A, 100, false).clear == 0 && !g.watching(100), "nothing is held back before any focus");

    g.focus(true, 3000, 1000);
    auto v = g.read(d, B, 1100, false);
    CHECK(v.clear == fh::ALL && v.began, "focus holds everything and says so once");
    CHECK(!g.read(d, B, 1200, false).began, "a hold is announced once");

    g.focus(false, 0, 1300);
    v = g.read(d, B | A, 1310, false);
    CHECK(v.clear == (B | A), "what is held when focus ends stays held back");
    CHECK(g.read(d, B, 1400, false).clear == B, "a released button is let through from then on");
    CHECK(g.read(d, B | A, 1450, false).clear == B, "a button pressed again after its release reaches the game");
    v = g.read(d, 0, 1500, false);
    CHECK(v.clear == 0 && v.released && !v.timed_out, "the hold ends once everything is released");
    CHECK(g.read(d, B, 1600, false).clear == 0, "and stays ended");

    g.focus(true, 9000, 5000);
    g.read(d, B, 5100, false);
    g.focus(false, 0, 5200);
    CHECK(g.read(d, B, 5210, false).clear == B, "held after a second focus");
    CHECK(g.read(d, B, 5200 + fh::LIMIT_MS - 1, false).clear == B, "still held just inside the limit");
    v = g.read(d, B, 5200 + fh::LIMIT_MS, false);
    CHECK(v.clear == 0 && v.released && v.timed_out, "the time limit gives a stuck button back");

    g.focus(true, 12000, 10000);
    CHECK(g.read(d, B, 11999, false).clear == fh::ALL, "held while the holder still paints");
    CHECK(g.read(d, B, 12001, false).clear == B, "a holder that stops painting loses it without another frame");
    CHECK(g.read(d, B, 12000 + fh::LIMIT_MS, false).clear == 0, "and the limit runs from when it lapsed");

    g.focus(true, 22000, 20000);
    g.focus(false, 0, 20100);
    CHECK(g.read(d, A, 20110, false).clear == A, "a focus between two reads still latches what is held");
    fh::Device late;
    CHECK(g.read(late, A, 40000, false).clear == 0, "a controller first read long after is not held");

    fh::XPad p{uint16_t(B), 200, 0, 20000, 0, 100, 100};
    CHECK(fh::active(p) == (B | fh::LEFT_TRIGGER | fh::LEFT_STICK), "stick drift inside the deadzone is at rest");
    fh::clear(p, fh::ALL);
    CHECK(p.buttons == 0 && p.lt == 0 && p.lx == 0 && p.rx == 0, "a held XInput pad reads as untouched");

    fh::ScePad s{0x80000010u, 255, 128, 128, 128, 0, 0};
    CHECK(fh::active(s) == (0x10 | fh::LEFT_STICK), "the PlayStation intercepted bit is not a button");
    fh::clear(s, fh::ALL);
    CHECK(s.buttons == fh::SCE_INTERCEPTED && s.lx == 128, "a held PlayStation pad reads as untouched");

    uint8_t di[fh::DI_SMALL] = {};
    for (int h = 0; h < 4; h++)
        for (int i = 0; i < 4; i++)
            di[fh::DI_HATS_AT + h * 4 + i] = 0xff;
    di[fh::DI_BUTTONS_AT + 1] = 0x80;
    di[fh::DI_HATS_AT] = di[fh::DI_HATS_AT + 1] = di[fh::DI_HATS_AT + 2] = di[fh::DI_HATS_AT + 3] = 0;
    CHECK(fh::active_directinput(di, sizeof di) == (2ull | 1ull << fh::HAT_BIT), "DirectInput buttons and hats");
    fh::clear_directinput(di, sizeof di, fh::ALL);
    CHECK(fh::active_directinput(di, sizeof di) == 0, "a held DirectInput gamepad reads as untouched");
}

static void requests()
{
    hud::input::Focus f;
    fh::Gate g;
    fh::Device d;
    auto publish = [&](uint64_t now) { g.focus(f.holds_pads(), now + 2000, now); };

    f.take("kizi.ai-straight-nerf", true, 1000);
    publish(1000);
    auto v = g.read(d, A, 1010, false);
    CHECK(v.clear == 0 && !v.began, "a panel opened by game.pause without the request leaves the pad to the game");

    CHECK(!f.hold_pads("another.addon", true), "only the holder can ask");
    CHECK(f.hold_pads("kizi.ai-straight-nerf", true), "the holder asks");
    publish(1100);
    CHECK(g.read(d, A, 1110, false).clear == fh::ALL, "with the request the pad is held");
    f.take("kizi.ai-straight-nerf", true, 1120);
    CHECK(f.holds_pads(), "taking focus again keeps the request");

    v = g.read(d, fh::RIGHT_TRIGGER, 1200, true);
    CHECK(v.clear == 0 && v.released && v.driving, "resuming with a trigger held lets the throttle through at once");
    f.take("kizi.ai-straight-nerf", false, 1210);
    publish(1210);
    CHECK(g.read(d, fh::RIGHT_TRIGGER | fh::LEFT_STICK, 1220, true).clear == 0, "and nothing is latched after it");
    CHECK(g.read(d, fh::RIGHT_TRIGGER, 1300, false).clear == 0, "even if the game is paused again at once");
    CHECK(!f.holds_pads(), "the request ends with the focus");

    f.take("kizi.ai-straight-nerf", true, 5000);
    CHECK(!f.holds_pads(), "a new focus starts without it");

    CHECK(fh::may_drive(true, true, 0), "a session that is not paused may be driving");
    CHECK(!fh::may_drive(true, true, 1), "a paused session is not");
    CHECK(!fh::may_drive(true, false, 0), "nor is a menu outside a session");
    CHECK(fh::may_drive(false, false, 0), "unknown counts as driving");
}

static void keys()
{
    fh::KeyGate k;
    CHECK(k.down(ESC, true, false) && k.up(ESC), "a press and release during focus are kept");
    CHECK(k.down(ESC, true, false), "a press during focus is kept");
    CHECK(k.up(ESC), "and so is its release after focus ends");
    CHECK(!k.down(ESC, false, false) && !k.up(ESC), "the next press and release reach the game");

    CHECK(!k.down('W', false, false), "focus begins while a key is held: the press had reached the game");
    CHECK(k.down('W', true, false), "its repeats are kept during focus");
    CHECK(!k.up('W'), "its release still reaches the game, so the key does not stick");

    CHECK(k.down('W', true, false), "focus ends while a key is held: the press was kept");
    CHECK(!k.down('W', false, false), "a repeat after focus ends reaches the game, as a press");
    CHECK(!k.up('W'), "so its release does too");

    CHECK(k.raw(ESC, false, true) && k.raw(ESC, true, false), "a raw press and its release are kept alike");
    CHECK(!k.raw('W', false, false) && k.raw('W', false, true) && !k.raw('W', true, true),
          "a raw key held as focus begins is still released");
    CHECK(k.raw('W', false, true) && !k.raw('W', false, false) && !k.raw('W', true, false),
          "a raw key held as focus ends repeats and releases");

    CHECK(k.down(ESC, true, false), "Esc kept, then its release lost to Alt+Tab");
    CHECK(!k.down(0x12, true, true), "Alt reaches the game, so Alt+Tab works");
    CHECK(!k.down(ESC, false, false) && !k.up(ESC), "a later Esc press and release both reach the game");
}

static void log_text()
{
    fh::Period p;
    p.key(ESC, false, true);
    p.key(ESC, true, true);
    p.key('S', false, true);
    p.key(0x11, true, false);
    p.buttons(fh::XINPUT, B | A, B);
    CHECK(p.keys(p.kept) == " 0x1b" && p.text_kept == 1, "a key that spells text is counted, never named");
    CHECK(p.keys(p.passed_up) == " 0x11" && p.keys(p.passed) == " none", "what was let through is listed apart");
    CHECK(p.buttons(p.buttons_kept) == " XInput 0x2000" && p.buttons(p.buttons_passed) == " XInput 0x1000", "buttons by source");
}

int main()
{
    controllers();
    requests();
    keys();
    log_text();
    return failures ? 1 : 0;
}
