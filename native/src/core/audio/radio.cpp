#include "core/audio/radio_logic.hpp"
#include "core/hooks/core_events.hpp"
#include "core/runtime/runtime.hpp"
#include "core/runtime/settings.hpp"
#include "core/runtime/stage.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdio>
#include <cstring>
#include <map>
#include <set>
#include <string>

// The radio module (core/audio/radio_logic.hpp, docs/reference/std/radio.md): the SwoftyCoreRadio export an addon posts
// lines through, the one-channel queue on the flow tick, the clip player and radio.line, radio.line.start and
// radio.line.end. On with the feature events. It hooks nothing in the game: the game's own radio is read from the speech
// events (runtime::speech_radio_active), so the module works on every build; without the speech events it never sees
// the game's radio busy and only queues and plays addon lines. A clip is a PCM .wav of the posting addon's own folder,
// played through winmm's PlaySound (loaded on first use) beside the game's audio, one at a time, except an engineer
// line, which goes through the game's own engineer when the speech module can take it (runtime::speech_carry). A line of clips, or a
// clip with a gain, is read and mixed into one WAV in memory on the posting thread and played from memory
// (SND_MEMORY); the buffer is held until the clip stops. A transcript line has no audio and stays off the channel.
// The log names the first 20 lines (SWOFTY_RADIO_LOG=all names every one) and every refusal until an addon has had 8
// (then every 25th).

