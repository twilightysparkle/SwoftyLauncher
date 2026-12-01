#pragma once
#include <swofty/systems/radio.hpp>

#include "core/runtime/utf8.hpp"
#include "core/runtime/storage_logic.hpp"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <deque>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

// The radio module's logic (std lib radio, swofty/systems/radio.hpp, docs/reference/std/radio.md): what a post may
// carry, the per-addon rate limit, and the one-channel queue that turns posted lines into radio.line,
// radio.line.start and radio.line.end. Pure: radio.cpp feeds it the flow tick and the state of the game's own radio,
// and plays the clips and fires the events it emits.
//
// One channel: a line starts only when nothing else plays. The next line is the posted one of the highest category
// (incident, then strategy, then other), the oldest of those; a playing line is never cut for another addon's line.
// The game's own radio (the player's engineer and replies, from the speech events) wins: nothing starts while it is
// busy, and a line that is playing when it starts is ended as preempted. A line that waits SWOFTY_RADIO_WAIT_MS is
// ended as expired, a full queue gives its place to a line of a higher category (the lowest, newest one ends as
// dropped), a session change ends every line as lost.
//
// Radio v2 (SWOFTY_RADIO_VERSION 2): a line may carry up to SWOFTY_RADIO_CLIPS 16-bit PCM clips of one format, which the
// core joins into one in-memory WAV with a short crossfade and plays as one clip, and a gain of up to 4 applied to the
// samples, soft-limited below full scale (mix_clips). A transcript line (what a driver said, no audio) is shown, never queued: it gets radio.line and
// radio.line.start on the next tick and radio.line.end after its duration, whatever the channel or the game's radio do.

