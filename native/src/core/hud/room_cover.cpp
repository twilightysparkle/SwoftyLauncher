#include "core/runtime/off_thread.hpp"
#include "core/runtime/runtime.hpp"

#include "core/hud/room_cover.hpp"
#include "core/hud/room_cover_logic.hpp"
#include "core/hud/overlay/joy.hpp"
#include "core/testing/title_skip.hpp"
#include "core/testing/virtual_pad.hpp"

#include <swofty/mixin.hpp>

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <utility>

namespace hud::room_cover {

namespace {

constexpr uint32_t BG_TOP = 0x0b0d12ffu;
constexpr uint32_t BG_BOTTOM = 0x181b22ffu;
constexpr uint32_t TEXT = 0xe9ecf3ffu;
constexpr uint32_t MUTED = 0xa3a8b7ffu;
constexpr uint32_t FAINT = 0x737988ffu;
constexpr uint32_t ACCENT = 0x8b7fd6ffu;
constexpr uint32_t ACCENT_HI = 0xa196e6ffu;
constexpr uint32_t TRACK = 0x272b35ffu;

constexpr int SHOW_KEY = VK_F8;
constexpr const char *SHOW_KEY_LINE = "Press F8 to see the game";
constexpr uint64_t REQUEST_POLL_MS = 500, REQUEST_KEEP_MS = 2000;

// Written by the launcher's Show F1 25 button.
std::wstring show_request() { return runtime::under_swofty("show_game"); }

std::atomic<bool> show_asked{false};

// Looked for on a thread of its own, so a drive that hangs holds up no frame; the file is gone once it is seen.
runtime::OffThread &show_requests()
{
    static auto *watch = new runtime::OffThread(
        [file = show_request()] {
            if (GetFileAttributesW(file.c_str()) == INVALID_FILE_ATTRIBUTES)
                return;
            DeleteFileW(file.c_str());
            show_asked.store(true);
        },
        REQUEST_POLL_MS, REQUEST_KEEP_MS);
    return *watch;
}

uint32_t with_alpha(uint32_t rgba, float k)
{
    uint32_t a = uint32_t(std::clamp(float(rgba & 0xff) * k, 0.0f, 255.0f));
    return (rgba & 0xffffff00u) | a;
}

hud::drawlist::TextStyle style(float px, uint32_t rgba, float tracking = 0)
{
    hud::drawlist::TextStyle s;
    s.px = px;
    s.rgba = rgba;
    s.tracking = px * tracking;
    return s;
}

float text_width(const hud::drawlist::TextStyle &st, const std::string &t)
{
    float w = 0, h = 0;
    hud::drawlist::measure(st, t, &w, &h);
    return w;
}

class CoverScreen {
public:
    void step(const char *what, float fraction, float ceiling);
    Snapshot snapshot();
    void set_subtitle(const char *text);
    bool setup();
    bool active() { return armed.load() || save_held.load(); }
    void reveal_dialog() { dialog.store(true); }
    void screen_opened(const char *name);
    void message(const char *id);
    void profile_failed();
    void profile_waited();
    void profile_loaded();
    void paint(hud::drawlist::Frame &f, uint64_t now);

private:
    void draw(hud::drawlist::Frame &f, uint64_t now, float alpha);
    void draw_line(hud::drawlist::Frame &f);
    void draw_notice(hud::drawlist::Frame &f, SaveNotice n);
    void paint_cover(hud::drawlist::Frame &f, uint64_t now);
    void paint_notice(hud::drawlist::Frame &f, uint64_t now);
    Lift lift_due(uint64_t now);
    void lift(Lift why, uint64_t now);
    void take(Lift why, uint64_t now);
    bool touched();
    void over();
    void stop_presses(const char *why);
    const char *name() const { return kind == Kind::session ? "test session" : "room launch"; }

    std::mutex lock;
    Cover cover;
    Kind kind = Kind::none;
    Progress progress;
    std::string subtitle = "Starting your session";
    std::atomic<bool> armed{false}, dialog{false};
    uint64_t polled_at = 0;
    Signal last = Signal::waiting;

