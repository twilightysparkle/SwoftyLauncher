// Host unit test for the radio module (std lib radio): the post checks (UTF-8 text, speaker, clip path, WAV length),
// the per-addon rate limit, the one-channel queue that turns posted lines into radio.line, radio.line.start and
// radio.line.end (core/audio/radio_logic.hpp), the v2 clip mixer and transcript lines, and swofty/fake_radio.hpp with
// the helpers in swofty/systems/radio.hpp.
#include "core/audio/radio_logic.hpp"

#include <swofty/fake_radio.hpp>
#include <swofty/systems/radio.hpp>

#include <cmath>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

namespace rl = swofty_core::radio;
namespace rd = swofty::radio;

static int fails;

static void expect(bool ok, const std::string &what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    fails += !ok;
}

static_assert(sizeof(SwoftyRadioLine) == 64 && offsetof(SwoftyRadioLine, audio) == 32);
static_assert(offsetof(SwoftyRadioLine, clips) == 40 && offsetof(SwoftyRadioLine, clip_count) == 48 &&
              offsetof(SwoftyRadioLine, gain) == 52 && offsetof(SwoftyRadioLine, flags) == 56);
static_assert(sizeof(SwoftyRadio) == 32 && offsetof(SwoftyRadio, pending) == 24);
static_assert(sizeof(rd::events::Line) == 412);
static_assert(sizeof(rd::events::Started) == sizeof(rd::events::Line) && sizeof(rd::events::Ended) == sizeof(rd::events::Line));
static_assert(offsetof(rd::events::Line, id) == 8 && offsetof(rd::events::Line, text) == 156 &&
              offsetof(rd::events::Line, addon) == 28 && offsetof(rd::events::Line, driver) == 92 &&
              offsetof(rd::events::Line, reason) == 24 && offsetof(rd::events::Line, flags) == 25);

struct Sink {
    std::vector<rl::Moment> got;
    void operator()(const rl::Moment &m) { got.push_back(m); }
    void clear() { got.clear(); }
    std::string order() const
    {
        std::string s;
        for (auto &m : got)
            s += m.kind == rl::Moment::Kind::line ? 'L' : m.kind == rl::Moment::Kind::start ? 'S' : 'E';
        return s;
    }
    size_t count(rl::Moment::Kind k) const
    {
        size_t n = 0;
        for (auto &m : got)
            n += m.kind == k;
        return n;
    }
};

static rl::Request req(const char *text, uint8_t category = 0, uint8_t vehicle = 3, uint32_t duration = 2000)
{
    rl::Request r;
    r.text = text;
    r.category = category;
    r.vehicle = vehicle;
    r.duration_ms = duration;
    return r;
}

static std::vector<uint8_t> wav(uint32_t rate, uint32_t data_bytes, uint16_t format = 1, bool list = false,
                                size_t present = ~size_t(0))
{
    std::vector<uint8_t> b;
    auto put = [&](const void *p, size_t n) { b.insert(b.end(), (const uint8_t *)p, (const uint8_t *)p + n); };
    auto u32 = [&](uint32_t v) { put(&v, 4); };
    auto u16 = [&](uint16_t v) { put(&v, 2); };
    put("RIFF", 4);
    u32(0);
    put("WAVE", 4);
    put("fmt ", 4);
    u32(16);
    u16(format);
    u16(1);
    u32(rate);
    u32(rate * 2);
    u16(2);
    u16(16);
    if (list) {
        put("LIST", 4);
        u32(5);
        put("abcde\0", 6);
    }
    put("data", 4);
    u32(data_bytes);
    size_t have = present == ~size_t(0) ? data_bytes : present;
    b.insert(b.end(), have, 0);
    return b;
}

static std::optional<uint32_t> wav_ms(const std::vector<uint8_t> &b, size_t head = ~size_t(0))
{
    return rl::wav_duration_ms(b.data(), std::min(head, b.size()), b.size());
}

static void text_checks()
{
    size_t n = 0;
    expect(rl::check_text("Box, box.", 240, n) == SWOFTY_RADIO_OK && n == 9, "plain text is ok");
    expect(rl::check_text("Fuites d'eau \xC3\xA9\xE2\x80\x99 \xF0\x9F\x8F\x81", 240, n) == SWOFTY_RADIO_OK,
           "multibyte UTF-8 is ok");
    expect(rl::check_text("", 240, n) == SWOFTY_RADIO_BAD_TEXT, "empty text is refused");
    expect(rl::check_text(nullptr, 240, n) == SWOFTY_RADIO_BAD_TEXT, "no text is refused");
    expect(rl::check_text("a\xFF"
                          "b",
                          240, n) == SWOFTY_RADIO_BAD_TEXT,
           "0xFF is invalid UTF-8");
    expect(rl::check_text("a\x80"
                          "b",
                          240, n) == SWOFTY_RADIO_BAD_TEXT,
           "a lone continuation byte is invalid");
    expect(rl::check_text("\xC0\xAF", 240, n) == SWOFTY_RADIO_BAD_TEXT, "an overlong two byte form is invalid");
    expect(rl::check_text("\xE0\x80\xAF", 240, n) == SWOFTY_RADIO_BAD_TEXT, "an overlong three byte form is invalid");
    expect(rl::check_text("\xED\xA0\x80", 240, n) == SWOFTY_RADIO_BAD_TEXT, "a surrogate is invalid");
    expect(rl::check_text("\xF4\x90\x80\x80", 240, n) == SWOFTY_RADIO_BAD_TEXT, "past U+10FFFF is invalid");
    expect(rl::check_text("\xE2\x82", 240, n) == SWOFTY_RADIO_BAD_TEXT, "a cut sequence is invalid");
    expect(rl::check_text("line one\nline two", 240, n) == SWOFTY_RADIO_BAD_TEXT, "a newline is a control character");
    expect(rl::check_text("tab\there", 240, n) == SWOFTY_RADIO_BAD_TEXT, "a tab is a control character");
    expect(rl::check_text(std::string(240, 'a').c_str(), 240, n) == SWOFTY_RADIO_OK && n == 240, "240 bytes fit");
    expect(rl::check_text(std::string(241, 'a').c_str(), 240, n) == SWOFTY_RADIO_TOO_LONG, "241 bytes are too long");
    std::string straddle = std::string(239, 'a') + "\xC3\xA9";
    expect(rl::check_text(straddle.c_str(), 240, n) == SWOFTY_RADIO_TOO_LONG, "a character past the cap is too long, not cut");
    expect(rl::check_text(std::string(100000, 'a').c_str(), 240, n) == SWOFTY_RADIO_TOO_LONG, "a huge text is too long");
}