namespace swofty_core::radio {

namespace rd = swofty::radio;

inline constexpr size_t MAX_VEHICLE = 21;
inline constexpr double GAP_SECONDS = 0.4, WAIT_SECONDS = SWOFTY_RADIO_WAIT_MS / 1000.0,
                        RATE_SECONDS = SWOFTY_RADIO_RATE_WINDOW_MS / 1000.0, HAND_SLACK_SECONDS = 30.0;
inline constexpr size_t QUEUE_LINES = SWOFTY_RADIO_QUEUE_LINES;
inline constexpr uint32_t TEXT_MS_BASE = 1200, TEXT_MS_PER_CHAR = 60, TEXT_MS_MAX = 15000;
inline constexpr size_t NPOS = ~size_t(0);

inline bool fires(std::string_view point)
{
    return point == rd::events::Line::point || point == rd::events::Started::point || point == rd::events::Ended::point;
}

using Wav = std::shared_ptr<const std::vector<uint8_t>>;

struct Request {
    std::string text, driver, audio;
    uint8_t vehicle = rd::NO_CAR;
    uint8_t role = 0;
    uint8_t category = 0;
    uint32_t duration_ms = 0;
    uint32_t clip_ms = 0;
    Wav wav;
    bool transcript = false;
};

inline size_t code_points(std::string_view s)
{
    size_t n = 0;
    for (char c : s)
        n += (static_cast<unsigned char>(c) & 0xc0) != 0x80;
    return n;
}

// utf8 text of 1 .. max bytes with no control character: ok, bad_text (empty, invalid, control character) or too_long.
inline int check_text(const char *s, size_t max, size_t &length)
{
    length = 0;
    if (!s)
        return SWOFTY_RADIO_BAD_TEXT;
    size_t n = strnlen(s, max + 4);
    if (!n)
        return SWOFTY_RADIO_BAD_TEXT;
    size_t keep = swofty_core::utf8_prefix(s, n, max);
    if (keep == NPOS)
        return SWOFTY_RADIO_BAD_TEXT;
    if (keep < n)
        return SWOFTY_RADIO_TOO_LONG;
    length = n;
    return SWOFTY_RADIO_OK;
}

inline int check_speaker(uint8_t vehicle, const char *driver, uint8_t role, uint8_t category, std::string &out)
{
    out.clear();
    if (role > SWOFTY_RADIO_DRIVER || category > SWOFTY_RADIO_INCIDENT)
        return SWOFTY_RADIO_BAD_SPEAKER;
    if (vehicle != SWOFTY_RADIO_NO_CAR && vehicle > MAX_VEHICLE)
        return SWOFTY_RADIO_BAD_SPEAKER;
    size_t n = 0;
    if (driver && *driver) {
        n = strnlen(driver, SWOFTY_RADIO_DRIVER_BYTES);
        if (n >= SWOFTY_RADIO_DRIVER_BYTES)
            return SWOFTY_RADIO_BAD_SPEAKER;
        size_t keep = swofty_core::utf8_prefix(driver, n, n);
        if (keep == NPOS || keep < n)
            return SWOFTY_RADIO_BAD_SPEAKER;
        out.assign(driver, n);
    }
    if (vehicle == SWOFTY_RADIO_NO_CAR && out.empty())
        return SWOFTY_RADIO_BAD_SPEAKER;
    return SWOFTY_RADIO_OK;
}

inline bool ends_with_wav(std::string_view p)
{
    if (p.size() < 5)
        return false;
    std::string_view e = p.substr(p.size() - 4);
    return (e[0] == '.') && (e[1] | 0x20) == 'w' && (e[2] | 0x20) == 'a' && (e[3] | 0x20) == 'v';
}

// The clip path as a relative path inside the addon's folder: relative, no drive, no "..", at most AUDIO_BYTES, a .wav.
inline int check_audio_path(const char *path, std::string &rel)
{
    rel.clear();
    if (!path || !*path)
        return SWOFTY_RADIO_OK;
    if (strnlen(path, SWOFTY_RADIO_AUDIO_BYTES + 1) > SWOFTY_RADIO_AUDIO_BYTES)
        return SWOFTY_RADIO_BAD_AUDIO;
    std::string r;
    if (!runtime::storage_logic::inside(path, false, r) || !ends_with_wav(r))
        return SWOFTY_RADIO_BAD_AUDIO;
    size_t keep = swofty_core::utf8_prefix(r.data(), r.size(), r.size());
    if (keep == NPOS || keep < r.size())
        return SWOFTY_RADIO_BAD_AUDIO;
    rel = std::move(r);
    return SWOFTY_RADIO_OK;
}

inline uint32_t le32(const uint8_t *p)
{
    return uint32_t(p[0]) | uint32_t(p[1]) << 8 | uint32_t(p[2]) << 16 | uint32_t(p[3]) << 24;
}
inline uint16_t le16(const uint8_t *p) { return uint16_t(p[0] | p[1] << 8); }

// The length in ms of a PCM RIFF/WAVE file from its first head_n bytes (at least up to the data chunk's header) and its
// whole size; nullopt for anything else: not RIFF/WAVE, no fmt chunk, a format other than PCM (1), no data chunk in the
// head, or no audio in it. The data chunk's size is cut to what the file holds.
inline std::optional<uint32_t> wav_duration_ms(const uint8_t *head, size_t head_n, uint64_t file_size)
{
    if (head_n < 12 || std::memcmp(head, "RIFF", 4) || std::memcmp(head + 8, "WAVE", 4))
        return std::nullopt;
    uint32_t byte_rate = 0;
    bool fmt = false;
    size_t at = 12;
    while (at + 8 <= head_n) {
        uint32_t size = le32(head + at + 4);
        const uint8_t *body = head + at + 8;
        if (!std::memcmp(head + at, "fmt ", 4)) {
            if (size < 16 || at + 8 + 16 > head_n || le16(body) != 1)
                return std::nullopt;
            byte_rate = le32(body + 8);
            fmt = true;
        } else if (!std::memcmp(head + at, "data", 4)) {
            if (!fmt || !byte_rate)
                return std::nullopt;
            uint64_t room = file_size > at + 8 ? file_size - (at + 8) : 0;
            uint64_t bytes = std::min<uint64_t>(size, room);
            uint64_t ms = bytes * 1000 / byte_rate;
            if (!ms)
                return std::nullopt;
            return uint32_t(std::min<uint64_t>(ms, 0xffffffffu));
        }
        uint64_t next = uint64_t(at) + 8 + size + (size & 1);
        if (next > head_n)
            return std::nullopt;
        at = size_t(next);
    }
    return std::nullopt;
}

inline constexpr uint32_t CROSSFADE_MS = 6;

// A gain as the core applies it: 0, anything below it and NaN are 1 (the clip's own level, so a zeroed field plays as
// recorded), anything over SWOFTY_RADIO_GAIN_MAX is SWOFTY_RADIO_GAIN_MAX.
inline float clamp_gain(float g)
{
    if (!(g > 0.0f))
        return 1.0f;
    return g > float(SWOFTY_RADIO_GAIN_MAX) ? float(SWOFTY_RADIO_GAIN_MAX) : g;
}

struct Pcm {
    uint32_t rate = 0;
    uint16_t channels = 0;
    std::vector<int16_t> samples;
    uint64_t frames() const { return channels ? samples.size() / channels : 0; }
};

// The samples of a whole 16-bit PCM RIFF/WAVE file; nullopt for anything else or one with no audio. The data chunk's
// size is cut to what the file holds, so a streamed WAV whose header says 0xffffff00 reads as the bytes it has.
inline std::optional<Pcm> read_pcm16(const uint8_t *b, size_t n)
{
    if (!b || n < 12 || std::memcmp(b, "RIFF", 4) || std::memcmp(b + 8, "WAVE", 4))
        return std::nullopt;
    Pcm pcm;
    size_t at = 12;
    while (at + 8 <= n) {
        uint32_t size = le32(b + at + 4);
        const uint8_t *body = b + at + 8;
        if (!std::memcmp(b + at, "fmt ", 4)) {
            if (size < 16 || at + 8 + 16 > n || le16(body) != 1 || le16(body + 14) != 16)
                return std::nullopt;
            pcm.channels = le16(body + 2);
            pcm.rate = le32(body + 4);
            if (!pcm.channels || pcm.channels > 2 || pcm.rate < 8000 || pcm.rate > 96000)
                return std::nullopt;
        } else if (!std::memcmp(b + at, "data", 4)) {
            if (!pcm.channels)
                return std::nullopt;
            size_t bytes = std::min<uint64_t>(size, n - (at + 8));
            bytes -= bytes % (2u * pcm.channels);
            if (!bytes)
                return std::nullopt;
            pcm.samples.resize(bytes / 2);
            for (size_t i = 0; i < pcm.samples.size(); i++)
                pcm.samples[i] = int16_t(le16(body + 2 * i));
            return pcm;
        }
        uint64_t next = uint64_t(at) + 8 + size + (size & 1);
        if (next > n)
            return std::nullopt;
        at = size_t(next);
    }
    return std::nullopt;
}

inline void put16(std::vector<uint8_t> &out, uint16_t v)
{
    out.push_back(uint8_t(v));
    out.push_back(uint8_t(v >> 8));
}

inline void put32(std::vector<uint8_t> &out, uint32_t v)
{
    put16(out, uint16_t(v));
    put16(out, uint16_t(v >> 16));
}

inline std::vector<uint8_t> wav_bytes(const Pcm &pcm)
{
    uint32_t data = uint32_t(pcm.samples.size() * 2);
    std::vector<uint8_t> out;
    out.reserve(44 + data);
    out.insert(out.end(), {'R', 'I', 'F', 'F'});
    put32(out, 36 + data);
    out.insert(out.end(), {'W', 'A', 'V', 'E', 'f', 'm', 't', ' '});
    put32(out, 16);
    put16(out, 1);
    put16(out, pcm.channels);
    put32(out, pcm.rate);
    put32(out, pcm.rate * pcm.channels * 2);
    put16(out, uint16_t(pcm.channels * 2));
    put16(out, 16);
    out.insert(out.end(), {'d', 'a', 't', 'a'});
    put32(out, data);
    for (int16_t s : pcm.samples)
        put16(out, uint16_t(s));
    return out;
}

struct Mixed {
    Wav wav;
    uint32_t ms = 0;
};

inline constexpr uint32_t LIMIT_LOOKAHEAD_US = 1500;
inline constexpr uint32_t LIMIT_RELEASE_MS = 60;

// Holds the peaks of interleaved samples at ceiling with a look-ahead limiter: the gain each frame needs is taken as the
// least over the next look-ahead frames, released exponentially, then averaged over the look-ahead so it ramps down
// before a peak and is never above what any frame needs. Untouched when nothing is over full scale.
inline void soft_limit(std::vector<float> &x, uint16_t ch, uint32_t rate, float ceiling)
{
    const size_t frames = x.size() / ch;
    bool over = false;
    std::vector<float> need(frames, 1.0f);
    for (size_t f = 0; f < frames; f++)
        for (uint16_t k = 0; k < ch; k++) {
            float a = std::fabs(x[f * ch + k]);
            over = over || a > 32767.0f;
            if (a > ceiling)
                need[f] = std::min(need[f], ceiling / a);
        }
    if (!over)
        return;
    const size_t ahead = std::max<size_t>(1, size_t(uint64_t(rate) * LIMIT_LOOKAHEAD_US / 1000000));
    std::vector<float> least(frames);
    std::deque<size_t> window;
    for (size_t f = frames + ahead; f-- > 0;) {
        if (f < frames) {
            while (!window.empty() && need[window.back()] >= need[f])
                window.pop_back();
            window.push_back(f);
        }
        while (!window.empty() && window.front() > f + ahead)
            window.pop_front();
        if (f < frames)
            least[f] = need[window.front()];
    }
    const float release = std::exp(-1.0f / (float(rate) * float(LIMIT_RELEASE_MS) / 1000.0f));
    float g = 1.0f;
    for (size_t f = 0; f < frames; f++) {
        g = least[f] < g ? least[f] : release * g + (1.0f - release) * least[f];
        least[f] = g;
    }
    double sum = 0.0;
    for (size_t f = 0; f < frames; f++) {
        sum += least[f];
        if (f > ahead)
            sum -= least[f - ahead - 1];
        float smooth = float(sum / double(std::min(f, ahead) + 1));
        for (uint16_t k = 0; k < ch; k++)
            x[f * ch + k] *= smooth;
    }
}

// Joins the clips end to end into one WAV: each clip after the first overlaps the one before by crossfade_ms (or a
// third of the shorter clip, whichever is less) with a linear fade, every sample is multiplied by gain (soft_limit
// keeps a mix that would pass full scale under it), and the result is cut at max_ms. All clips must share the first one's rate and channel count; nullopt otherwise or with no clips.
inline std::optional<Mixed> mix_clips(const std::vector<Pcm> &clips, float gain, uint32_t crossfade_ms = CROSSFADE_MS,
                                      uint32_t max_ms = SWOFTY_RADIO_MAX_MS)
{
    if (clips.empty())
        return std::nullopt;
    const uint32_t rate = clips[0].rate;
    const uint16_t ch = clips[0].channels;
    for (const Pcm &c : clips)
        if (c.rate != rate || c.channels != ch || !c.frames())
            return std::nullopt;
    std::vector<float> acc;
    size_t end = 0;
    for (size_t i = 0; i < clips.size(); i++) {
        const Pcm &c = clips[i];
        uint64_t fade =
            i ? std::min<uint64_t>(uint64_t(rate) * crossfade_ms / 1000, std::min<uint64_t>(c.frames(), end / ch) / 3) : 0;
        size_t start = end - size_t(fade) * ch;
        acc.resize(std::max(acc.size(), start + c.samples.size()), 0.0f);
        for (uint64_t f = 0; f < c.frames(); f++) {
            float in = f < fade ? float(f + 1) / float(fade + 1) : 1.0f;
            size_t at = start + size_t(f) * ch;
            for (uint16_t k = 0; k < ch; k++)
                acc[at + k] = acc[at + k] * (1.0f - in) + in * float(c.samples[size_t(f) * ch + k]);
        }
        end = start + c.samples.size();
    }
    uint64_t max_frames = uint64_t(rate) * max_ms / 1000;
    size_t frames = std::min<uint64_t>(end / ch, max_frames);
    Pcm out;
    out.rate = rate;
    out.channels = ch;
    out.samples.resize(frames * ch);
    acc.resize(out.samples.size());
    const float g = clamp_gain(gain);
    for (float &s : acc)
        s *= g;
    soft_limit(acc, ch, rate, 32767.0f * std::pow(10.0f, float(SWOFTY_RADIO_LIMIT_MILLIDB) / 20000.0f));
    for (size_t i = 0; i < out.samples.size(); i++)
        out.samples[i] = int16_t(std::clamp(std::lround(acc[i]), -32768L, 32767L));
    Mixed m;
    m.ms = uint32_t(uint64_t(frames) * 1000 / rate);
    m.wav = std::make_shared<const std::vector<uint8_t>>(wav_bytes(out));
    return m.ms ? std::optional<Mixed>(std::move(m)) : std::nullopt;
}

inline uint32_t planned_ms(uint32_t asked_ms, uint32_t clip_ms, size_t text_chars)
{
    uint32_t ms = asked_ms ? asked_ms : clip_ms;
    if (!ms)
        ms = uint32_t(std::min<size_t>(TEXT_MS_BASE + TEXT_MS_PER_CHAR * text_chars, TEXT_MS_MAX));
    return std::clamp<uint32_t>(ms, rd::MIN_MS, rd::MAX_MS);
}

class ClipTracker {
public:
    void started(uint32_t id) { id_ = id; }
    bool ends(uint32_t id)
    {
        if (!id_ || id_ != id)
            return false;
        id_ = 0;
        return true;
    }
    uint32_t id() const { return id_; }

private:
    uint32_t id_ = 0;
};

struct Moment {
    enum class Kind : uint8_t { line, start, end } kind;
    rd::events::Line payload;
    std::string audio;
    std::string addon;
    Wav wav;
};

class Channel {
public:
    // Counts the call against the addon's window and says whether it may go on: ok or rate_limited.
    int rate(const std::string &addon, double now)
    {
        std::lock_guard<std::mutex> g(lock_);
        std::deque<double> &calls = calls_[addon];
        while (!calls.empty() && now - calls.front() >= RATE_SECONDS)
            calls.pop_front();
        if (calls.size() >= SWOFTY_RADIO_RATE_LINES)
            return SWOFTY_RADIO_RATE_LIMITED;
        calls.push_back(now);
        return SWOFTY_RADIO_OK;
    }

