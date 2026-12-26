// Host-native unit test for the room launch cover (native/src/core/hud/room_cover_logic.hpp).
// Built and run by native/test/run_tests.sh room_cover.

#include "core/hud/room_cover_logic.hpp"
#include "core/testing/pad_gate_logic.hpp"
#include "core/services/session_message.hpp"

#include <cstdio>
#include <string>
#include <utility>

namespace rc = hud::room_cover;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

// A room's start at the title as room_cover.cpp and title_skip.cpp run it: one frame draws and one title update presses.
struct Start {
    rc::Cover cover;
    rc::Watch watch;
    rc::Touch touch;
    rc::Hand hand;
    rc::Unblock unblock;
    runtime::pad::Gate gate;
    runtime::pad::Presser presser;
    rc::Signal signal = rc::Signal::waiting;
    rc::Questions questions;
    bool title_passed = false;

    explicit Start(rc::Kind kind = rc::Kind::room, bool saves = true)
    {
        questions.begin(kind, saves);
        cover.arm();
        cover.frame(0, signal);
        watch.begin(0);
        watch.screen("splash", 0);
    }

    void message(const char *id)
    {
        if ((cover.drawing() || unblock.due()) && questions.message(id, watch.menus(), title_passed, !cover.drawing()))
            gate.block(true);
    }

    void save_failed()
    {
        if (questions.save_failed(watch.menus()))
            gate.block(true);
    }

    void frame(uint64_t now, const rc::Held &held = {})
    {
        rc::Lift asks = questions.lift(watch.stalled(now), cover.lifted());
        bool asked = asks != rc::Lift::none;
        rc::Lift why = asked ? asks : watch.stalled(now) ? rc::Lift::stalled : rc::Lift::none;
        if (cover.up() && why != rc::Lift::none && cover.lift(now)) {
            hand.lifted(why);
            gate.block(hand.taken());
        } else if (cover.lifted() && (asked || touch.pressed(held, true)) && hand.take(asked ? why : rc::Lift::stalled)) {
            gate.block(true);
        }
        bool drawing = cover.drawing();
        cover.frame(now, signal);
        if (drawing && !cover.drawing() && unblock.over(watch.menus()))
            gate.block(false);
        presser.tick(now + 1, gate, 0x1000);
    }

    void screen(const char *name, uint64_t now)
    {
        if (cover.drawing())
            watch.screen(name, now);
        else if (unblock.screen(name))
            gate.block(false);
    }

    uint32_t held()
    {
        uint32_t word = 0, packet = 0;
        gate.read(word, packet);
        return word;
    }
};