static void speaker_checks()
{
    std::string d;
    expect(rl::check_speaker(3, nullptr, 0, 0, d) == SWOFTY_RADIO_OK, "a vehicle alone names the speaker");
    expect(rl::check_speaker(255, "game/hamilton", 1, 2, d) == SWOFTY_RADIO_OK && d == "game/hamilton",
           "a driver alone names the speaker");
    expect(rl::check_speaker(255, nullptr, 0, 0, d) == SWOFTY_RADIO_BAD_SPEAKER, "no vehicle and no driver is refused");
    expect(rl::check_speaker(255, "", 0, 0, d) == SWOFTY_RADIO_BAD_SPEAKER, "an empty driver counts as none");
    expect(rl::check_speaker(22, nullptr, 0, 0, d) == SWOFTY_RADIO_BAD_SPEAKER, "vehicle 22 is refused");
    expect(rl::check_speaker(21, nullptr, 0, 0, d) == SWOFTY_RADIO_OK, "vehicle 21 is ok");
    expect(rl::check_speaker(3, nullptr, 2, 0, d) == SWOFTY_RADIO_BAD_SPEAKER, "role 2 is refused");
    expect(rl::check_speaker(3, nullptr, 0, 3, d) == SWOFTY_RADIO_BAD_SPEAKER, "category 3 is refused");
    expect(rl::check_speaker(255, std::string(64, 'x').c_str(), 0, 0, d) == SWOFTY_RADIO_BAD_SPEAKER,
           "a 64 byte driver ref is refused");
    expect(rl::check_speaker(255, std::string(63, 'x').c_str(), 0, 0, d) == SWOFTY_RADIO_OK, "a 63 byte driver ref is ok");
    expect(rl::check_speaker(255, "bad\xFF", 0, 0, d) == SWOFTY_RADIO_BAD_SPEAKER, "an invalid UTF-8 driver ref is refused");
}

static void audio_checks()
{
    std::string rel;
    expect(rl::check_audio_path(nullptr, rel) == SWOFTY_RADIO_OK && rel.empty(), "no clip is ok");
    expect(rl::check_audio_path("", rel) == SWOFTY_RADIO_OK && rel.empty(), "an empty clip is none");
    expect(rl::check_audio_path("radio/box.wav", rel) == SWOFTY_RADIO_OK && rel == "radio/box.wav", "a relative .wav is ok");
    expect(rl::check_audio_path("radio\\BOX.WAV", rel) == SWOFTY_RADIO_OK && rel == "radio/BOX.WAV",
           "backslashes and case are normalised");
    expect(rl::check_audio_path("../box.wav", rel) == SWOFTY_RADIO_BAD_AUDIO, ".. is refused");
    expect(rl::check_audio_path("a/../../box.wav", rel) == SWOFTY_RADIO_BAD_AUDIO, "a climbing path is refused");
    expect(rl::check_audio_path("/box.wav", rel) == SWOFTY_RADIO_BAD_AUDIO, "an absolute path is refused");
    expect(rl::check_audio_path("C:\\box.wav", rel) == SWOFTY_RADIO_BAD_AUDIO, "a drive path is refused");
    expect(rl::check_audio_path("box.ogg", rel) == SWOFTY_RADIO_BAD_AUDIO, "an .ogg is refused");
    expect(rl::check_audio_path("box.wav.exe", rel) == SWOFTY_RADIO_BAD_AUDIO, "a name that only contains .wav is refused");
    expect(rl::check_audio_path((std::string(120, 'a') + ".wav").c_str(), rel) == SWOFTY_RADIO_BAD_AUDIO,
           "a long path is refused");
}

static void wav_checks()
{
    expect(wav_ms(wav(8000, 16000)) == 1000u, "16000 bytes at 16000 B/s are 1000 ms");
    expect(wav_ms(wav(44100, 88200 * 3)) == 3000u, "44.1 kHz mono 3 s");
    expect(wav_ms(wav(8000, 16000, 1, true)) == 1000u, "a LIST chunk before data is skipped");
    expect(wav_ms(wav(8000, 16000, 1, false, 8000)) == 500u, "the data size is cut to what the file holds");
    expect(!wav_ms(wav(8000, 16000, 3)), "a float WAV is refused");
    expect(!wav_ms(wav(8000, 16000, 2)), "an ADPCM WAV is refused");
    expect(!wav_ms(wav(8000, 0)), "a WAV with no audio is refused");
    expect(!wav_ms(wav(0, 16000)), "a zero byte rate is refused");
    expect(!wav_ms(wav(8000, 16000), 30), "a head that ends before data is refused");
    std::vector<uint8_t> notwav = wav(8000, 16000);
    notwav[8] = 'X';
    expect(!wav_ms(notwav), "RIFF without WAVE is refused");
    expect(!rl::wav_duration_ms(nullptr, 0, 0), "an empty file is refused");
    std::vector<uint8_t> huge = wav(8000, 16000);
    huge[16] = 0xff;
    huge[17] = 0xff;
    huge[18] = 0xff;
    huge[19] = 0x7f;
    expect(!wav_ms(huge), "a fmt chunk that runs past the head is refused");
}