    // ok when a line of this category would find room now, full when the queue holds QUEUE_LINES and none ranks below it.
    int room(uint8_t category) const
    {
        std::lock_guard<std::mutex> g(lock_);
        return victim(category) || waiting() < QUEUE_LINES ? SWOFTY_RADIO_OK : SWOFTY_RADIO_FULL;
    }

    // Queues a checked request. full when the queue holds QUEUE_LINES and none of them ranks below it, or for a
    // transcript when QUEUE_LINES transcripts are showing.
    int add(const std::string &addon, Request r, double now, uint32_t &id)
    {
        std::lock_guard<std::mutex> g(lock_);
        if (r.transcript) {
            if (shown_.size() >= QUEUE_LINES)
                return SWOFTY_RADIO_FULL;
        } else if (waiting() >= QUEUE_LINES) {
            Entry *v = victim(r.category);
            if (!v)
                return SWOFTY_RADIO_FULL;
            v->dropped = true;
        }
        Entry e;
        e.id = rd::ID_BIT | (++last_ & ~rd::ID_BIT);
        e.order = ++order_;
        e.addon = addon;
        e.chars = code_points(r.text);
        e.duration_ms = planned_ms(r.duration_ms, r.clip_ms, e.chars);
        e.posted_at = now;
        e.request = std::move(r);
        id = e.id;
        (e.request.transcript ? shown_ : queue_).push_back(std::move(e));
        return SWOFTY_RADIO_OK;
    }

