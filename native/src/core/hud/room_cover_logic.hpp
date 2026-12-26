#pragma once
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <string>
#include <string_view>
#include <utility>

#include "core/runtime/json.hpp"

namespace hud::room_cover {

constexpr uint64_t FADE_MS = 300;
constexpr uint64_t CAP_MS = 150000;
constexpr uint64_t SESSION_CAP_MS = 180000;
constexpr uint64_t SETTLE_MS = 1500;

enum class Signal { waiting, shown, failed };
enum class Why { none, shown, failed, timeout };
enum class Event { none, went_up, came_off };

// Why the game is shown under a room launch's cover before the room is ready.
enum class Lift { none, stalled, device, asked, save, question };

inline const char *lift_name(Lift l)
{
    return l == Lift::stalled    ? "the start makes no progress"
           : l == Lift::device   ? "the game asks about a device"
           : l == Lift::asked    ? "the player asked for the game"
           : l == Lift::save     ? "the game could not load the save, or asks about it"
           : l == Lift::question ? "the game asks something the launcher does not know"
                                 : "none";
}

// The line under the shown game. taken: the player has it, and nothing presses the title for them any more.
inline const char *lift_line(Lift l, bool menus_reached, bool taken)
{
    if (l == Lift::save && !menus_reached)
        return "F1 25 has a problem with your save. Read its message and choose an answer yourself.";
    if (l == Lift::question && !menus_reached)
        return "F1 25 asks you something. Read it and choose yourself, then the start goes on.";
    if (menus_reached)
        return "This is F1 25. The room goes on by itself.";
    if (!taken)
        return "Still starting by itself. Press any button to take over.";
    if (l == Lift::device)
        return "F1 25 asks about one of your devices. Answer it here, then the room goes on from the main menu.";
    if (l == Lift::stalled)
        return "F1 25 is waiting for you. Go to its main menu, and the room goes on from there.";
    return "This is F1 25. Go to its main menu, and the room goes on from there.";
}

// The step a room's status names while the player has the game; the launcher knows it by this text
// (GameStatus::covered in packages/core).
constexpr const char *LIFTED_STEP = "Waiting for you in F1 25";

// The messages the game holds its front end for until the player answers: a connected device it has no controls for,
// and the device the player used being gone.
inline bool device_message(std::string_view id) { return id == "device_not_supported_msg" || id == "device_unplugged"; }

enum class Kind { none, room, session };

// What a game message before the main menu means for a start that presses buttons for the player.
enum class Ask { none, device, save, unknown };

// The questions about a save (Game_SaveUi_StepSaveLoadMessageDialogs, re 0x14365e360) can end in one being overwritten or
// deleted. The box of the EA log-in (ea_login_start) closes by itself. Every other message may be a question too.
inline Ask ask_of(std::string_view id)
{
    auto has = [&](std::string_view part) { return id.find(part) != std::string_view::npos; };
    if (device_message(id))
        return Ask::device;
    if (id.empty() || id == "ea_login_start")
        return Ask::none;
    if (has("save") || has("corrupt") || has("overwrite") || has("delete") || id.substr(0, 5) == "load_" || has("_load_"))
        return Ask::save;
    return Ask::unknown;
}

constexpr uint64_t STALL_MS = 25000;
constexpr uint64_t LIFTED_CAP_MS = 600000;

inline bool main_menu_screen(std::string_view name) { return name == "fe_home" || name == "f1_world_activity_container"; }

// Tells a start that waits for the player from one that loads. The clock runs from the title (`splash`), the first
// screen that takes input, to the main menu; every screen and every step restarts it. Before the title the game only
// loads, 55 s of it on a slow PC, so there the cover's own limit counts. After the main menu each step of the room has
// a limit of its own.
class Watch {
public:
    void begin(uint64_t now)
    {
        if (!begun_) {
            begun_ = true;
            began_ = now;
        }
    }