static void duration_checks()
{
    expect(rl::planned_ms(5000, 1000, 10) == 5000, "an asked length wins");
    expect(rl::planned_ms(0, 2500, 10) == 2500, "the clip's length is next");
    expect(rl::planned_ms(0, 0, 10) == 1800, "the text's length is last: 1200 + 60 per character");
    expect(rl::planned_ms(0, 0, 1000) == 15000, "a long text stops at 15 s");
    expect(rl::planned_ms(10, 0, 0) == 800, "an asked length is raised to the minimum");
    expect(rl::planned_ms(99999, 0, 0) == 30000, "an asked length is cut at the maximum");
    expect(rl::planned_ms(0, 120000, 0) == 30000, "a long clip is cut at the maximum");
    expect(rl::planned_ms(0, 100, 0) == 800, "a short clip is raised to the minimum");
    expect(rl::code_points("a\xC3\xA9\xE2\x82\xAC\xF0\x9F\x8F\x81") == 4, "length counts characters, not bytes");
}

static void rate_checks()
{
    rl::Channel c;
    bool all = true;
    for (int i = 0; i < SWOFTY_RADIO_RATE_LINES; i++)
        all = all && c.rate("a.one", 100.0 + i * 0.1) == SWOFTY_RADIO_OK;
    expect(all, "eight calls in the window pass");
    expect(c.rate("a.one", 101.0) == SWOFTY_RADIO_RATE_LIMITED, "the ninth is rate limited");
    expect(c.rate("a.one", 101.5) == SWOFTY_RADIO_RATE_LIMITED, "a refused call still counts");
    expect(c.rate("b.two", 101.0) == SWOFTY_RADIO_OK, "another addon has its own window");
    expect(c.rate("a.one", 109.9) == SWOFTY_RADIO_RATE_LIMITED, "still limited just before the window ends");
    expect(c.rate("a.one", 125.0) == SWOFTY_RADIO_OK, "the window clears");
}

static void order_checks()
{
    rl::Channel c;
    Sink s;
    uint32_t a = 0, b = 0, d = 0;
    c.add("x", req("other"), 0.0, a);
    c.add("x", req("strategy", 1), 0.1, b);
    c.add("x", req("incident", 2), 0.2, d);
    expect((a & rd::ID_BIT) && (b & rd::ID_BIT) && a != b && b != d, "ids have bit 31 set and differ");
    c.tick(1.0, 7, false, s);
    expect(s.order() == "LLLS", "three lines are announced, then the best starts: " + s.order());
    expect(std::string(s.got[3].payload.text) == "incident" && s.got[3].payload.id == d, "the incident goes first");
    s.clear();
    c.tick(2.0, 7, false, s);
    expect(s.order().empty(), "nothing else starts while one plays");
    c.tick(3.01, 7, false, s);
    expect(s.order() == "E" && s.got[0].payload.reason == rd::End::finished && s.got[0].payload.id == d,
           "the first ends when its time is up");
    s.clear();
    c.tick(3.2, 7, false, s);
    expect(s.order().empty(), "a gap of 0.4 s follows a line");
    c.tick(3.5, 7, false, s);
    expect(s.order() == "S" && s.got[0].payload.id == b, "the strategy line is next");
    s.clear();
    c.tick(5.6, 7, false, s);
    c.tick(6.1, 7, false, s);
    expect(s.order() == "ES" && s.got[1].payload.id == a, "then the other line: " + s.order());
    s.clear();
    c.tick(8.2, 7, false, s);
    expect(s.order() == "E" && c.queued() == 0 && !c.playing(), "the queue ends empty");
}

static void fifo_and_event_checks()
{
    rl::Channel c;
    Sink s;
    uint32_t a = 0, b = 0;
    c.add("x", req("first", 0, 1, 1000), 0.0, a);
    c.add("x", req("second", 0, 2, 1000), 0.0, b);
    c.tick(0.5, 1, false, s);
    expect(s.order() == "LLS" && s.got[2].payload.id == a, "equal categories play in the order posted");
    const rl::Moment &line = s.got[0], &start = s.got[2];
    expect(line.payload.played_ms == 0 && line.payload.reason == rd::End::finished, "radio.line carries no play time");
    expect(line.payload.vehicle == 1 && line.payload.role == rd::Role::engineer && line.payload.duration_ms == 1000,
           "the payload carries the speaker and length");
    expect(std::string(line.payload.text) == "first" && std::string(line.payload.addon) == "x" && line.addon == "x" &&
               line.payload.has_audio == 0,
           "text and the posting addon are carried");
    expect(start.payload.size == sizeof(rd::events::Line) && start.payload.payload_version == 1,
           "payloads are sized and versioned");
    s.clear();
    c.tick(1.7, 1, false, s);
    expect(s.order() == "E" && s.got[0].payload.played_ms == 1200,
           "the end carries the time it played: " + std::to_string(s.got[0].payload.played_ms));
    uint32_t order_ok = 1;
    rl::Channel e;
    Sink t;
    for (int i = 0; i < 3; i++) {
        uint32_t id = 0;
        e.add("x", req("line", 0, 1, 1000), 0.0, id);
    }
    for (double now = 0.0; now < 12.0; now += 0.1)
        e.tick(now, 1, false, t);
    int open = 0;
    for (auto &m : t.got) {
        open += m.kind == rl::Moment::Kind::start ? 1 : m.kind == rl::Moment::Kind::end ? -1 : 0;
        order_ok &= open >= 0 && open <= 1;
    }
    expect(order_ok && open == 0 && t.count(rl::Moment::Kind::start) == 3,
           "at most one line is open at a time, and all three play");
}