    // Marks the addon's own queued or playing line cancelled; its end follows on the next tick.
    int cancel(const std::string &addon, uint32_t id)
    {
        std::lock_guard<std::mutex> g(lock_);
        if (playing_ && playing_->id == id && playing_->addon == addon && !playing_->cancelled) {
            playing_->cancelled = true;
            return SWOFTY_RADIO_OK;
        }
        for (std::vector<Entry> *list : {&queue_, &shown_})
            for (Entry &e : *list)
                if (e.id == id && e.addon == addon && !e.cancelled && !e.dropped) {
                    e.cancelled = true;
                    return SWOFTY_RADIO_OK;
                }
        return SWOFTY_RADIO_UNKNOWN;
    }

    uint32_t pending(const std::string &addon) const
    {
        std::lock_guard<std::mutex> g(lock_);
        uint32_t n = playing_ && playing_->addon == addon && !playing_->cancelled;
        for (const std::vector<Entry> *list : {&queue_, &shown_})
            for (const Entry &e : *list)
                n += e.addon == addon && !e.cancelled && !e.dropped;
        return n;
    }

    size_t showing() const
    {
        std::lock_guard<std::mutex> g(lock_);
        return shown_.size();
    }

    size_t queued() const
    {
        std::lock_guard<std::mutex> g(lock_);
        return queue_.size();
    }