    void screen(std::string_view name, uint64_t now)
    {
        if (name == "splash")
            title_ = true;
        else if (main_menu_screen(name))
            menus_ = true;
        moved_ = now;
    }

    void step(uint64_t now) { moved_ = now; }

    bool menus() const { return menus_; }
    uint64_t idle(uint64_t now) const { return now > moved_ ? now - moved_ : 0; }

    bool stalled(uint64_t now) const
    {
        if (!begun_ || menus_)
            return false;
        return (title_ && idle(now) >= STALL_MS) || now >= began_ + CAP_MS;
    }

private:
    bool begun_ = false, title_ = false, menus_ = false;
    uint64_t began_ = 0, moved_ = 0;
};

// A key's press, from its state on each frame. A key already down on the first frame does not count.
class KeyEdge {
public:
    bool pressed(bool down)
    {
        bool edge = down && !was_;
        was_ = down;
        return edge;
    }

private:
    bool was_ = true;
};

// Keys that count as the player taking over: not the ones that switch windows, take a picture, turn the sound or stand
// for a pad.
inline bool takeover_key(int vk)
{
    if (vk <= 0 || vk == 0x07 || vk == 0x09 || vk == 0x12 || vk == 0x2c || vk == 0xa4 || vk == 0xa5)
        return false;
    return !(vk >= 0x5b && vk <= 0x5f) && !(vk >= 0xa6 && vk <= 0xb7) && !(vk >= 0xc3 && vk <= 0xda) && vk < 0xe5;
}

// What the player holds on one frame: keys and mouse buttons by virtual key, XInput pads and the wheels and joysticks
// the game reads, by the slot they were first read in.
struct Held {
    static constexpr int JOYS = 8;
    uint64_t keys[4] = {};
    static constexpr int PADS = 4;
    uint32_t pads[PADS] = {};
    bool pad_read[PADS] = {};
    uint32_t joys[JOYS] = {};
    uintptr_t joy_dev[JOYS] = {};
};

// Whether the player pressed something new. What is already held when the watch starts or the game comes to the front
// does not count, nor does what a device already holds when it is first read.
class Touch {
public:
    bool pressed(const Held &now, bool in_front)
    {
        if (!in_front) {
            seen_ = false;
            return false;
        }
        bool fresh = false;
        for (int i = 0; i < Held::PADS; i++)
            fresh |= last_.pad_read[i] && (now.pads[i] & ~last_.pads[i]) != 0;
        for (int i = 0; i < Held::JOYS; i++)
            fresh |= last_.joy_dev[i] && last_.joy_dev[i] == now.joy_dev[i] && (now.joys[i] & ~last_.joys[i]) != 0;
        for (int i = 0; i < 4; i++)
            fresh |= (now.keys[i] & ~last_.keys[i]) != 0;
        fresh &= seen_;
        seen_ = true;
        last_ = now;
        return fresh;
    }

private:
    Held last_;
    bool seen_ = false;
};

// Who has the shown game. A stalled start still presses the title, which passes a slow one after minutes, until the
// player presses something, asks for the game or gets a question from the game.
class Hand {
public:
    void lifted(Lift why)
    {
        why_ = why;
        taken_ = why != Lift::stalled;
    }

    // True when the player gets the game with this.
    bool take(Lift why)
    {
        if (why == Lift::none || (taken_ && why != Lift::device && why != Lift::save))
            return false;
        why_ = why;
        return !std::exchange(taken_, true);
    }

    bool taken() const { return taken_; }
    Lift why() const { return why_; }

private:
    Lift why_ = Lift::none;
    bool taken_ = false;
};

// When the virtual pad may be pressed again after the cover blocked it: once the cover is over, however it ended, and the
// main menu is up. Before the main menu the title and the notice after it are still pressed for the player, which would
// answer the game for a player who has taken over.
class Unblock {
public:
    // Both are true when the block goes with this.
    bool over(bool menus_reached)
    {
        due_ = !menus_reached;
        return !due_;
    }