static void clip_checks()
{
    rl::Channel c;
    Sink s;
    uint32_t id = 0;
    rl::Request r = req("with a clip", 0, 5, 0);
    r.audio = "radio/box.wav";
    r.clip_ms = 2400;
    c.add("x", r, 0.0, id);
    c.tick(0.1, 1, false, s);
    expect(s.order() == "LS" && s.got[1].audio == "radio/box.wav" && s.got[1].payload.has_audio == 1 &&
               s.got[1].payload.duration_ms == 2400,
           "a clip line starts at once with its clip and the clip's length");
    s.clear();
    c.tick(2.4, 1, false, s);
    expect(s.order().empty(), "it runs for the clip's length");
    c.tick(2.6, 1, false, s);
    expect(s.order() == "E", "and ends after it");
}

static void cancel_checks()
{
    rl::Channel c;
    Sink s;
    uint32_t a = 0, b = 0, d = 0;
    c.add("x", req("playing", 0, 1, 5000), 0.0, a);
    c.add("x", req("queued", 0, 1, 5000), 0.0, b);
    c.add("y", req("theirs", 0, 1, 5000), 0.0, d);
    c.tick(0.1, 1, false, s);
    s.clear();
    expect(c.cancel("y", a) == SWOFTY_RADIO_UNKNOWN, "another addon's line cannot be cancelled");
    expect(c.cancel("x", 0x80001234u) == SWOFTY_RADIO_UNKNOWN, "an unknown id is unknown");
    expect(c.pending("x") == 2 && c.pending("y") == 1, "pending counts the addon's own lines");
    expect(c.cancel("x", b) == SWOFTY_RADIO_OK, "a queued line can be cancelled");
    expect(c.cancel("x", b) == SWOFTY_RADIO_UNKNOWN, "twice is unknown");
    expect(c.pending("x") == 1, "a cancelled line is not pending");
    c.tick(0.2, 1, false, s);
    expect(s.order() == "E" && s.got[0].payload.id == b && s.got[0].payload.reason == rd::End::cancelled &&
               s.got[0].payload.played_ms == 0,
           "a queued line ends cancelled with no start");
    s.clear();
    expect(c.cancel("x", a) == SWOFTY_RADIO_OK, "the playing line can be cancelled");
    c.tick(0.3, 1, false, s);
    expect(s.order() == "E" && s.got[0].payload.id == a && s.got[0].payload.reason == rd::End::cancelled &&
               s.got[0].payload.played_ms > 0,
           "it ends cancelled after it played");
    s.clear();
    c.tick(0.5, 1, false, s);
    expect(s.order().empty(), "the gap holds the next line");
    c.tick(0.8, 1, false, s);
    expect(s.order() == "S" && s.got[0].payload.id == d, "the other addon's line follows");
    uint32_t e = 0;
    rl::Channel f;
    Sink t;
    f.add("x", req("early", 0, 1, 1000), 0.0, e);
    f.cancel("x", e);
    f.tick(0.1, 1, false, t);
    expect(t.order() == "LE" && t.got[1].payload.reason == rd::End::cancelled,
           "cancelled before its first tick: posted then cancelled");
}

static void game_radio_checks()
{
    rl::Channel c;
    Sink s;
    uint32_t a = 0, b = 0;
    c.add("x", req("waits", 0, 1, 3000), 0.0, a);
    c.tick(0.1, 1, true, s);
    expect(s.order() == "L", "a line is announced while the game's radio is on");
    s.clear();
    c.tick(2.0, 1, true, s);
    expect(s.order().empty(), "it does not start over the game's radio");
    c.tick(2.1, 1, false, s);
    expect(s.order().empty(), "the gap of 0.4 s follows the game's line");
    c.tick(2.5, 1, false, s);
    expect(s.order() == "S", "it starts when the game's radio is over");
    s.clear();
    c.add("x", req("later", 0, 1, 3000), 2.2, b);
    c.tick(2.6, 1, true, s);
    expect(s.order() == "LE" && s.got[1].payload.id == a && s.got[1].payload.reason == rd::End::preempted,
           "the game's radio cuts a playing line: " + s.order());
    s.clear();
    c.tick(3.0, 1, true, s);
    c.tick(3.2, 1, false, s);
    expect(s.order().empty(), "the next line waits out the gap");
    c.tick(3.5, 1, false, s);
    expect(s.order() == "S" && s.got[0].payload.id == b, "the next line waits, then goes after it");
    expect(c.pending("x") == 1, "a preempted line is not played again");
}