    bool playing() const
    {
        std::lock_guard<std::mutex> g(lock_);
        return playing_.has_value();
    }

    // The playing line went to the game's own engineer (its speech queue plays it): from now its end is the game's,
    // through handed_end, and the game's own radio does not preempt it. HAND_SLACK_SECONDS past its planned end it
    // finishes anyway.
    bool hand(uint32_t id)
    {
        std::lock_guard<std::mutex> g(lock_);
        if (!playing_ || playing_->id != id)
            return false;
        playing_->handed = true;
        return true;
    }

    void handed_end(uint32_t id, rd::End why)
    {
        std::lock_guard<std::mutex> g(lock_);
        if (playing_ && playing_->id == id && playing_->handed && !playing_->handed_end)
            playing_->handed_end = why;
    }

    // Once a frame on the flow thread. serial is the session's serial; game_busy says the game's own radio is on.
    template <class Emit> void tick(double now, uint64_t serial, bool game_busy, Emit &&emit)
    {
        std::vector<Moment> out;
        {
            std::lock_guard<std::mutex> g(lock_);
            step(now, serial, game_busy, out);
        }
        for (const Moment &m : out)
            emit(m);
    }

private:
    struct Entry {
        uint32_t id = 0;
        uint64_t order = 0;
        std::string addon;
        Request request;
        size_t chars = 0;
        uint32_t duration_ms = 0;
        double posted_at = 0, started_at = -1, until = 0;
        bool announced = false, cancelled = false, dropped = false, handed = false;
        std::optional<rd::End> handed_end;
    };