    // The main menu is still to come after the cover's end, so a device question still blocks the pad.
    bool due() const { return due_; }

    bool screen(std::string_view name) { return due_ && main_menu_screen(name) && std::exchange(due_, false); }

private:
    bool due_ = false;
};

// The questions the game has asked since the start began. Nothing answers them but the player: message() and
// save_failed() are true when the presses have to stop, which holds until the main menu.
class Questions {
public:
    // saves: false with SWOFTY_SAVE_QUESTION=0, when only a question about a device counts.
    void begin(Kind kind, bool saves)
    {
        kind_ = kind;
        saves_ = saves;
    }

    // over: the cover has ended and the main menu is still to come.
    bool message(std::string_view id, bool menus_reached, bool title_passed, bool over)
    {
        Ask ask = ask_of(id);
        if (ask == Ask::device && kind_ == Kind::room) {
            asked_ = Lift::device;
            return true;
        }
        if (kind_ == Kind::none || !saves_ || menus_reached)
            return false;
        if (ask == Ask::save) {
            asked_ = Lift::save;
            return true;
        }
        // Past the title a session shows messages of its own.
        if (ask != Ask::unknown || over || (kind_ == Kind::session && title_passed))
            return false;
        if (asked_ == Lift::none)
            asked_ = Lift::question;
        return true;
    }

    bool save_failed(bool menus_reached)
    {
        if (kind_ == Kind::none || !saves_ || menus_reached)
            return false;
        asked_ = Lift::save;
        return true;
    }

    // A message that may only be a notice shows the game once the start stands still.
    Lift lift(bool stalled, bool lifted) const { return asked_ == Lift::question && !stalled && !lifted ? Lift::none : asked_; }

private:
    Kind kind_ = Kind::none;
    bool saves_ = true;
    Lift asked_ = Lift::none;
};

// What a room start tells the player once the game gets no profile.
enum class SaveNotice { none, failed, waiting };

constexpr uint64_t SAVE_FAILED_MS = 15000, SAVE_WAIT_MS = 120000;

// A room start holds the front end before the main menu until the profile has loaded (direct_start.cpp). A save the game
// can't read at all never reaches the load the core sees, so neither a load nor a failed one follows. The game asks
// load_retry_confirmation_msg and then save_disable_msg, and wants to go on without the save. After a load that failed it
// offers to overwrite the save and goes on without another load. Either, together with the hold, is a load that won't come;
// alone it is a question the player can still go back from. A load that comes after all ends the notice, and the start goes
// on. In the logs of 295 room starts that reached the main menu the profile had loaded before the game wanted to go on in
// every one, so none was ever held here.
class SaveWait {
public:
    // on: false for any start but a room's, and with SWOFTY_ROOM_SAVE_NOTICE=0.
    void begin(bool on) { on_ = on; }

    void message(std::string_view id, uint64_t now)
    {
        if (id == "save_disable_msg")
            failed(now);
    }

    // The game goes on without the save, or the load it did failed.
    void failed(uint64_t now)
    {
        without_ = true;
        without_at_ = now;
    }

    // The game wants to go on to the main menu and is held for the profile.
    void held(uint64_t now)
    {
        if (!held_)
            held_at_ = now;
        held_ = true;
    }

    void loaded() { loaded_ = true; }