namespace {

namespace rl = swofty_core::radio;
namespace rd = swofty::radio;

constexpr size_t HEAD_BYTES = 65536;
constexpr uint64_t CLIP_FILE_BYTES = 16u << 20;
constexpr uint32_t LOGGED_LINES = 20, LOGGED_REFUSALS = 8, REFUSAL_EVERY = 25;

rl::Channel &channel()
{
    static rl::Channel c;
    return c;
}

std::atomic<uint32_t> logged_lines{0};
std::atomic<bool> first_post{false};
std::mutex refused_lock;
std::map<std::string, uint32_t> refused;
rl::ClipTracker clip;
rl::Wav held;
std::set<uint32_t> carried;

double now() { return double(GetTickCount64()) / 1000.0; }

bool log_all()
{
    static const bool on = [] {
        char v[8] = {};
        DWORD n = GetEnvironmentVariableA("SWOFTY_RADIO_LOG", v, sizeof v);
        return n && n < sizeof v && !_stricmp(v, "all");
    }();
    return on;
}

bool switched_on()
{
    static const bool on = [] {
        char v[8] = {};
        DWORD n = GetEnvironmentVariableA("SWOFTY_RADIO", v, sizeof v);
        return !(n && n < sizeof v && !strcmp(v, "0"));
    }();
    return on;
}

const char *why(int r)
{
    switch (r) {
    case SWOFTY_RADIO_OFF:
        return "off";
    case SWOFTY_RADIO_NO_ADDON:
        return "no addon lists the calling dll";
    case SWOFTY_RADIO_BAD_TEXT:
        return "the text is empty, not UTF-8 or has a control character";
    case SWOFTY_RADIO_TOO_LONG:
        return "the text is over the byte cap";
    case SWOFTY_RADIO_BAD_AUDIO:
        return "the clip is not a PCM .wav inside the addon's folder, or the clips do not fit together";
    case SWOFTY_RADIO_BAD_SPEAKER:
        return "the speaker is not a car or driver, or the role or category is unknown";
    case SWOFTY_RADIO_RATE_LIMITED:
        return "too many lines for the addon in the rate window";
    case SWOFTY_RADIO_FULL:
        return "the queue is full";
    default:
        return "unknown line";
    }
}

int refuse(const std::string &addon, const char *call, int r, const std::string &detail = {})
{
    uint32_t n;
    {
        std::lock_guard<std::mutex> g(refused_lock);
        n = ++refused[addon];
    }
    if (n <= LOGGED_REFUSALS || n % REFUSAL_EVERY == 0 || log_all())
        swofty::log("[radio] %s refused for %s: %s%s%s%s", call, addon.empty() ? "no addon" : addon.c_str(), why(r),
                    detail.empty() ? "" : " (", detail.c_str(), detail.empty() ? "" : ")");
    return r;
}

struct Clip {
    uint32_t ms = 0;
    bool ok = false;
};

Clip read_clip(const std::string &addon, const std::string &rel, std::string &detail)
{
    uint64_t size = 0;
    std::wstring full = runtime::storage_file(addon, rel, &size);
    if (full.empty()) {
        detail = rel + " is not in swofty/addons/" + addon + "/";
        return {};
    }
    HANDLE f = CreateFileW(full.c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, 0, nullptr);
    if (f == INVALID_HANDLE_VALUE) {
        detail = rel + " could not be opened";
        return {};
    }
    std::string head(size_t(std::min<uint64_t>(size, HEAD_BYTES)), '\0');
    DWORD got = 0;
    bool read = head.empty() || (ReadFile(f, head.data(), DWORD(head.size()), &got, nullptr) && got == head.size());
    CloseHandle(f);
    if (!read) {
        detail = rel + " could not be read";
        return {};
    }
    auto ms = rl::wav_duration_ms(reinterpret_cast<const uint8_t *>(head.data()), head.size(), size);
    if (!ms) {
        detail = rel + " is not a PCM .wav with audio in it";
        return {};
    }
    return {*ms, true};
}

std::optional<rl::Pcm> read_pcm(const std::string &addon, const std::string &rel, std::string &detail)
{
    uint64_t size = 0;
    std::wstring full = runtime::storage_file(addon, rel, &size);
    if (full.empty()) {
        detail = rel + " is not in swofty/addons/" + addon + "/";
        return std::nullopt;
    }
    if (size > CLIP_FILE_BYTES) {
        detail = rel + " is over 16 MB";
        return std::nullopt;
    }
    HANDLE f = CreateFileW(full.c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, 0, nullptr);
    if (f == INVALID_HANDLE_VALUE) {
        detail = rel + " could not be opened";
        return std::nullopt;
    }
    std::vector<uint8_t> bytes(static_cast<size_t>(size));
    DWORD got = 0;
    bool read = bytes.empty() || (ReadFile(f, bytes.data(), DWORD(bytes.size()), &got, nullptr) && got == bytes.size());
    CloseHandle(f);
    if (!read) {
        detail = rel + " could not be read";
        return std::nullopt;
    }
    auto pcm = rl::read_pcm16(bytes.data(), bytes.size());
    if (!pcm)
        detail = rel + " is not a 16-bit PCM .wav with audio in it";
    return pcm;
}

// Reads and mixes the line's clips (or its one audio with a gain) into req.wav and req.clip_ms.
int mix_line(const std::string &addon, const std::vector<std::string> &rels, float gain, rl::Request &req, std::string &detail)
{
    std::vector<rl::Pcm> clips;
    clips.reserve(rels.size());
    for (const std::string &rel : rels) {
        auto pcm = read_pcm(addon, rel, detail);
        if (!pcm)
            return SWOFTY_RADIO_BAD_AUDIO;
        clips.push_back(std::move(*pcm));
    }
    auto mixed = rl::mix_clips(clips, gain);
    if (!mixed) {
        detail = "the clips differ in rate or channel count";
        return SWOFTY_RADIO_BAD_AUDIO;
    }
    req.wav = std::move(mixed->wav);
    req.clip_ms = mixed->ms;
    return SWOFTY_RADIO_OK;
}

int rd_post(const SwoftyRadioLine *line, uint32_t *id)
{
    std::string dll;
    std::string addon = settings_addon(__builtin_return_address(0), dll);
    if (id)
        *id = 0;
    if (!runtime::enabled("events", nullptr) || !switched_on())
        return SWOFTY_RADIO_OFF;
    if (!line || line->size < offsetof(SwoftyRadioLine, audio) + sizeof(char *))
        return refuse(addon, "post", SWOFTY_RADIO_BAD_TEXT, "no line, or a struct that is too small");
    if (addon.empty())
        return refuse(addon, "post", SWOFTY_RADIO_NO_ADDON, dll);
    if (int r = channel().rate(addon, now()); r != SWOFTY_RADIO_OK)
        return refuse(addon, "post", r);
    rl::Request req;
    size_t chars = 0;
    if (int r = rl::check_text(line->text, SWOFTY_RADIO_TEXT_BYTES, chars); r != SWOFTY_RADIO_OK)
        return refuse(addon, "post", r);
    req.text = line->text;
    if (int r = rl::check_speaker(line->vehicle, line->driver, line->role, line->category, req.driver); r != SWOFTY_RADIO_OK)
        return refuse(addon, "post", r);
    req.vehicle = line->vehicle;
    req.role = line->role;
    req.category = line->category;
    req.duration_ms = line->duration_ms;
    const bool v2 = line->size >= offsetof(SwoftyRadioLine, flags) + sizeof line->flags;
    const uint32_t clip_count = v2 ? line->clip_count : 0;
    const float gain = v2 ? rl::clamp_gain(line->gain) : 1.0f;
    req.transcript = v2 && (line->flags & SWOFTY_RADIO_TRANSCRIPT);
    if (int r = rl::check_audio_path(line->audio, req.audio); r != SWOFTY_RADIO_OK)
        return refuse(addon, "post", r, line->audio ? line->audio : "");
    if (req.transcript && (!req.audio.empty() || clip_count))
        return refuse(addon, "post", SWOFTY_RADIO_BAD_AUDIO, "a transcript has no audio or clips");
    if (clip_count) {
        if (!req.audio.empty() || !line->clips || clip_count > SWOFTY_RADIO_CLIPS)
            return refuse(addon, "post", SWOFTY_RADIO_BAD_AUDIO,
                          !req.audio.empty() ? "audio and clips are both set" : "more than 24 clips, or no clip list");
        if (int r = channel().room(req.category); r != SWOFTY_RADIO_OK)
            return refuse(addon, "post", r);
        std::vector<std::string> rels(clip_count);
        for (uint32_t i = 0; i < clip_count; i++)
            if (rl::check_audio_path(line->clips[i], rels[i]) != SWOFTY_RADIO_OK || rels[i].empty())
                return refuse(addon, "post", SWOFTY_RADIO_BAD_AUDIO, line->clips[i] ? line->clips[i] : "a null clip");
        std::string detail;
        if (int r = mix_line(addon, rels, gain, req, detail); r != SWOFTY_RADIO_OK)
            return refuse(addon, "post", r, detail);
    } else if (!req.audio.empty() && gain != 1.0f) {
        if (int r = channel().room(req.category); r != SWOFTY_RADIO_OK)
            return refuse(addon, "post", r);
        std::string detail;
        if (int r = mix_line(addon, {req.audio}, gain, req, detail); r != SWOFTY_RADIO_OK)
            return refuse(addon, "post", r, detail);
        req.audio.clear();
    } else if (!req.audio.empty()) {
        if (int r = channel().room(req.category); r != SWOFTY_RADIO_OK)
            return refuse(addon, "post", r);
        std::string detail;
        Clip clip = read_clip(addon, req.audio, detail);
        if (!clip.ok)
            return refuse(addon, "post", SWOFTY_RADIO_BAD_AUDIO, detail);
        req.clip_ms = clip.ms;
    }
    uint32_t made = 0;
    if (int r = channel().add(addon, std::move(req), now(), made); r != SWOFTY_RADIO_OK)
        return refuse(addon, "post", r);
    if (id)
        *id = made;
    if (!first_post.exchange(true))
        swofty::log("[radio] first line posted by %s", addon.c_str());
    return SWOFTY_RADIO_OK;
}

int rd_cancel(uint32_t id)
{
    std::string dll;
    std::string addon = settings_addon(__builtin_return_address(0), dll);
    if (!runtime::enabled("events", nullptr) || !switched_on())
        return SWOFTY_RADIO_OFF;
    int r = channel().cancel(addon, id);
    if (r != SWOFTY_RADIO_OK)
        return refuse(addon, "cancel", r);
    if (logged_lines.load() < LOGGED_LINES || log_all())
        swofty::log("[radio] line %08x cancelled by %s", id, addon.c_str());
    return r;
}

uint32_t rd_pending()
{
    std::string dll;
    std::string addon = settings_addon(__builtin_return_address(0), dll);
    return addon.empty() ? 0 : channel().pending(addon);
}

const SwoftyRadio table = {sizeof(SwoftyRadio), SWOFTY_RADIO_VERSION, rd_post, rd_cancel, rd_pending};

using PlaySoundW_fn = BOOL(WINAPI *)(LPCWSTR, HMODULE, DWORD);

PlaySoundW_fn play_sound()
{
    static PlaySoundW_fn fn = [] {
        HMODULE m = LoadLibraryW(L"winmm.dll");
        return m ? reinterpret_cast<PlaySoundW_fn>(GetProcAddress(m, "PlaySoundW")) : nullptr;
    }();
    return fn;
}

constexpr DWORD SND_ASYNC_FLAG = 0x0001, SND_NODEFAULT_FLAG = 0x0002, SND_MEMORY_FLAG = 0x0004, SND_FILENAME_FLAG = 0x00020000;

// An engineer line with audio goes through the game's own engineer when the speech module can take it (same Wwise
// event, bus, radio click, FutzBox, team radio volume, ducking, queue and subtitle as his lines); anything else, or a
// refusal, plays through PlaySound.
bool carry_clip(const rl::Moment &m)
{
    if (m.payload.role != rd::Role::engineer)
        return false;
    std::optional<rl::Pcm> pcm;
    if (m.wav) {
        pcm = rl::read_pcm16(m.wav->data(), m.wav->size());
    } else {
        std::string detail;
        pcm = read_pcm(m.addon, m.audio, detail);
    }
    if (!pcm ||
        !runtime::speech_carry(m.payload.id, pcm->samples.data(), pcm->samples.size(), pcm->rate, pcm->channels, m.payload.text))
        return false;
    carried.insert(m.payload.id);
    channel().hand(m.payload.id);
    clip.started(m.payload.id);
    return true;
}

void start_clip(const rl::Moment &m)
{
    if (carry_clip(m))
        return;
    if (m.wav) {
        PlaySoundW_fn fn = play_sound();
        if (!fn) {
            swofty::log("[radio] line %08x: clips not played (winmm is not available)", m.payload.id);
            return;
        }
        held = m.wav;
        if (!fn(reinterpret_cast<LPCWSTR>(held->data()), nullptr, SND_MEMORY_FLAG | SND_ASYNC_FLAG | SND_NODEFAULT_FLAG)) {
            swofty::log("[radio] line %08x: PlaySound refused the mixed clip", m.payload.id);
            held.reset();
        } else {
            clip.started(m.payload.id);
        }
        return;
    }
    std::string rel = m.audio;
    std::wstring full = runtime::storage_file(m.addon, rel, nullptr);
    PlaySoundW_fn fn = play_sound();
    if (full.empty() || !fn) {
        swofty::log("[radio] line %08x: clip %s not played (%s)", m.payload.id, rel.c_str(),
                    full.empty() ? "the file is gone" : "winmm is not available");
        return;
    }
    if (!fn(full.c_str(), nullptr, SND_FILENAME_FLAG | SND_ASYNC_FLAG | SND_NODEFAULT_FLAG))
        swofty::log("[radio] line %08x: PlaySound refused %s", m.payload.id, rel.c_str());
    else
        clip.started(m.payload.id);
}

void stop_clip(uint32_t id, rd::End why)
{
    if (!clip.ends(id))
        return;
    if (carried.erase(id)) {
        if (why != rd::End::finished && why != rd::End::dropped)
            runtime::speech_carry_stop(id);
        return;
    }
    if (PlaySoundW_fn fn = play_sound())
        fn(nullptr, nullptr, 0);
    held.reset();
}

bool talks(const rl::Moment &m, bool always)
{
    return always || log_all() || logged_lines.load() <= LOGGED_LINES || m.payload.reason != rd::End::finished;
}

void emit(const rl::Moment &m)
{
    namespace re = swofty::radio::events;
    const re::Line &p = m.payload;
    switch (m.kind) {
    case rl::Moment::Kind::line: {
        uint32_t n = ++logged_lines;
        if (n <= LOGGED_LINES || log_all()) {
            std::string who =
                p.vehicle == rd::NO_CAR ? "driver " + std::string(rd::driver(p)) : "vehicle " + std::to_string(p.vehicle);
            swofty::log("[radio] line %08x posted by %s: %s of %s, %s, %u ms, %s, \"%.40s\"", p.id, m.addon.c_str(),
                        rd::name(p.role), who.c_str(), rd::name(p.category), p.duration_ms,
                        rd::transcript(p) ? "transcript"
                        : m.wav           ? "mixed clip"
                        : p.has_audio     ? "clip"
                                          : "no clip",
                        p.text);
        }
        re::Line out = p;
        swofty_core::hooks::events::radio_line(out);
        break;
    }
    case rl::Moment::Kind::start: {
        if (p.has_audio)
            start_clip(m);
        if (!carried.count(p.id))
            runtime::speech_subtitle(p.id, std::string(p.text, strnlen(p.text, sizeof p.text)), p.duration_ms,
                                     p.role == rd::Role::driver);
        if (talks(m, false))
            swofty::log("[radio] line %08x started%s", p.id, p.has_audio ? " (clip playing)" : "");
        re::Started out;
        static_cast<re::Line &>(out) = p;
        swofty_core::hooks::events::radio_line_start(out);
        break;
    }
    case rl::Moment::Kind::end: {
        runtime::speech_subtitle_end(p.id);
        if (p.has_audio)
            stop_clip(p.id, p.reason);
        if (talks(m, false))
            swofty::log("[radio] line %08x ended after %u ms: %s", p.id, p.played_ms, rd::name(p.reason));
        re::Ended out;
        static_cast<re::Line &>(out) = p;
        swofty_core::hooks::events::radio_line_end(out);
        break;
    }
    }
}

}

bool runtime::radio_live() { return switched_on() && runtime::enabled("events", nullptr); }

void runtime::radio_tick()
{
    if (!radio_live())
        return;
    std::vector<std::pair<uint32_t, bool>> ends;
    runtime::speech_carry_ends(ends);
    for (const auto &[id, finished] : ends)
        channel().handed_end(id, finished ? rd::End::finished : rd::End::dropped);
    channel().tick(now(), runtime::session_serial(), runtime::speech_radio_active(), emit);
}

extern "C" __declspec(dllexport) const SwoftyRadio *SwoftyCoreRadio(void) { return &table; }