    size_t waiting() const
    {
        size_t n = 0;
        for (const Entry &e : queue_)
            n += !e.cancelled && !e.dropped;
        return n;
    }

    Entry *victim(uint8_t category)
    {
        Entry *v = nullptr;
        for (Entry &e : queue_)
            if (!e.cancelled && !e.dropped &&
                (!v || e.request.category < v->request.category ||
                 (e.request.category == v->request.category && e.order > v->order)))
                v = &e;
        return v && v->request.category < category ? v : nullptr;
    }

    const Entry *victim(uint8_t category) const { return const_cast<Channel *>(this)->victim(category); }

    void step(double now, uint64_t serial, bool game_busy, std::vector<Moment> &out)
    {
        bool changed = serial_set_ && serial != serial_;
        serial_ = serial;
        serial_set_ = true;
        if (changed) {
            end_everything(now, rd::End::lost, out);
            return;
        }
        for (Entry &e : queue_)
            announce(e, out);
        show(now, out);
        if (playing_ && playing_->handed) {
            if (playing_->cancelled)
                finish_playing(now, rd::End::cancelled, out);
            else if (playing_->handed_end)
                finish_playing(now, *playing_->handed_end, out);
            else if (now >= playing_->until + HAND_SLACK_SECONDS)
                finish_playing(now, rd::End::finished, out);
        } else if (playing_ && game_busy)
            finish_playing(now, rd::End::preempted, out);
        else if (playing_ && playing_->cancelled)
            finish_playing(now, rd::End::cancelled, out);
        else if (playing_ && now >= playing_->until)
            finish_playing(now, rd::End::finished, out);
        for (size_t i = 0; i < queue_.size();) {
            Entry &e = queue_[i];
            rd::End why = rd::End::expired;
            bool gone = true;
            if (e.dropped)
                why = rd::End::dropped;
            else if (e.cancelled)
                why = rd::End::cancelled;
            else if (now - e.posted_at >= WAIT_SECONDS)
                why = rd::End::expired;
            else
                gone = false;
            if (!gone) {
                i++;
                continue;
            }
            out.push_back(make(Moment::Kind::end, e, now, why));
            queue_.erase(queue_.begin() + ptrdiff_t(i));
        }
        if (game_busy)
            gap_until_ = now + GAP_SECONDS;
        if (playing_ || game_busy || now < gap_until_ || queue_.empty())
            return;
        size_t best = 0;
        for (size_t i = 1; i < queue_.size(); i++)
            if (queue_[i].request.category > queue_[best].request.category ||
                (queue_[i].request.category == queue_[best].request.category && queue_[i].order < queue_[best].order))
                best = i;
        Entry e = std::move(queue_[best]);
        queue_.erase(queue_.begin() + ptrdiff_t(best));
        e.started_at = now;
        e.until = now + e.duration_ms / 1000.0;
        out.push_back(make(Moment::Kind::start, e, now, rd::End::finished));
        playing_ = std::move(e);
    }