static void handed_checks()
{
    rl::Channel c;
    Sink s;
    uint32_t a = 0, b = 0;
    c.add("x", req("to the game", 0, 1, 2000), 0.0, a);
    c.tick(0.1, 1, false, s);
    expect(s.order() == "LS", "it starts");
    expect(c.hand(a) && !c.hand(a + 1), "the playing line is handed to the game, no other");
    s.clear();
    c.tick(0.2, 1, true, s);
    expect(s.order().empty(), "the game's radio does not preempt a handed line (it is the game's line)");
    c.tick(5.0, 1, false, s);
    expect(s.order().empty(), "its planned end does not end it");
    c.handed_end(a, rd::End::finished);
    c.tick(5.1, 1, false, s);
    expect(s.order() == "E" && s.got[0].payload.reason == rd::End::finished, "the game's end ends it");
    s.clear();
    c.add("x", req("never played", 0, 1, 2000), 6.0, b);
    c.tick(6.1, 1, false, s);
    c.hand(b);
    c.handed_end(b, rd::End::dropped);
    c.handed_end(b, rd::End::finished);
    c.tick(6.2, 1, false, s);
    expect(s.order() == "LSE" && s.got[2].payload.reason == rd::End::dropped, "a carrier the game never played: dropped");
    s.clear();
    uint32_t d = 0;
    c.add("x", req("slack", 0, 1, 2000), 7.0, d);
    c.tick(7.1, 1, false, s);
    c.hand(d);
    c.tick(7.1 + 2.0 + rl::HAND_SLACK_SECONDS - 0.1, 1, false, s);
    expect(s.order() == "LS", "the slack holds it");
    c.tick(7.1 + 2.0 + rl::HAND_SLACK_SECONDS + 0.1, 1, false, s);
    expect(s.order() == "LSE", "past the slack it finishes");
    s.clear();
    uint32_t e = 0;
    c.add("x", req("cancel", 0, 1, 2000), 50.0, e);
    c.tick(50.1, 1, false, s);
    c.hand(e);
    c.cancel("x", e);
    c.tick(50.2, 1, false, s);
    expect(s.order() == "LSE" && s.got[2].payload.reason == rd::End::cancelled, "a handed line is cancelled");
}

static void clip_tracker_checks()
{
    rl::ClipTracker t;
    expect(!t.ends(5), "nothing plays at first");
    t.started(7);
    expect(!t.ends(5) && t.id() == 7, "the end of a line that never played leaves the clip alone");
    expect(t.ends(7) && !t.ends(7), "the playing line's end stops its clip once");
    t.started(8);
    t.started(9);
    expect(!t.ends(8) && t.ends(9), "a newer clip replaces the older one");

    rl::Channel c;
    Sink s;
    uint32_t a = 0, b = 0;
    rl::Request r = req("clip a", 0, 1, 5000);
    r.audio = "a.wav";
    c.add("x", r, 0.0, a);
    r.audio = "b.wav";
    c.add("x", r, 0.0, b);
    rl::ClipTracker live;
    auto feed = [&](const rl::Moment &m) {
        s(m);
        if (m.kind == rl::Moment::Kind::start && m.payload.has_audio)
            live.started(m.payload.id);
    };
    c.tick(0.1, 1, false, feed);
    c.cancel("x", b);
    s.clear();
    c.tick(0.2, 1, false, feed);
    expect(s.order() == "E" && s.got[0].payload.id == b && !live.ends(b) && live.id() == a,
           "cancelling a queued clip line does not stop the playing clip");
    c.tick(5.2, 1, false, feed);
    expect(live.ends(a), "a clip line that finishes stops its own clip");
}

static void room_checks()
{
    rl::Channel c;
    uint32_t id = 0;
    for (size_t i = 0; i < rl::QUEUE_LINES; i++)
        c.add("x", req("fill", 1), 0.0, id);
    expect(c.room(1) == SWOFTY_RADIO_FULL && c.room(0) == SWOFTY_RADIO_FULL,
           "a full queue has no room for an equal or lower category");
    expect(c.room(2) == SWOFTY_RADIO_OK, "a higher category finds room");
    expect(c.add("x", req("same", 1), 0.0, id) == SWOFTY_RADIO_FULL, "add agrees with room");
}

static void limits_checks()
{
    rl::Channel c;
    Sink s;
    uint32_t id = 0;
    for (size_t i = 0; i < rl::QUEUE_LINES; i++)
        expect(c.add("x", req("o", 0, 1, 1000), 0.0, id) == SWOFTY_RADIO_OK, "queue slot " + std::to_string(i));
    expect(c.add("x", req("o", 0, 1, 1000), 0.0, id) == SWOFTY_RADIO_FULL, "a full queue refuses an equal line");
    expect(c.add("x", req("s", 1, 1, 1000), 0.0, id) == SWOFTY_RADIO_OK, "a higher line takes the place of a lower one");
    uint32_t inc = id;
    c.tick(0.1, 1, false, s);
    size_t dropped = 0;
    for (auto &m : s.got)
        dropped += m.kind == rl::Moment::Kind::end && m.payload.reason == rd::End::dropped;
    expect(dropped == 1 && s.count(rl::Moment::Kind::line) == rl::QUEUE_LINES + 1, "the lowest, newest line ends dropped");
    bool dropped_is_last = false;
    for (auto &m : s.got)
        if (m.kind == rl::Moment::Kind::end && m.payload.reason == rd::End::dropped)
            dropped_is_last = std::string(m.payload.text) == "o";
    expect(dropped_is_last, "the dropped line was a lower one");
    expect(s.got.back().kind == rl::Moment::Kind::start && s.got.back().payload.id == inc, "the new, higher line plays first");

    rl::Channel e;
    Sink t;
    e.add("x", req("old", 0, 1, 1000), 0.0, id);
    e.add("x", req("first", 2, 1, 1000), 0.0, id);
    e.tick(0.1, 1, true, t);
    t.clear();
    e.tick(29.9, 1, true, t);
    expect(t.order().empty(), "a waiting line is kept for 30 s");
    e.tick(30.1, 1, true, t);
    expect(t.order() == "EE" && t.got[0].payload.reason == rd::End::expired, "then it ends expired: " + t.order());
}