    SaveNotice notice(uint64_t now) const
    {
        if (!on_ || !held_ || loaded_)
            return SaveNotice::none;
        if (without_ && now >= std::max(held_at_, without_at_) + SAVE_FAILED_MS)
            return SaveNotice::failed;
        return now >= held_at_ + SAVE_WAIT_MS ? SaveNotice::waiting : SaveNotice::none;
    }

private:
    bool on_ = false, held_ = false, without_ = false, loaded_ = false;
    uint64_t held_at_ = 0, without_at_ = 0;
};

constexpr size_t SAVE_LINES = 3;

inline const char *save_line(SaveNotice n, size_t i)
{
    constexpr const char *FAILED[SAVE_LINES] = {
        "F1 25 didn't load your save, so the room can't start.",
        "Close F1 25 with Alt+F4 or with Stop in Swofty Launcher, then start it once without a room.",
        "Check your careers. If one is missing, don't play on, and press Send logs in Swofty Launcher."};
    constexpr const char *WAITING[SAVE_LINES] = {
        "F1 25 hasn't loaded your save yet, so the room can't start yet.", "If F1 25 asks you something, answer it.",
        "If nothing changes, close F1 25 with Alt+F4 or with Stop in Swofty Launcher, then start it once without a room."};
    if (n == SaveNotice::none || i >= SAVE_LINES)
        return "";
    return n == SaveNotice::failed ? FAILED[i] : WAITING[i];
}

// The step a room's status names while the notice stands; the launcher knows both by this text (SAVE_STEPS in
// packages/core).
inline const char *save_step(SaveNotice n)
{
    return n == SaveNotice::failed    ? "F1 25 didn't load your save"
           : n == SaveNotice::waiting ? "F1 25 hasn't loaded your save yet"
                                      : "";
}

inline const char *why_name(Why w)
{
    return w == Why::shown ? "shown" : w == Why::failed ? "failed" : w == Why::timeout ? "timeout" : "none";
}

inline Kind request_kind(const std::string &env, const std::string &file_text)
{
    std::string target;
    json::Value v;
    if (!env.empty() && env[0] != '@')
        target = env;
    else if (!file_text.empty() && json::parse(file_text, v))
        target = v["target"].str();
    return target == "room" ? Kind::room : target == "session" ? Kind::session : Kind::none;
}

inline bool request_is_room(const std::string &env, const std::string &file_text)
{
    return request_kind(env, file_text) == Kind::room;
}

// The signal for a cover the session plugin answers, from the direct start's (direct_start_cover_signal) and the
// plugin's: a direct start that failed, or never armed, opens the menu, and the cover comes off whatever the plugin
// says.
inline Signal plugin_signal(int direct, int host)
{
    if (direct < 0 || host < 0)
        return Signal::failed;
    return host > 0 ? Signal::shown : Signal::waiting;
}

constexpr uint64_t EASE_MS = 260;
constexpr uint64_t CREEP_MS = 7000;
constexpr float CREEP_SPAN = 0.10f;
constexpr float CREEP_LIMIT = 0.97f;
constexpr float START_FRACTION = 0.03f;

class Progress {
public:
    constexpr Progress() : label_("Starting F1 25"), target_(START_FRACTION), ceiling_(0.2f) {}

    // True when the step moved the bar or changed its words.
    bool step(const char *what, float fraction, uint64_t now, float ceiling = -1.0f)
    {
        if (done_)
            return false;
        fraction = std::clamp(fraction, 0.0f, CREEP_LIMIT);
        if (fraction < target_)
            return false;
        bool renamed = what && label_ != what;
        if (renamed)
            label_ = what;
        if (fraction == target_)
            return renamed;
        settle(now);
        target_ = fraction;
        at_ = now;
        float c = ceiling >= 0 ? ceiling : fraction + CREEP_SPAN;
        ceiling_ = std::clamp(c, fraction, std::max(fraction, CREEP_LIMIT));
        return true;
    }

    void complete(const char *what, uint64_t now)
    {
        if (done_)
            return;
        settle(now);
        done_ = true;
        target_ = ceiling_ = 1.0f;
        if (what)
            label_ = what;
    }

    float shown(uint64_t now)
    {
        settle(now);
        return shown_;
    }

    int percent(uint64_t now)
    {
        int p = int(shown(now) * 100.0f + 0.5f);
        return done_ ? std::min(p, 100) : std::clamp(p, 0, 99);
    }