int main()
{
    {
        int reply_tag = 0, ctx_tag = 0;
        void *reply = &reply_tag, *ctx = &ctx_tag;
        int taken = 0, answerable = 0, revealed = 0;
        auto offer = [&](const char *id, bool take) {
            return session_message::offer(
                id, reply, ctx,
                [&](void *r, void *c) {
                    if (take)
                        ++taken;
                    if (r || c)
                        ++answerable;
                    return take;
                },
                [&] { ++revealed; });
        };
        expect(offer("online_services_generic_exception_online_with_code", true) &&
                   offer("online_services_generic_exception_offline", true) && taken == 2 && answerable == 0 && revealed == 0,
               "a room can drop a service error, and its reply and context never reach the listener");
        expect(!offer("online_services_generic_exception_online_with_code", false) && revealed == 1 && answerable == 0,
               "a service error the listener leaves is shown over the cover");
        expect(!offer(nullptr, true) && taken == 2 && revealed == 1, "a message with no id stays with the game");
        expect(offer("multiplayer_lan_msg", true) && offer("swofty_message", true) && taken == 4 && answerable == 2 &&
                   revealed == 1,
               "ordinary room prompts reach the listener with their reply and context");
        expect(!offer("other", false) && revealed == 1 && answerable == 3, "an unclaimed prompt stays with the game");
    }
    rc::Event ev;
    {
        rc::Cover c;
        expect(!c.armed() && !c.drawing(), "an unarmed cover is idle");
        expect(c.frame(1000, rc::Signal::waiting, &ev) == 0 && ev == rc::Event::none, "no room launch draws nothing");
        expect(c.frame(2000, rc::Signal::shown, &ev) == 0 && ev == rc::Event::none, "and ignores the room signal");
        expect(!c.drawing(), "and never starts");
    }
    {
        rc::Cover c;
        c.arm();
        expect(c.armed() && c.drawing() && !c.up(), "an armed cover is drawing before its first frame");
        expect(c.frame(1000, rc::Signal::waiting, &ev) == 1 && ev == rc::Event::went_up, "the first frame puts it up, opaque");
        expect(c.up(), "it is up");
        expect(c.frame(1100, rc::Signal::waiting, &ev) == 1 && ev == rc::Event::none, "it stays up while the room is not shown");
        expect(c.frame(5000, rc::Signal::waiting, &ev) == 1 && ev == rc::Event::none, "any number of frames later");
        expect(c.frame(6000, rc::Signal::shown, &ev) == 1 && ev == rc::Event::none, "shown starts the settle, still opaque");
        expect(c.frame(6000 + rc::SETTLE_MS - 1, rc::Signal::shown, &ev) == 1 && ev == rc::Event::none, "and holds through it");
        float a = c.frame(6000 + rc::SETTLE_MS, rc::Signal::shown, &ev);
        expect(ev == rc::Event::came_off && c.why() == rc::Why::shown && a == 1,
               "after the settle it comes off with reason shown");
        float mid = c.frame(6000 + rc::SETTLE_MS + rc::FADE_MS / 2, rc::Signal::shown, &ev);
        expect(mid > 0.4f && mid < 0.6f && ev == rc::Event::none, "it fades out over the fade time, half way at half");
        expect(c.frame(6000 + rc::SETTLE_MS + rc::FADE_MS - 1, rc::Signal::shown, &ev) > 0,
               "still faintly drawn just before the end");
        expect(c.frame(6000 + rc::SETTLE_MS + rc::FADE_MS, rc::Signal::shown, &ev) == 0 && !c.drawing(), "then it is gone");
        expect(c.frame(99999, rc::Signal::waiting, &ev) == 0 && ev == rc::Event::none, "and stays gone");
        c.arm();
        expect(!c.drawing(), "arming again does not bring it back");
    }
    {
        rc::Cover c;
        c.arm();
        c.frame(0, rc::Signal::waiting, &ev);
        expect(c.frame(500, rc::Signal::failed, &ev) == 0 && ev == rc::Event::came_off && c.why() == rc::Why::failed,
               "a failed set-up takes it off at once, with no fade");
        expect(!c.drawing(), "and it is no longer drawing");
    }
    {
        rc::Cover c;
        c.arm();
        c.frame(0, rc::Signal::waiting, &ev);
        c.frame(100, rc::Signal::shown, &ev);
        c.frame(100 + rc::SETTLE_MS / 2, rc::Signal::waiting, &ev);
        expect(c.frame(100 + rc::SETTLE_MS, rc::Signal::waiting, &ev) == 1 && ev == rc::Event::came_off,
               "once shown was seen the settle is not cancelled by a later waiting");
    }
    {
        rc::Cover c;
        c.arm();
        c.frame(10, rc::Signal::waiting, &ev);
        expect(c.frame(10 + rc::CAP_MS - 1, rc::Signal::waiting, &ev) == 1 && ev == rc::Event::none,
               "the cap does not trip early");
        float a = c.frame(10 + rc::CAP_MS, rc::Signal::waiting, &ev);
        expect(ev == rc::Event::came_off && c.why() == rc::Why::timeout && a == 1,
               "150 s after the first frame it comes off, reason timeout");
        expect(c.frame(10 + rc::CAP_MS + rc::FADE_MS, rc::Signal::waiting, &ev) == 0 && !c.drawing(), "after a fade");
    }
    {
        rc::Cover c;
        c.arm();
        c.frame(0, rc::Signal::waiting, &ev);
        c.frame(100, rc::Signal::shown, &ev);
        c.frame(100 + rc::SETTLE_MS, rc::Signal::shown, &ev);
        c.frame(100 + rc::SETTLE_MS + 10, rc::Signal::failed, &ev);
        expect(c.why() == rc::Why::shown, "the first reason wins");
    }
    {
        rc::Progress p;
        expect(p.percent(1000) == 3 || p.percent(1000) == 0, "a fresh bar starts at the bottom");
        uint64_t t = 1000;
        float prev = 0;
        bool monotone = true;
        for (int i = 0; i < 400; i++, t += 50) {
            float s = p.shown(t);
            monotone = monotone && s >= prev;
            prev = s;
        }
        expect(monotone, "with no milestone the bar creeps forward and never goes back");
        expect(prev > 0.1f && prev <= 0.2f + 0.001f, "and settles under the first ceiling");
        p.step("Opening the main menu", 0.55f, t, 0.65f);
        expect(p.label() == "Opening the main menu", "a milestone sets the status line");
        float before = p.shown(t);
        float soon = p.shown(t + 50);
        expect(soon > before && soon < 0.55f, "the bar eases toward a milestone, it does not jump");
        for (int i = 0; i < 100; i++, t += 50)
            p.shown(t);
        float late = p.shown(t);
        expect(late >= 0.55f && late <= 0.65f + 0.001f, "it reaches the milestone and creeps toward the ceiling only");
        p.step("Earlier", 0.3f, t);
        expect(p.label() == "Opening the main menu" && p.target() == 0.55f, "a lower step is ignored");
        p.step("Same fraction, new words", 0.55f, t);
        expect(p.label() == "Same fraction, new words", "the same fraction may rename the step");
        for (int i = 0; i < 2000; i++, t += 50)
            p.shown(t);
        expect(p.percent(t) <= 65 && !p.completed(), "a stalled bar stays under its ceiling, never 100");
        p.step("X", 5.0f, t, 5.0f);
        for (int i = 0; i < 4000; i++, t += 50)
            p.shown(t);
        expect(p.percent(t) == 97, "a step cannot push the bar to 100");
        p.complete("Ready", t);
        expect(p.label() == "Ready" && p.completed(), "completing names the last step");
        for (int i = 0; i < 100; i++, t += 50)
            p.shown(t);
        expect(p.percent(t) == 100 && p.shown(t) == 1.0f, "and fills the bar to 100");
        p.step("Late", 0.2f, t);
        expect(p.label() == "Ready", "a step after completion is ignored");
    }
    {
        rc::Progress p;
        p.step("Stage", 0.4f, 5000000);
        expect(p.shown(5000000) < 0.05f, "the first call anchors the clock, so a large tick count does not jump the bar");
    }
    {
        rc::Progress p;
        expect(p.target_percent() == 3, "a fresh bar reports the start fraction as its percent");
        p.step("Joining the lobby", 0.93f, 100);
        expect(p.target_percent() == 93 && p.label() == "Joining the lobby", "a step reports its fraction and label");
        p.step("Setting up the lobby", 0.4f, 200);
        expect(p.target_percent() == 93, "a lower step does not move it back");
        p.complete("Ready", 300);
        expect(p.target_percent() == 100, "completing reports 100");
    }
    expect(rc::request_is_room("room", ""), "SWOFTY_DIRECT_START=room is a room launch");
    expect(!rc::request_is_room("session", ""), "another target is not");
    expect(rc::request_is_room("", "{\"target\":\"room\",\"role\":\"host\"}"), "direct_start.json with target room is");
    expect(!rc::request_is_room("", "{\"target\":\"session\"}"), "direct_start.json with another target is not");
    expect(rc::request_is_room("@x.json", "{\"target\":\"room\"}"), "an @file value reads the file's target");
    expect(!rc::request_is_room("", ""), "no request is not");
    expect(!rc::request_is_room("", "not json"), "an unparsable file is not");
    expect(rc::request_kind("session", "") == rc::Kind::session, "SWOFTY_DIRECT_START=session is a session start");
    expect(rc::request_kind("", "{\"target\":\"session\",\"mode\":\"grand_prix\"}") == rc::Kind::session,
           "direct_start.json with target session is a session start");
    expect(rc::request_kind("", "{\"target\":\"menu\"}") == rc::Kind::none, "an unknown target is no cover");
    {
        rc::Cover c;
        c.arm(rc::SESSION_CAP_MS);
        c.frame(10, rc::Signal::waiting, &ev);
        expect(c.frame(10 + rc::CAP_MS, rc::Signal::waiting, &ev) == 1 && ev == rc::Event::none,
               "a session's cover outlasts the room cap");
        float a = c.frame(10 + rc::SESSION_CAP_MS, rc::Signal::waiting, &ev);
        expect(ev == rc::Event::came_off && c.why() == rc::Why::timeout && a == 1, "and comes off at its own cap");
    }
    expect(rc::plugin_signal(0, 0) == rc::Signal::waiting, "a start on its way with the plugin waiting waits");
    expect(rc::plugin_signal(1, 0) == rc::Signal::waiting, "the direct start's own session screen does not show it");
    expect(rc::plugin_signal(0, 1) == rc::Signal::shown, "the plugin showing it shows it");
    expect(rc::plugin_signal(0, -1) == rc::Signal::failed, "the plugin failing fails it");
    expect(rc::plugin_signal(-1, 0) == rc::Signal::failed, "a failed direct start fails it while the plugin still waits");
    expect(rc::plugin_signal(-1, 1) == rc::Signal::failed, "and whatever the plugin says");
    {
        rc::Cover c;
        c.arm();
        c.frame(0, rc::plugin_signal(0, 0), &ev);
        expect(c.frame(4000, rc::plugin_signal(0, 0), &ev) == 1 && ev == rc::Event::none,
               "the cover stays up while the start is on its way");
        expect(c.frame(4100, rc::plugin_signal(-1, 0), &ev) == 0 && ev == rc::Event::came_off && c.why() == rc::Why::failed,
               "a direct start that failed takes it off at once, with the menu open behind it");
        expect(!c.drawing(), "and it stays off");
    }
    {
        rc::Watch w;
        w.screen("persistent", 0);
        expect(!w.stalled(1000000), "a start whose cover never came up is not watched");
        w.begin(1000);
        w.screen("legal", 60000);
        expect(!w.stalled(60000 + rc::STALL_MS), "loading before the title takes as long as it takes");
        w.screen("splash", 70000);
        expect(!w.stalled(70000 + rc::STALL_MS - 1) && w.stalled(70000 + rc::STALL_MS),
               "the title with nothing after it stalls after 25 s");
        w.step(80000);
        expect(!w.stalled(80000 + rc::STALL_MS - 1) && w.stalled(80000 + rc::STALL_MS), "a step restarts the clock");
        w.screen("splash_transition", 90000);
        expect(!w.stalled(90000 + rc::STALL_MS - 1) && w.idle(90000 + 5000) == 5000, "and so does a screen");
        w.screen("fe_home", 100000);
        expect(w.menus() && !w.stalled(100000 + rc::STALL_MS) && !w.stalled(1000 + rc::CAP_MS),
               "past the main menu nothing stalls it");
    }
    {
        rc::Watch w;
        w.begin(1000);
        expect(!w.stalled(1000 + rc::CAP_MS - 1) && w.stalled(1000 + rc::CAP_MS),
               "a start that never reaches the title is shown at the cover's limit");
    }
    {
        // The times of a start on a slow PC (22 December's test run): no step of it may show the game.
        rc::Watch w;
        w.begin(0);
        const std::pair<const char *, uint64_t> seen[] = {{"persistent", 200},
                                                          {"legal", 57000},
                                                          {"splash", 61700},
                                                          {"render_badge", 64100},
                                                          {"splash_transition", 75200},
                                                          {"playercard", 84500},
                                                          {"frontend_transition", 84500},
                                                          {"standard_wipe", 93200},
                                                          {"fe_home", 93400}};
        bool quiet = true;
        for (auto &[name, at] : seen) {
            quiet = quiet && !w.stalled(at);
            w.screen(name, at);
        }
        expect(quiet && w.menus(), "a start that works never stalls");
    }
    {
        rc::Cover c;
        expect(!c.lift(0), "nothing to lift before the cover is armed");
        c.arm();
        c.frame(1000, rc::Signal::waiting, &ev);
        expect(c.lift(2000) && c.lifted() && c.drawing() && !c.up(),
               "a lifted cover shows the game and still waits for the room");
        expect(!c.lift(2100), "it is lifted once");
        float mid = c.frame(2000 + rc::FADE_MS / 2, rc::Signal::waiting, &ev);
        expect(mid > 0.4f && mid < 0.6f && ev == rc::Event::none, "its picture fades");
        expect(c.frame(2000 + rc::FADE_MS, rc::Signal::waiting, &ev) == 0 && c.drawing(), "and is gone while the wait goes on");
        expect(c.frame(1000 + rc::CAP_MS, rc::Signal::waiting, &ev) == 0 && ev == rc::Event::none && c.lifted(),
               "a player still in the menus at the old limit keeps the room's start");
        expect(c.frame(400000, rc::Signal::shown, &ev) == 0 && ev == rc::Event::came_off && c.why() == rc::Why::shown &&
                   !c.drawing(),
               "the player is through, the room is ready and the start ends as it always does");
    }
    {
        rc::Cover c;
        c.arm();
        c.frame(0, rc::Signal::waiting, &ev);
        c.lift(100);
        c.frame(500, rc::Signal::failed, &ev);
        expect(ev == rc::Event::came_off && c.why() == rc::Why::failed, "a room that fails under a lifted cover ends it");
    }
    {
        rc::Cover c;
        c.arm();
        c.frame(0, rc::Signal::waiting, &ev);
        c.lift(100);
        expect(c.frame(100 + rc::LIFTED_CAP_MS - 1, rc::Signal::waiting, &ev) == 0 && ev == rc::Event::none,
               "the player has ten minutes");
        c.frame(100 + rc::LIFTED_CAP_MS, rc::Signal::waiting, &ev);
        expect(ev == rc::Event::came_off && c.why() == rc::Why::timeout, "then the wait ends");
    }
    {
        // A title that takes its press only after a while: the game is shown after 25 s, the presses go on, and the start
        // ends as it always does.
        for (uint64_t passes : {30000, 60000, 160000}) {
            Start s;
            uint64_t shown_at = 0;
            for (uint64_t t = 0; t < passes; t += 50) {
                s.frame(t);
                if (!shown_at && s.cover.lifted())
                    shown_at = t;
            }
            int before = s.presser.count();
            expect(shown_at == rc::STALL_MS && !s.hand.taken(), "a slow title is shown after 25 s and still starts by itself");
            expect(before >= int(passes / 2000) - 1, "and is pressed every two seconds all the while");
            s.watch.screen("render_badge", passes);
            s.watch.screen("fe_home", passes + 15000);
            s.signal = rc::Signal::shown;
            s.frame(passes + 40000);
            expect(!s.cover.drawing() && s.cover.why() == rc::Why::shown, "it passes without the player");
        }
    }
    {
        Start s;
        for (uint64_t t = 0; t < 26050; t += 50)
            s.frame(t);
        expect(s.held() == 0x1000 && s.cover.lifted(), "a press is under way when the player presses something");
        rc::Held key;
        key.keys[0] = 1ull << 0x20;
        s.frame(26050, key);
        expect(s.hand.taken() && s.held() == 0, "the player takes over, and a is let go at once");
        int presses = s.presser.count();
        for (uint64_t t = 26100; t < 60000; t += 50)
            s.frame(t);
        expect(s.presser.count() == presses && s.held() == 0, "nothing is pressed after that");
        s.gate.block(false);
        s.frame(60000);
        expect(s.held() == 0x1000, "unblocked it presses again");
    }
    {
        Start s;
        for (uint64_t t = 0; t < 2050; t += 50)
            s.frame(t);
        expect(s.held() == 0x1000 && s.cover.up(), "a device question comes up during a press");
        s.message("device_not_supported_msg");
        expect(s.held() == 0, "a is let go before the next frame");
        expect(!s.gate.set(0x1000, 0, 0) && s.held() == 0, "and a press that was already on its way does not get in");
        s.frame(2050);
        expect(s.cover.lifted() && s.hand.taken() && s.hand.why() == rc::Lift::device && s.held() == 0, "the game is shown");
    }
    {
        Start s;
        for (uint64_t t = 0; t < 26050; t += 50)
            s.frame(t);
        s.message("device_unplugged");
        s.frame(26050);
        expect(s.hand.taken() && s.hand.why() == rc::Lift::device && s.held() == 0, "a question after the lift hands over too");
    }
    for (rc::Why end : {rc::Why::shown, rc::Why::failed, rc::Why::timeout}) {
        for (bool menus : {false, true}) {
            Start s;
            for (uint64_t t = 0; t < 26050; t += 50)
                s.frame(t);
            rc::Held key;
            key.keys[0] = 1ull << 0x20;
            s.frame(26050, key);
            expect(s.hand.taken() && s.gate.blocked(), "the player has the game, and the pad is blocked");
            if (menus)
                s.screen("fe_home", 27000);
            uint64_t at = 28000;
            if (end == rc::Why::timeout)
                at = 26000 + rc::LIFTED_CAP_MS;
            else
                s.signal = end == rc::Why::shown ? rc::Signal::shown : rc::Signal::failed;
            int presses = s.presser.count();
            for (uint64_t t = at; t < at + 1000; t += 50)
                s.frame(t);
            expect(!s.cover.drawing() && s.cover.why() == end, "the start ends");
            if (menus) {
                expect(!s.gate.blocked(), "the pad is free again after every end with the main menu up");
                continue;
            }
            s.screen("splash", at + 1000);
            s.frame(at + 3000);
            expect(s.gate.blocked() && s.presser.count() == presses, "before the main menu nothing presses for the player");
            s.screen("fe_home", at + 4000);
            expect(!s.gate.blocked(), "and the main menu frees the pad");
        }
    }
    {
        Start s;
        s.frame(50);
        s.signal = rc::Signal::failed;
        for (uint64_t t = 100; t < 4000; t += 50)
            s.frame(t);
        int presses = s.presser.count();
        for (uint64_t t = 4000; t < 8000; t += 50)
            s.frame(t);
        expect(!s.cover.drawing() && s.presser.count() > presses, "a start that ends with nobody at it still presses the title");
        s.message("device_not_supported_msg");
        expect(s.gate.blocked() && s.held() == 0, "a device question after the end stops that");
        s.screen("fe_home", 9000);
        expect(!s.gate.blocked(), "until the main menu");
        s.message("device_unplugged");
        expect(!s.gate.blocked(), "and a question after the main menu blocks nothing");
    }
    // The game asks about the save during a press (F1 25's own order, from a real start): nothing is pressed from there to
    // the main menu, however long the player takes.
    for (rc::Kind kind : {rc::Kind::room, rc::Kind::session}) {
        for (const char *first : {"", "corrupt_save_recover_msg", "load_retry_confirmation_msg"}) {
            Start s(kind);
            for (uint64_t t = 0; t < 2050; t += 50)
                s.frame(t);
            expect(s.held() == 0x1000 && s.cover.up(), "a is held when the save does not load");
            if (*first)
                s.message(first);
            else
                s.save_failed();
            expect(s.held() == 0 && !s.gate.set(0x1000, 0, 0), "a is let go at once, and no press gets in");
            int presses = s.presser.count();
            s.frame(2050);
            expect(s.cover.lifted() && s.hand.taken() && s.hand.why() == rc::Lift::save, "the game is shown on the next frame");
            s.title_passed = true;
            s.screen("ftue_container", 5000);
            bool pressed = false;
            for (uint64_t t = 2100; t < 300000; t += 50) {
                if (t == 250000)
                    s.message("corrupt_save_confirmation_msg");
                if (t == 254000)
                    s.message("corrupt_overwrite_save_msg");
                if (t == 260000)
                    s.message("ea_login_start");
                s.frame(t);
                pressed |= s.held() != 0;
            }
            expect(!pressed && s.presser.count() == presses, "nothing is pressed in the five minutes the player takes");
            s.screen("fe_home", 300000);
            s.signal = rc::Signal::shown;
            for (uint64_t t = 300050; t < 301000; t += 50)
                s.frame(t);
            expect(!s.cover.drawing() && !s.gate.blocked(), "and the start goes on from the main menu");
        }
    }
    {
        Start s(rc::Kind::room, false);
        for (uint64_t t = 0; t < 2050; t += 50)
            s.frame(t);
        s.message("corrupt_save_recover_msg");
        s.save_failed();
        s.frame(2100);
        expect(s.cover.up() && !s.gate.blocked(), "switched off, a question about the save changes nothing");
        int presses = s.presser.count();
        for (uint64_t t = 2150; t < 10000; t += 50)
            s.frame(t);
        expect(s.presser.count() >= presses + 3, "and a goes on being pressed while it is open, as it was before");
        s.message("device_not_supported_msg");
        expect(s.gate.blocked(), "one about a device still stops the presses");
    }
    {
        Start s;
        for (uint64_t t = 0; t < 2050; t += 50)
            s.frame(t);
        s.message("some_new_question_msg");
        expect(s.held() == 0 && s.gate.blocked(), "a message nobody knows stops the presses too");
        s.frame(2050);
        expect(s.cover.up(), "but does not show the game while the start still moves");
        s.frame(rc::STALL_MS);
        expect(s.cover.lifted() && s.hand.why() == rc::Lift::question && s.hand.taken(), "only once it stands still");
    }
    {
        Start s;
        for (uint64_t t = 0; t < 26050; t += 50)
            s.frame(t);
        expect(s.cover.lifted() && !s.hand.taken() && s.held() == 0x1000, "a slow title is shown and still pressed");
        s.message("some_new_question_msg");
        s.frame(26050);
        expect(s.hand.taken() && s.held() == 0, "a question then gives the player the game at once");
    }
    {
        Start s;
        s.message("ea_login_start");
        expect(!s.gate.blocked(), "the box of the ea log-in stops nothing");
        s.screen("fe_home", 1000);
        s.message("network_joining_session");
        s.message("graphics_options_not_saved");
        s.save_failed();
        s.frame(1050);
        expect(!s.gate.blocked() && s.cover.up(), "and past the main menu no message does but one about a device");
    }
    {
        Start s(rc::Kind::session);
        s.title_passed = true;
        s.message("clean_lap");
        s.message("device_not_supported_msg");
        expect(!s.gate.blocked(), "a session's own messages past the title stop nothing");
    }
    for (const char *id : {"corrupt_save_recover_msg", "corrupt_save_confirmation_msg", "corrupt_overwrite_save_msg",
                           "corrupt_save_overwrite_save_msg", "corrupt_save_upload_msg", "overwrite_save_msg", "save_disable_msg",
                           "delete_save_warning_msg", "load_retry_confirmation_msg", "load_prev_save_confirmation_msg",
                           "cc_load_retry_confirmation_msg"})
        expect(rc::ask_of(id) == rc::Ask::save, id);
    // A room start on a save the game can't read: both questions, then the game wants to go on and is held.
    {
        rc::SaveWait w;
        w.begin(true);
        w.message("load_retry_confirmation_msg", 1000);
        w.message("save_disable_msg", 3000);
        expect(w.notice(600000) == rc::SaveNotice::none, "the questions alone tell the player nothing");
        w.held(23000);
        w.held(27000);
        expect(w.notice(37999) == rc::SaveNotice::none && w.notice(38000) == rc::SaveNotice::failed,
               "held after going on without the save, the player is told after 15 s");
        expect(w.notice(23000 + 3600000) == rc::SaveNotice::failed, "for as long as the hold lasts");
        w.loaded();
        expect(w.notice(38001) == rc::SaveNotice::none && w.notice(23000 + 3600000) == rc::SaveNotice::none,
               "a load that comes after all takes the notice away");
    }
    {
        rc::SaveWait w;
        w.begin(true);
        w.message("load_retry_confirmation_msg", 1000);
        w.message("save_disable_msg", 3000);
        w.loaded();
        w.held(23000);
        expect(w.notice(600000) == rc::SaveNotice::none, "a retry that loads the save tells nothing");
    }
    // A load that failed: the game asks about the damaged save, and goes on without loading again.
    for (bool again : {false, true}) {
        rc::SaveWait w;
        w.begin(true);
        w.failed(1000);
        for (const char *id : {"corrupt_save_recover_msg", "corrupt_save_confirmation_msg", "corrupt_overwrite_save_msg"})
            w.message(id, 2000);
        expect(w.notice(600000) == rc::SaveNotice::none, "a failed load alone tells the player nothing");
        if (again)
            w.loaded();
        w.held(700000);
        expect(w.notice(714999) == rc::SaveNotice::none &&
                   w.notice(715000) == (again ? rc::SaveNotice::none : rc::SaveNotice::failed),
               "held after it, the player is told; a second load that works tells nothing");
    }
    for (const char *id : {"", "load_retry_confirmation_msg"}) {
        rc::SaveWait w;
        w.begin(true);
        if (*id)
            w.message(id, 1000);
        w.held(2000);
        expect(w.notice(2000 + 119999) == rc::SaveNotice::none && w.notice(2000 + 120000) == rc::SaveNotice::waiting,
               "without the second question the player is told after 2 minutes");
        w.message("save_disable_msg", 200000);
        expect(w.notice(214999) == rc::SaveNotice::waiting && w.notice(215000) == rc::SaveNotice::failed,
               "and gets the clear text once they go on without the save");
    }
    {
        rc::SaveWait w;
        w.begin(false);
        w.message("save_disable_msg", 1000);
        w.held(2000);
        expect(w.notice(600000) == rc::SaveNotice::none, "a test session or the off switch tells nothing");
    }
    for (rc::SaveNotice n : {rc::SaveNotice::failed, rc::SaveNotice::waiting}) {
        std::string all;
        for (size_t i = 0; i < rc::SAVE_LINES; i++)
            all += std::string(rc::save_line(n, i)) + "\n";
        expect(all.find("the room can't start") != std::string::npos && all.find("Alt+F4") != std::string::npos &&
                   all.find("Stop in Swofty Launcher") != std::string::npos && all.find("without a room") != std::string::npos,
               "the notice says what is wrong, how to get out and what to do next");
        expect(*rc::save_step(n) && std::string(rc::save_step(n)) != rc::LIFTED_STEP, "and the room's status names it");
    }
    expect(!*rc::save_line(rc::SaveNotice::none, 0) && !*rc::save_line(rc::SaveNotice::failed, rc::SAVE_LINES), "no line else");
    // The whole start: the hold, the notice, a retry that works, and on into the room.
    {
        Start s;
        rc::SaveWait w;
        w.begin(true);
        uint64_t t = 0;
        auto until = [&](uint64_t end) {
            for (; t < end; t += 50)
                s.frame(t);
        };
        until(2050);
        for (const char *id : {"load_retry_confirmation_msg", "save_disable_msg"}) {
            s.message(id);
            w.message(id, t);
        }
        until(10000);
        w.held(t);
        until(30000);
        expect(w.notice(t) == rc::SaveNotice::failed && s.cover.lifted() && s.gate.blocked(),
               "the notice stands over the shown game and nothing is pressed");
        w.loaded();
        s.watch.step(t);
        until(35000);
        s.screen("fe_home", t);
        s.signal = rc::Signal::shown;
        until(36000);
        expect(w.notice(t) == rc::SaveNotice::none && !s.cover.drawing() && !s.gate.blocked() && s.cover.why() == rc::Why::shown,
               "a load after the notice starts the room as always");
    }
    {
        std::string save = rc::lift_line(rc::Lift::save, false, true);
        expect(save.find("save") != std::string::npos && save.find("choose an answer yourself") != std::string::npos &&
                   save.find("press") == std::string::npos && save.find("goes on") == std::string::npos,
               "the line names the save, leaves the choice to the player, recommends and promises nothing");
        expect(std::string(rc::lift_line(rc::Lift::save, true, true)) == rc::lift_line(rc::Lift::asked, true, true),
               "and goes at the main menu");
    }
    {
        rc::Touch t;
        rc::Held none, key, wheel;
        key.keys[1] = 1;
        expect(!t.pressed(key, true) && !t.pressed(key, true), "a key held since before does not count");
        expect(!t.pressed(none, true) && t.pressed(key, true), "a new press does");
        expect(!t.pressed(none, false) && !t.pressed(key, false) && !t.pressed(key, true),
               "the click that brings the game to the front does not");
        wheel.joy_dev[0] = 1;
        wheel.joys[0] = 4;
        expect(!t.pressed(none, true) && !t.pressed(wheel, true), "nor does a switch a wheel holds when it is first read");
        wheel.joys[0] = 5;
        expect(t.pressed(wheel, true) && !t.pressed(wheel, true), "a wheel's button does, once");
        wheel.joy_dev[0] = 2;
        wheel.joys[0] = 7;
        expect(!t.pressed(wheel, true), "nor does what another wheel holds that takes its slot");
        rc::Held pad;
        pad.pad_read[0] = true;
        pad.pads[0] = 0x20000;
        expect(!t.pressed(pad, true), "nor does what a pad holds when it connects");
        pad.pads[0] = 0x21000;
        expect(t.pressed(pad, true), "a pad's button does");
        expect(rc::takeover_key(0x20) && rc::takeover_key(1) && !rc::takeover_key(0x09) && !rc::takeover_key(0x12) &&
                   !rc::takeover_key(0x5b) && !rc::takeover_key(0xc3),
               "alt, tab and the windows key do not take over");
    }
    {
        rc::Hand h;
        h.lifted(rc::Lift::stalled);
        expect(!h.take(rc::Lift::none) && h.take(rc::Lift::asked) && !h.take(rc::Lift::stalled),
               "f8 or the button takes over once");
        expect(!h.take(rc::Lift::device) && h.why() == rc::Lift::device, "a device question after that only changes the line");
    }
    {
        rc::KeyEdge k;
        expect(!k.pressed(true) && !k.pressed(false), "a key held since before the cover shows nothing");
        expect(k.pressed(true) && !k.pressed(true) && !k.pressed(false) && k.pressed(true), "each new press counts once");
    }
    expect(rc::device_message("device_not_supported_msg") && rc::device_message("device_unplugged"),
           "the game's device messages are known");
    expect(!rc::device_message("network_joining_session") && !rc::device_message(""), "and no other message is one");
    {
        std::string pressing = rc::lift_line(rc::Lift::stalled, false, false),
                    stalled = rc::lift_line(rc::Lift::stalled, false, true),
                    device = rc::lift_line(rc::Lift::device, false, true);
        expect(pressing == "Still starting by itself. Press any button to take over.", "while it presses, the line says so");
        expect(stalled != pressing && stalled != device && device.find("device") != std::string::npos,
               "then the line says what the game waits for");
        expect(std::string(rc::lift_line(rc::Lift::asked, true, true)).find("main menu") == std::string::npos,
               "past the main menu it no longer sends the player there");
    }
    {
        rc::Progress p;
        expect(p.step("Getting there", 0.4f, 100) && !p.step("Getting there", 0.4f, 200) && p.step("Other words", 0.4f, 300) &&
                   !p.step("Back", 0.2f, 400),
               "a step says whether anything moved");
    }
    std::printf(failed ? "room cover test: FAILED\n" : "room cover test: ALL PASSED\n");
    return failed ? 1 : 0;
}