static void session_checks()
{
    rl::Channel c;
    Sink s;
    uint32_t a = 0, b = 0;
    c.add("x", req("before the first tick", 0, 1, 5000), 0.0, a);
    c.tick(0.1, 4, false, s);
    expect(s.order() == "LS", "the first tick keeps what was posted before it");
    s.clear();
    c.add("x", req("queued", 0, 1, 5000), 0.2, b);
    c.tick(0.3, 4, false, s);
    s.clear();
    c.tick(0.4, 5, false, s);
    expect(s.order() == "EE" && s.got[0].payload.id == a && s.got[1].payload.id == b &&
               s.got[0].payload.reason == rd::End::lost && s.got[1].payload.reason == rd::End::lost,
           "a new session ends every line as lost: " + s.order());
    expect(c.pending("x") == 0 && !c.playing(), "and the channel is empty");
}

static rl::Pcm tone(uint32_t frames, int16_t value, uint32_t rate = 22050, uint16_t channels = 1)
{
    rl::Pcm p;
    p.rate = rate;
    p.channels = channels;
    p.samples.assign(size_t(frames) * channels, value);
    return p;
}

static std::optional<rl::Pcm> reread(const rl::Mixed &m) { return rl::read_pcm16(m.wav->data(), m.wav->size()); }

static void mix_checks()
{
    std::vector<uint8_t> bytes = rl::wav_bytes(tone(441, 1234));
    auto back = rl::read_pcm16(bytes.data(), bytes.size());
    expect(back && back->rate == 22050 && back->channels == 1 && back->samples.size() == 441 && back->samples[7] == 1234,
           "a 16-bit WAV reads back");
    auto ms = rl::wav_duration_ms(bytes.data(), bytes.size(), bytes.size());
    expect(ms && *ms == 20, "and its length is 20 ms");
    std::vector<uint8_t> streamed = bytes;
    streamed[40] = 0x00, streamed[41] = 0xff, streamed[42] = 0xff, streamed[43] = 0xff;
    auto cut = rl::read_pcm16(streamed.data(), streamed.size());
    expect(cut && cut->samples.size() == 441, "a streamed WAV's data size is cut to what the file holds");
    std::vector<uint8_t> eight = bytes;
    eight[34] = 8;
    expect(!rl::read_pcm16(eight.data(), eight.size()), "8-bit PCM is refused");
    std::vector<uint8_t> floats = bytes;
    floats[20] = 3;
    expect(!rl::read_pcm16(floats.data(), floats.size()) && !rl::read_pcm16(bytes.data(), 30),
           "float and short files are refused");

    auto joined = rl::mix_clips({tone(1000, 1000), tone(1000, 1000), tone(1000, 1000)}, 1.0f);
    uint32_t fade = 22050 * rl::CROSSFADE_MS / 1000;
    auto j = joined ? reread(*joined) : std::nullopt;
    expect(j && j->samples.size() == 3000 - 2 * fade,
           "three clips overlap by the crossfade: " + std::to_string(j ? j->samples.size() : 0));
    bool flat = j.has_value();
    for (size_t i = 0; j && i < j->samples.size(); i++)
        flat = flat && j->samples[i] == 1000;
    expect(flat, "a crossfade between equal clips keeps the level");
    expect(joined && joined->ms == uint32_t((3000 - 2 * fade) * 1000 / 22050), "the mix's length is in ms");

    auto ramp = rl::mix_clips({tone(1000, 0), tone(1000, 10000)}, 1.0f);
    auto r = ramp ? reread(*ramp) : std::nullopt;
    bool rising = r.has_value();
    for (size_t i = 1000 - fade; r && i < 1000; i++)
        rising = rising && r->samples[i] >= r->samples[i - 1] && r->samples[i] > 0 && r->samples[i] < 10000;
    expect(rising && r->samples[1000] == 10000, "the crossfade rises from one clip into the next");

    auto level = [](float gain, int16_t v) {
        auto m = rl::mix_clips({tone(200, v)}, gain);
        auto p = m ? reread(*m) : std::nullopt;
        return p ? int(p->samples[100]) : -1;
    };
    expect(level(0.5f, 1000) == 500 && level(2.3f, 1000) == 2300 && level(4.0f, 1000) == 4000, "gain scales the samples");
    expect(level(5.0f, 1000) == 4000 && level(0.0f, 1000) == 1000 && level(-1.0f, 1000) == 1000 &&
               level(std::nanf(""), 1000) == 1000,
           "gain is capped at 4, and 0, below 0 and NaN play as recorded");
    const int ceiling = int(std::lround(32767.0 * std::pow(10.0, SWOFTY_RADIO_LIMIT_MILLIDB / 20000.0))) + 1;
    expect(level(4.0f, 20000) <= ceiling && level(4.0f, 20000) >= ceiling - 2 && level(4.0f, -20000) >= -ceiling &&
               level(4.0f, -20000) <= -ceiling + 2,
           "a gained clip over full scale is held at the limiter's ceiling");
    expect(level(1.0f, 32767) == 32767, "a mix that stays within full scale is not limited");

    rl::Pcm burst = tone(22050, 1000);
    for (size_t i = 11025; i < 11025 + 220; i++)
        burst.samples[i] = int16_t(i % 2 ? 20000 : -20000);
    auto limited = rl::mix_clips({burst}, 2.3f);
    auto lp = limited ? reread(*limited) : std::nullopt;
    int peak = 0;
    bool falls = true;
    for (size_t i = 0; lp && i < lp->samples.size(); i++)
        peak = std::max(peak, std::abs(int(lp->samples[i])));
    for (size_t i = 11025 - 40; lp && i < 11025; i++)
        falls = falls && lp->samples[i] <= lp->samples[i - 1] && lp->samples[i] > 0;
    expect(lp && peak <= ceiling && peak >= ceiling - 2, "a burst over full scale is held at the ceiling, not clipped");
    expect(lp && lp->samples[10000] == 2300 && lp->samples[22000] == 2300, "the limiter leaves the rest of the line alone");
    expect(lp && falls && lp->samples[11024] < 2300, "the gain ramps down ahead of the burst");
    expect(!rl::mix_clips({tone(100, 1), tone(100, 1, 44100)}, 1.0f) &&
               !rl::mix_clips({tone(100, 1), tone(100, 1, 22050, 2)}, 1.0f),
           "clips of different rates or channel counts are refused");
    expect(!rl::mix_clips({}, 1.0f) && !rl::mix_clips({tone(0, 1)}, 1.0f), "no clips, or an empty clip, are refused");
    auto capped = rl::mix_clips({tone(22050, 5)}, 1.0f, rl::CROSSFADE_MS, 100);
    expect(capped && capped->ms == 100, "a mix is cut at the line's longest length");
    auto stereo = rl::mix_clips({tone(4800, 7, 48000, 2), tone(4800, 7, 48000, 2)}, 1.0f);
    auto st = stereo ? reread(*stereo) : std::nullopt;
    expect(st && st->channels == 2 && st->rate == 48000 && st->frames() == 9600 - 48000 * rl::CROSSFADE_MS / 1000,
           "stereo clips mix by frames");
    auto shorts = rl::mix_clips({tone(90, 7), tone(90, 7)}, 1.0f);
    auto sh = shorts ? reread(*shorts) : std::nullopt;
    expect(sh && sh->samples.size() == 180 - 30, "a short clip's crossfade is a third of it");
}