    const std::string &label() const { return label_; }
    float target() const { return target_; }
    int target_percent() const { return done_ ? 100 : std::clamp(int(target_ * 100.0f + 0.5f), 0, 99); }
    bool completed() const { return done_; }

private:
    float goal(uint64_t now) const
    {
        if (done_)
            return 1.0f;
        float t = float(now > at_ ? now - at_ : 0) / float(CREEP_MS);
        return target_ + (ceiling_ - target_) * (1.0f - std::exp(-t));
    }

    void settle(uint64_t now)
    {
        if (!anchored_) {
            anchored_ = true;
            clock_ = at_ = now;
            return;
        }
        if (now <= clock_)
            return;
        float dt = float(now - clock_);
        clock_ = now;
        float g = goal(now);
        if (g > shown_)
            shown_ += (g - shown_) * (1.0f - std::exp(-dt / float(EASE_MS)));
        if (done_ && shown_ > 0.999f)
            shown_ = 1.0f;
    }

    std::string label_;
    float target_, ceiling_;
    float shown_ = 0;
    uint64_t at_ = 0, clock_ = 0;
    bool done_ = false, anchored_ = false;
};

class Cover {
public:
    void arm(uint64_t cap_ms = CAP_MS)
    {
        if (phase_ == Phase::idle) {
            phase_ = Phase::armed;
            cap_ = cap_ms;
        }
    }

    bool armed() const { return phase_ != Phase::idle; }
    bool up() const { return phase_ == Phase::up; }
    bool lifted() const { return phase_ == Phase::lifted; }
    bool drawing() const { return phase_ != Phase::idle && phase_ != Phase::off; }
    Why why() const { return why_; }

    // Shows the game and keeps waiting for the room: the picture fades out, and the cover ends on the same signals as
    // before. False when the cover is not up.
    bool lift(uint64_t now)
    {
        if (phase_ != Phase::up)
            return false;
        phase_ = Phase::lifted;
        off_at_ = now;
        return true;
    }

    float frame(uint64_t now, Signal s, Event *ev = nullptr)
    {
        Event e = Event::none;
        float alpha = step(now, s, e);
        if (ev)
            *ev = e;
        return alpha;
    }

private:
    enum class Phase { idle, armed, up, lifted, fading, off };

    float step(uint64_t now, Signal s, Event &e)
    {
        switch (phase_) {
        case Phase::idle:
        case Phase::off:
            return 0;
        case Phase::armed:
            phase_ = Phase::up;
            up_at_ = now;
            e = Event::went_up;
            return 1;
        case Phase::up:
            if (s == Signal::failed)
                return finish(now, Why::failed, 0, e);
            if (s == Signal::shown) {
                if (!seen_)
                    seen_at_ = now;
                seen_ = true;
            }
            if (seen_ && now >= seen_at_ + SETTLE_MS)
                return finish(now, Why::shown, FADE_MS, e);
            if (now >= up_at_ + cap_)
                return finish(now, Why::timeout, FADE_MS, e);
            return 1;
        case Phase::lifted: {
            if (s != Signal::waiting)
                return finish(now, s == Signal::shown ? Why::shown : Why::failed, 0, e);
            uint64_t t = now - off_at_;
            if (t >= LIFTED_CAP_MS)
                return finish(now, Why::timeout, 0, e);
            return t >= FADE_MS ? 0.0f : 1.0f - float(t) / float(FADE_MS);
        }
        case Phase::fading: {
            uint64_t t = now - off_at_;
            if (t >= FADE_MS) {
                phase_ = Phase::off;
                return 0;
            }
            return 1.0f - float(t) / float(FADE_MS);
        }
        }
        return 0;
    }

    float finish(uint64_t now, Why why, uint64_t fade, Event &e)
    {
        why_ = why;
        off_at_ = now;
        e = Event::came_off;
        phase_ = fade ? Phase::fading : Phase::off;
        return fade ? 1.0f : 0.0f;
    }

    Phase phase_ = Phase::idle;
    Why why_ = Why::none;
    uint64_t up_at_ = 0, off_at_ = 0, seen_at_ = 0, cap_ = CAP_MS;
    bool seen_ = false;
};

}