    Watch watch;
    KeyEdge key;
    Touch touch;
    Hand hand;
    Unblock unblock;
    Questions questions;
    std::atomic<bool> unblock_due{false};
    SaveWait save_wait;
    SaveNotice notice_up = SaveNotice::none;
    std::atomic<bool> save_due{false}, save_held{false};
    uint64_t up_at = 0;
    char last_screen[64] = {}, last_message[64] = {};
};

constinit CoverScreen cover_screen;

void CoverScreen::draw(hud::drawlist::Frame &f, uint64_t now, float alpha)
{
    hud::drawlist::reset_state(f);
    f.opacity = alpha;
    float W = f.width, H = f.height, u = H / 1080.0f, cx = W * 0.5f;
    hud::drawlist::rect_gradient(f, 0, 0, W, H, 0, BG_TOP, BG_BOTTOM, 0);

    hud::drawlist::TextStyle word = style(112 * u, TEXT, 0.16f);
    std::string name = "SWOFTY";
    float ww = text_width(word, name);
    float wy = H * 0.30f;
    hud::drawlist::text(f, cx - ww * 0.5f + word.tracking * 0.5f, wy, word, name);

    hud::drawlist::TextStyle tag = style(26 * u, ACCENT_HI, 0.62f);
    std::string tagline = "LAUNCHER";
    float tw = text_width(tag, tagline);
    float ty = wy + 112 * u * 1.25f;
    hud::drawlist::text(f, cx - tw * 0.5f + tag.tracking * 0.5f, ty, tag, tagline);
    float rule = 64 * u, ry = ty + 13 * u;
    hud::drawlist::rect_rounded(f, cx - tw * 0.5f - 24 * u - rule, ry, rule, 2 * u, u, with_alpha(ACCENT, 0.55f));
    hud::drawlist::rect_rounded(f, cx + tw * 0.5f + 24 * u, ry, rule, 2 * u, u, with_alpha(ACCENT, 0.55f));

    hud::drawlist::TextStyle sub = style(34 * u, MUTED, 0.04f);
    float sw = text_width(sub, subtitle);
    float sy = H * 0.55f;
    hud::drawlist::text(f, cx - sw * 0.5f, sy, sub, subtitle);

    float bw = std::min(W * 0.34f, 720 * u * 1.6f), bh = 8 * u, bx = cx - bw * 0.5f, by = H * 0.67f;
    float shown = progress.shown(now);
    int pct = progress.percent(now);

    hud::drawlist::TextStyle status = style(24 * u, MUTED);
    hud::drawlist::TextStyle pctst = style(24 * u, TEXT, 0.04f);
    std::string pt = std::to_string(pct) + "%";
    float ly = by - 24 * u - 34 * u;
    hud::drawlist::text(f, bx, ly, status, progress.label());
    float pw = text_width(pctst, pt);
    hud::drawlist::text(f, bx + bw - pw, ly, pctst, pt);

    hud::drawlist::rect_rounded(f, bx, by, bw, bh, bh * 0.5f, TRACK);
    float fw = std::max(bh, bw * shown);
    hud::drawlist::rect_gradient(f, bx, by, fw, bh, bh * 0.5f, ACCENT, ACCENT_HI, SWOFTY_GRADIENT_HORIZONTAL);
    float sweep = std::fmod(float(now % 1800) / 1800.0f, 1.0f);
    float sx = bx + (fw + 90 * u) * sweep - 90 * u, sl = std::max(sx, bx), sr = std::min(sx + 90 * u, bx + fw);
    if (!progress.completed() && sr - sl > bh)
        hud::drawlist::rect_rounded(f, sl, by, sr - sl, bh, bh * 0.5f, with_alpha(0xffffffffu, 0.22f));
    hud::drawlist::rect_rounded(f, bx + fw - bh, by - 2 * u, bh, bh + 4 * u, (bh + 4 * u) * 0.5f, with_alpha(ACCENT_HI, 0.35f));

    hud::drawlist::TextStyle foot = style(20 * u, FAINT, 0.04f);
    std::string note = "This only takes a moment";
    float nw = text_width(foot, note);
    hud::drawlist::text(f, cx - nw * 0.5f, by + 40 * u, foot, note);
    if (kind == Kind::room) {
        hud::drawlist::TextStyle show = style(24 * u, MUTED, 0.04f);
        std::string line = SHOW_KEY_LINE;
        hud::drawlist::text(f, cx - text_width(show, line) * 0.5f, H * 0.88f, show, line);
    }
}

void CoverScreen::draw_line(hud::drawlist::Frame &f)
{
    hud::drawlist::reset_state(f);
    float W = f.width, H = f.height, u = H / 1080.0f, band = 150 * u;
    hud::drawlist::rect_gradient(f, 0, H - band, W, band, 0, with_alpha(BG_TOP, 0), with_alpha(BG_TOP, 0.92f), 0);
    std::string line = lift_line(hand.why(), watch.menus(), hand.taken());
    hud::drawlist::TextStyle st = style(28 * u, TEXT, 0.02f);
    hud::drawlist::text(f, (W - text_width(st, line)) * 0.5f, H - 74 * u, st, line);
}

void CoverScreen::draw_notice(hud::drawlist::Frame &f, SaveNotice n)
{
    hud::drawlist::reset_state(f);
    float W = f.width, H = f.height, u = H / 1080.0f, row = 42 * u;
    float top = H - 74 * u - row * float(SAVE_LINES - 1), fade = 90 * u;
    hud::drawlist::rect_gradient(f, 0, top - fade - 24 * u, W, fade, 0, with_alpha(BG_TOP, 0), with_alpha(BG_TOP, 0.94f), 0);
    hud::drawlist::rect_gradient(f, 0, top - 24 * u, W, H - top + 24 * u, 0, with_alpha(BG_TOP, 0.94f), with_alpha(BG_TOP, 0.94f),
                                 0);
    for (size_t i = 0; i < SAVE_LINES; i++) {
        hud::drawlist::TextStyle st = style(28 * u, i ? MUTED : TEXT, 0.02f);
        std::string line = save_line(n, i);
        hud::drawlist::text(f, (W - text_width(st, line)) * 0.5f, top + row * float(i), st, line);
    }
}

void CoverScreen::screen_opened(const char *name)
{
    if (!name || (!armed.load() && !unblock_due.load()))
        return;
    uint64_t now = GetTickCount64();
    std::lock_guard<std::mutex> g(lock);
    if (kind == Kind::none)
        return;
    if (!armed.load()) {
        if (unblock.screen(name)) {
            unblock_due.store(false);
            runtime::pad::gate().block(false);
        }
        return;
    }
    watch.screen(name, now);
    if (std::strncmp(last_screen, name, sizeof last_screen - 1) != 0)
        swofty::log("[cover] %s: screen %.63s after %llu s", this->name(), name,
                    (unsigned long long)(up_at ? (now - up_at) / 1000 : 0));
    snprintf(last_screen, sizeof last_screen, "%s", name);
}

void CoverScreen::message(const char *id)
{
    if (!id || (!armed.load() && !unblock_due.load() && !save_due.load()))
        return;
    std::lock_guard<std::mutex> g(lock);
    save_wait.message(id, GetTickCount64());
    if (kind == Kind::none || (!armed.load() && !unblock_due.load()))
        return;
    snprintf(last_message, sizeof last_message, "%s", id);
    if (questions.message(id, watch.menus(), runtime::title::engaged(), !armed.load()))
        stop_presses(id);
}

void CoverScreen::profile_failed()
{
    std::lock_guard<std::mutex> g(lock);
    save_wait.failed(GetTickCount64());
    if ((armed.load() || unblock_due.load()) && questions.save_failed(watch.menus()))
        stop_presses("the profile load failed");
}

void CoverScreen::profile_waited()
{
    std::lock_guard<std::mutex> g(lock);
    if (!save_due.load())
        return;
    save_wait.held(GetTickCount64());
    save_held.store(true);
}

void CoverScreen::profile_loaded()
{
    std::lock_guard<std::mutex> g(lock);
    save_wait.loaded();
    save_due.store(false);
    save_held.store(false);
    if (std::exchange(notice_up, SaveNotice::none) != SaveNotice::none)
        swofty::log("[cover] %s: the save has loaded after all; the start goes on", name());
}

void CoverScreen::stop_presses(const char *why)
{
    bool was = runtime::pad::gate().blocked();
    runtime::pad::gate().block(true);
    if (!was)
        swofty::log("[cover] %s: nothing presses buttons for the player any more before the main menu: %.63s", name(), why);
}

Lift CoverScreen::lift_due(uint64_t now)
{
    if (save_wait.notice(now) != SaveNotice::none)
        return Lift::save;
    Lift asks = questions.lift(watch.stalled(now), cover.lifted());
    if (kind != Kind::room)
        return asks;
    bool asked = key.pressed((GetAsyncKeyState(SHOW_KEY) & 0x8000) != 0 && runtime::game_in_front());
    show_requests().want();
    if (asked || show_asked.load())
        return Lift::asked;
    if (asks != Lift::none)
        return asks;
    return watch.stalled(now) ? Lift::stalled : Lift::none;
}

void CoverScreen::lift(Lift why, uint64_t now)
{
    if (!cover.lift(now))
        return;
    hand.lifted(why);
    if (hand.taken())
        runtime::pad::gate().block(true);
    else
        hud::overlay::joy::want();
    runtime::pad::Stats pad = runtime::pad::stats();
    show_asked.store(false);
    swofty::log(
        "[cover] %s cover lifted after %llu s: %s; step '%s' (%d%%), no new screen or step for %llu s, last screen "
        "'%s', last game message '%s', title %s, main menu %s, virtual pad %s (%llu read(s) of a press by the game), the game is "
        "%s; %s; the start goes on from the main menu",
        name(), (unsigned long long)((now - up_at) / 1000), lift_name(why), progress.label().c_str(), progress.target_percent(),
        (unsigned long long)(watch.idle(now) / 1000), last_screen[0] ? last_screen : "none",
        last_message[0] ? last_message : "none", runtime::title::engaged() ? "passed" : "not passed",
        watch.menus() ? "reached" : "not reached", runtime::pad::why().empty() ? "on" : runtime::pad::why().c_str(),
        (unsigned long long)pad.set, runtime::game_in_front() ? "in front" : "not in front",
        hand.taken()                ? "nothing presses buttons for the player any more"
        : runtime::title::engaged() ? "the title is passed"
                                    : "the title is still pressed until the player presses something");
}

void CoverScreen::take(Lift why, uint64_t now)
{
    if (!hand.take(why))
        return;
    runtime::pad::gate().block(true);
    show_asked.store(false);
    swofty::log("[cover] %s: the player has the game after %llu s: %s; nothing presses buttons for them any more", name(),
                (unsigned long long)((now - up_at) / 1000), why == Lift::stalled ? "they pressed something" : lift_name(why));
}

bool CoverScreen::touched()
{
    Held held;
    bool front = runtime::game_in_front();
    if (front) {
        for (int vk = 1; vk < 256; vk++)
            if (takeover_key(vk) && (GetAsyncKeyState(vk) & 0x8000))
                held.keys[vk >> 6] |= 1ull << (vk & 63);
        for (int i = 0; i < Held::PADS; i++)
            held.pad_read[i] = runtime::pad::real_buttons(i, held.pads[i]);
        const auto &slots = hud::overlay::joy::devices().slots;
        for (int i = 0; i < std::min(Held::JOYS, hud::input::JOY_SLOTS); i++) {
            held.joy_dev[i] = slots[i].dev.load(std::memory_order_acquire);
            held.joys[i] = slots[i].held.load(std::memory_order_relaxed);
        }
    }
    return touch.pressed(held, front);
}

void CoverScreen::over()
{
    // Before armed goes: the screens and messages look at both without the lock.
    if (!unblock.over(watch.menus() || (kind == Kind::session && last == Signal::shown)))
        unblock_due.store(true);
    else
        runtime::pad::gate().block(false);
    armed.store(false);
}

void CoverScreen::step(const char *what, float fraction, float ceiling)
{
    uint64_t now = GetTickCount64();
    std::lock_guard<std::mutex> g(lock);
    if (!progress.step(what, fraction, now, ceiling))
        return;
    watch.step(now);
    if (armed.load())
        swofty::log("[cover] step '%s' (%d%%) after %llu s", progress.label().c_str(), progress.target_percent(),
                    (unsigned long long)(up_at ? (now - up_at) / 1000 : 0));
}

Snapshot CoverScreen::snapshot()
{
    Snapshot out;
    if (!active())
        return out;
    std::lock_guard<std::mutex> g(lock);
    SaveNotice n = save_wait.notice(GetTickCount64());
    if (!armed.load() && n == SaveNotice::none)
        return out;
    out.active = true;
    out.label = n != SaveNotice::none            ? std::string(save_step(n))
                : cover.lifted() && hand.taken() ? std::string(LIFTED_STEP)
                                                 : progress.label();
    out.percent = progress.target_percent();
    return out;
}

void CoverScreen::set_subtitle(const char *text)
{
    if (!text || !*text)
        return;
    std::lock_guard<std::mutex> g(lock);
    subtitle = text;
}

bool CoverScreen::setup()
{
    char env[1024] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_DIRECT_START", env, sizeof env);
    std::string value = n && n < sizeof env ? std::string(env) : std::string(), text;
    if (value.empty())
        text = runtime::read_file(runtime::swofty_root() + L"direct_start.json", size_t(1) << 16);
    else if (value[0] == '@')
        text = runtime::read_file(runtime::wide(value.c_str() + 1), size_t(1) << 16);
    Kind k = request_kind(value, text);
    if (k == Kind::none)
        return false;
    char off[8] = {};
    bool asks = !(GetEnvironmentVariableA("SWOFTY_SAVE_QUESTION", off, sizeof off) && off[0] == '0');
    if (!asks)
        swofty::log("[cover] SWOFTY_SAVE_QUESTION=0: only a question about a device stops the presses for the player");
    std::lock_guard<std::mutex> g(lock);
    kind = k;
    questions.begin(k, asks);
    if (k == Kind::session) {
        json::Value v;
        bool tt = json::parse(text, v) && v["mode"].str() == "time_trial";
        subtitle = tt ? "Starting a Time Trial" : "Starting a Grand Prix session";
    }
    if (k == Kind::room) {
        char told[8] = {};
        bool tells = !(GetEnvironmentVariableA("SWOFTY_ROOM_SAVE_NOTICE", told, sizeof told) && told[0] == '0');
        if (!tells)
            swofty::log("[cover] SWOFTY_ROOM_SAVE_NOTICE=0: a room start that gets no profile waits without telling the player");
        save_wait.begin(tells);
        save_due.store(tells);
        DeleteFileW(show_request().c_str());
        json::Value v;
        bool read = json::parse(text, v);
        swofty::log("[cover] room launch: game mode %s, role %s",
                    !read                         ? "unknown"
                    : v["mode"].str() == "career" ? "co-op career"
                                                  : "lobby",
                    read ? v["role"].str().c_str() : "unknown");
    }
    cover.arm(k == Kind::session ? SESSION_CAP_MS : CAP_MS);
    armed.store(true);
    return true;
}

void CoverScreen::paint(hud::drawlist::Frame &f, uint64_t now)
{
    if (armed.load())
        paint_cover(f, now);
    if (save_held.load())
        paint_notice(f, now);
}

// Goes on after the cover has ended, for as long as the start is held.
void CoverScreen::paint_notice(hud::drawlist::Frame &f, uint64_t now)
{
    std::lock_guard<std::mutex> g(lock);
    SaveNotice n = save_wait.notice(now);
    if (n == SaveNotice::none || cover.up())
        return;
    if (n != std::exchange(notice_up, n))
        swofty::log("[cover] %s: the player is told: %s; the game is held before the main menu, last game message '%s'", name(),
                    save_step(n), last_message[0] ? last_message : "none");
    draw_notice(f, n);
}

void CoverScreen::paint_cover(hud::drawlist::Frame &f, uint64_t now)
{
    std::lock_guard<std::mutex> g(lock);
    if (kind == Kind::room && dialog.load()) {
        over();
        swofty::log("[cover] room launch cover off for the game's online services dialog");
        return;
    }
    if (now - polled_at >= 100) {
        polled_at = now;
        if (kind == Kind::session) {
            int sig = runtime::direct_start_cover_signal();
            last = sig < 0 ? Signal::failed : sig > 0 ? Signal::shown : Signal::waiting;
        } else {
            last = plugin_signal(runtime::direct_start_cover_signal(), runtime::session_host_cover_signal());
        }
    }
    if (last == Signal::waiting && (cover.up() || cover.lifted())) {
        Lift why = lift_due(now);
        if (cover.up()) {
            if (why != Lift::none)
                lift(why, now);
        } else if (why == Lift::asked || why == Lift::device || why == Lift::save || why == Lift::question) {
            take(why, now);
        } else if (!hand.taken() && touched()) {
            take(Lift::stalled, now);
        }
    }
    Event ev = Event::none;
    float alpha = cover.frame(now, last, &ev);
    const char *what = name();
    if (ev == Event::went_up) {
        up_at = now;
        watch.begin(now);
    }
    if (ev == Event::went_up)
        swofty::log("[cover] %s cover up (%.0fx%.0f)", what, double(f.width), double(f.height));
    else if (ev == Event::came_off)
        swofty::log("[cover] %s cover off: %s", what, why_name(cover.why()));
    if (!cover.drawing()) {
        over();
        return;
    }
    if (cover.lifted() && save_wait.notice(now) == SaveNotice::none)
        draw_line(f);
    if (alpha <= 0)
        return;
    if (last == Signal::shown)
        progress.complete("Ready", now);
    draw(f, now, alpha);
}

}

void step(const char *what, float fraction, float ceiling) { cover_screen.step(what, fraction, ceiling); }

Snapshot snapshot() { return cover_screen.snapshot(); }

void set_subtitle(const char *text) { cover_screen.set_subtitle(text); }

bool setup() { return cover_screen.setup(); }

bool active() { return cover_screen.active(); }

void reveal_dialog() { cover_screen.reveal_dialog(); }

void screen(const char *name) { cover_screen.screen_opened(name); }

void message(const char *id) { cover_screen.message(id); }

void profile_failed() { cover_screen.profile_failed(); }

void profile_waited() { cover_screen.profile_waited(); }

void profile_loaded() { cover_screen.profile_loaded(); }

void paint(hud::drawlist::Frame &f, uint64_t now) { cover_screen.paint(f, now); }

}