static rl::Request transcript(const char *text)
{
    rl::Request r = req(text, 0, 0, 0);
    r.role = 1;
    r.transcript = true;
    return r;
}

static void transcript_checks()
{
    rl::Channel c;
    Sink s;
    uint32_t a = 0, b = 0, t = 0;
    c.add("x", req("engineer talking", 0, 0, 5000), 0.0, a);
    c.tick(0.1, 1, false, s);
    expect(s.order() == "LS", "the engineer's line plays");
    s.clear();
    c.add("x", transcript("Box box, copy."), 0.2, t);
    c.add("x", req("engineer reply", 2, 0, 5000), 0.2, b);
    expect(c.queued() == 1 && c.showing() == 1 && c.pending("x") == 3, "a transcript is shown, not queued");
    c.tick(0.3, 1, false, s);
    expect(s.order() == "LLS" && s.got[2].payload.id == t, "it starts on the next tick while a line plays: " + s.order());
    const rd::events::Line p = s.got[2].payload;
    expect(rd::transcript(p) && p.has_audio == 0 && p.role == rd::Role::driver && !rd::transcript(s.got[0].payload),
           "its payload says transcript, no audio");
    expect(p.duration_ms == rl::planned_ms(0, 0, std::strlen("Box box, copy.")), "its length comes from the text");
    s.clear();
    c.tick(0.5, 1, true, s);
    expect(s.order() == "E" && s.got[0].payload.id == a && s.got[0].payload.reason == rd::End::preempted,
           "the game's radio preempts the engineer's line but not the transcript");
    s.clear();
    c.tick(1.2, 1, false, s);
    expect(s.order() == "S" && s.got[0].payload.id == b, "the queued reply starts after the gap, transcript or not");
    s.clear();
    c.tick(0.3 + p.duration_ms / 1000.0 + 0.01, 1, false, s);
    expect(s.order() == "E" && s.got[0].payload.id == t && s.got[0].payload.reason == rd::End::finished &&
               rd::transcript(s.got[0].payload),
           "the transcript ends after its own length: " + s.order());
    expect(c.showing() == 0, "and is gone");

    rl::Channel full;
    uint32_t id = 0;
    for (size_t i = 0; i < rl::QUEUE_LINES; i++)
        full.add("x", transcript("words"), 0.0, id);
    expect(full.add("x", transcript("one more"), 0.0, id) == SWOFTY_RADIO_FULL, "at most 16 transcripts show at once");
    expect(full.add("x", req("a line"), 0.0, id) == SWOFTY_RADIO_OK, "and they take no queue room");

    rl::Channel cut;
    Sink s2;
    uint32_t x = 0, y = 0;
    cut.add("x", transcript("cancel me"), 0.0, x);
    cut.add("x", transcript("lose me"), 0.0, y);
    cut.tick(0.1, 3, false, s2);
    expect(cut.cancel("y", x) == SWOFTY_RADIO_UNKNOWN && cut.cancel("x", x) == SWOFTY_RADIO_OK,
           "only its own addon cancels a transcript");
    s2.clear();
    cut.tick(0.2, 3, false, s2);
    expect(s2.order() == "E" && s2.got[0].payload.reason == rd::End::cancelled, "a cancelled transcript ends");
    s2.clear();
    cut.tick(0.3, 4, false, s2);
    expect(s2.order() == "E" && s2.got[0].payload.id == y && s2.got[0].payload.reason == rd::End::lost,
           "a session change ends a transcript as lost");
}