    void show(double now, std::vector<Moment> &out)
    {
        for (size_t i = 0; i < shown_.size();) {
            Entry &e = shown_[i];
            if (e.started_at < 0) {
                announce(e, out);
                e.started_at = now;
                e.until = now + e.duration_ms / 1000.0;
                out.push_back(make(Moment::Kind::start, e, now, rd::End::finished));
            }
            if (e.cancelled || now >= e.until) {
                out.push_back(make(Moment::Kind::end, e, now, e.cancelled ? rd::End::cancelled : rd::End::finished));
                shown_.erase(shown_.begin() + ptrdiff_t(i));
                continue;
            }
            i++;
        }
    }

    void announce(Entry &e, std::vector<Moment> &out)
    {
        if (e.announced)
            return;
        e.announced = true;
        out.push_back(make(Moment::Kind::line, e, e.posted_at, rd::End::finished));
    }

    void finish_playing(double now, rd::End why, std::vector<Moment> &out)
    {
        out.push_back(make(Moment::Kind::end, *playing_, now, why));
        playing_.reset();
        gap_until_ = now + GAP_SECONDS;
    }

    void end_everything(double now, rd::End why, std::vector<Moment> &out)
    {
        for (Entry &e : queue_)
            announce(e, out);
        if (playing_)
            finish_playing(now, why, out);
        for (Entry &e : queue_)
            out.push_back(make(Moment::Kind::end, e, now, why));
        queue_.clear();
        for (Entry &e : shown_) {
            announce(e, out);
            out.push_back(make(Moment::Kind::end, e, now, why));
        }
        shown_.clear();
    }

    static Moment make(Moment::Kind kind, const Entry &e, double now, rd::End why)
    {
        Moment m;
        m.kind = kind;
        m.addon = e.addon;
        m.audio = e.request.audio;
        m.wav = e.request.wav;
        rd::events::Line &p = m.payload;
        p = rd::events::Line{};
        p.size = sizeof p;
        p.payload_version = rd::events::Line::version;
        p.id = e.id;
        p.duration_ms = e.duration_ms;
        double ms = e.started_at >= 0 && kind == Moment::Kind::end ? (now - e.started_at) * 1000.0 : 0;
        p.played_ms = ms > 0 ? uint32_t(ms) : 0;
        p.vehicle = e.request.vehicle;
        p.role = rd::Role(e.request.role);
        p.category = rd::Category(e.request.category);
        p.has_audio = e.request.audio.empty() && !e.request.wav ? 0 : 1;
        p.flags = e.request.transcript ? rd::FLAG_TRANSCRIPT : 0;
        p.reason = kind == Moment::Kind::end ? why : rd::End::finished;
        copy(p.addon, sizeof p.addon, e.addon);
        copy(p.driver, sizeof p.driver, e.request.driver);
        copy(p.text, sizeof p.text, e.request.text);
        return m;
    }

    static void copy(char *to, size_t cap, std::string_view from)
    {
        size_t n = from.size() < cap - 1 ? from.size() : cap - 1;
        std::memcpy(to, from.data(), n);
        std::memset(to + n, 0, cap - n);
    }

    mutable std::mutex lock_;
    std::vector<Entry> queue_, shown_;
    std::optional<Entry> playing_;
    std::map<std::string, std::deque<double>> calls_;
    uint32_t last_ = 0;
    uint64_t order_ = 0, serial_ = 0;
    bool serial_set_ = false;
    double gap_until_ = 0;
};

}