static void sdk_v2_checks()
{
    swofty::fake::Radio fake;
    fake.install();
    expect(rd::version() == 2 && rd::clips_supported() && rd::transcripts_supported(), "a version 2 core has clips");
    rd::Message m;
    m.text = "Car ahead, Leclerc, 1.4.";
    m.vehicle = 0;
    m.clips = {"voice/x16b680c4.wav", "voice/pause.c.wav", "voice/d.leclerc.m.wav"};
    m.gain = 1.5f;
    expect(rd::post(m).ok() && fake.posted().size() == 1 && fake.posted()[0].clips == m.clips && fake.posted()[0].gain == 1.5f &&
               !fake.posted()[0].transcript,
           "clips and gain reach the table");
    rd::Message said;
    said.text = "Box box, copy.";
    said.vehicle = 0;
    said.role = rd::Role::driver;
    said.transcript = true;
    expect(rd::post(said).ok() && fake.posted().size() == 2 && fake.posted()[1].transcript && fake.posted()[1].clips.empty(),
           "a transcript reaches the table");
    bool flagged = false;
    swofty::events::on<rd::events::Started>().after(
        [&](const rd::events::Started &l, const swofty::events::Context &) { flagged = rd::transcript(l); });
    fake.start(fake.line(0, rd::Role::driver, "Box box, copy.", rd::Category::other, 1500, {}, false, true));
    expect(flagged, "a receiver sees the transcript flag");
    fake.set_version(1);
    expect(!rd::clips_supported() && !rd::transcripts_supported(), "a version 1 core has neither");
    expect(rd::post(said).result == rd::Result::off && fake.posted().size() == 2,
           "a transcript is not posted to a version 1 core, where it would take the channel");
    expect(rd::post(m).ok() && fake.posted().size() == 3 && fake.posted()[2].clips.empty() && fake.posted()[2].gain == 1.0f,
           "clips on a version 1 core post the text only");
}

static void sdk_checks()
{
    swofty::fake::Radio fake;
    expect(!rd::available() && rd::post({}).result == rd::Result::off, "without a core, post answers off");
    fake.install();
    expect(rd::available() && rd::live(), "with the module, available and live");
    rd::Message m;
    m.text = "Box this lap.";
    m.vehicle = 4;
    m.role = rd::Role::engineer;
    m.category = rd::Category::strategy;
    m.audio = "radio/box.wav";
    rd::Posted p = rd::post(m);
    expect(p.ok() && (p.id & rd::ID_BIT) && fake.posted().size() == 1 && fake.posted()[0].audio == "radio/box.wav",
           "a post reaches the table");
    expect(fake.posted()[0].category == rd::Category::strategy && fake.posted()[0].vehicle == 4, "with its category and speaker");
    expect(rd::cancel(p.id) == rd::Result::ok && fake.cancelled().size() == 1, "cancel reaches the table");
    fake.set_result(rd::Result::rate_limited);
    rd::Posted limited = rd::post(m);
    expect(!limited.ok() && limited.id == 0 && limited.result == rd::Result::rate_limited, "a refusal gives no id");
    expect(std::string(rd::name(rd::Result::bad_audio)) == "bad audio" && std::string(rd::name(rd::End::dropped)) == "dropped",
           "names");

    std::vector<std::string> seen;
    swofty::events::on<rd::events::Line>().after(
        [&](const rd::events::Line &l, const swofty::events::Context &) { seen.push_back("line " + std::string(rd::text(l))); });
    swofty::events::on<rd::events::Started>().after([&](const rd::events::Started &l, const swofty::events::Context &) {
        seen.push_back("start " + std::string(rd::addon(l)));
    });
    swofty::events::on<rd::events::Ended>().after([&](const rd::events::Ended &l, const swofty::events::Context &) {
        seen.push_back(std::string("end ") + rd::name(l.reason));
    });
    uint32_t id = fake.line(255, rd::Role::driver, "Contact!", rd::Category::incident, 2000, "game/verstappen", true);
    fake.start(id);
    fake.end(id, rd::End::preempted);
    expect(seen.size() == 3 && seen[0] == "line Contact!" && seen[1] == "start fake.addon" && seen[2] == "end preempted",
           "a receiver sees line, start, end in order");
    rd::events::Line l{};
    std::snprintf(l.driver, sizeof l.driver, "game/verstappen");
    l.vehicle = rd::NO_CAR;
    expect(rd::driver(l) == "game/verstappen" && !rd::vehicle(l), "a driver ref with no live state resolves to no vehicle");
    l.vehicle = 9;
    expect(rd::vehicle(l) == 9u, "a vehicle id resolves to itself");
    fake.set_live(false);
    expect(!rd::live(), "a core without the events is not live");
    fake.set_live(true);
    fake.set_table_present(false);
    expect(!rd::available() && rd::post(m).result == rd::Result::off && rd::live(),
           "a core without the table: post is off, events still live");
}

int main()
{
    text_checks();
    speaker_checks();
    audio_checks();
    wav_checks();
    duration_checks();
    rate_checks();
    order_checks();
    fifo_and_event_checks();
    clip_checks();
    cancel_checks();
    game_radio_checks();
    handed_checks();
    clip_tracker_checks();
    room_checks();
    limits_checks();
    session_checks();
    mix_checks();
    transcript_checks();
    sdk_checks();
    sdk_v2_checks();
    printf("%s\n", fails ? "FAILED" : "all ok");
    return fails ? 1 : 0;
}
