#include "core/audio/speech_control_logic.hpp"
#include "core/audio/speech_logic.hpp"
#include "core/hooks/core_events.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/build_proof.hpp"
#include "core/runtime/loader/core_sets.hpp"
#include "core/runtime/loader/introspection.hpp"
#include "core/runtime/loader/mixin_gate.hpp"
#include "core/runtime/runtime.hpp"
#include "core/runtime/settings.hpp"

#include <safetyhook.hpp>
#include "core/runtime/stage.hpp"

#include <windows.h>

#include <swofty/game/audio.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>
#include <vector>

// Speech events (core/audio/speech_logic.hpp, docs/reference/std/speech.md): a wrap of Game_SpeechSystem_PostLine at
// priority -100, below the addons' wraps and the characters voice mute, so a line an addon's wrap does not pass on
// fires nothing. The wrap reads the line after the game has posted it and queues it; the flow tick fires speech.line, speech.line.timed and
// speech.line.end. On with the feature events, on a build where the speech line layout is proven;
// SWOFTY_SPEECH_EVENTS=0 turns it off. The log names the first 4 posted lines; SWOFTY_SPEECH_LOG=all names every line
// (speaker, category and stem), to find which stem a talking point or a cutscene plays.
//
// Speech control (core/audio/speech_control_logic.hpp, the SwoftyCoreSpeech export): the same wrap holds back a line an
// addon's mute covers before the game posts it (no Wwise event, so no audio and no radio beep; its subtitle stem is
// cleared for that call, so the caller's subtitle record is empty) and the flow tick retires it by moving its state from
// queued (1) or playing (6) to 8, what the audio engine's end callback writes, so the game's speech update runs its finished
// handlers as if it had played; speech.line.dropped fires for it. say_event and say_stems resolve each part to an item
// of the game's item table and ask the game's speech request interface (the object at [global]+0xb0 that the game's
// engineer and cutscenes request their lines from: vtable +0x90 available, +0x98 request(name, preload, flag) ->
// request id) for a name it does not know, one part at a time; the game queues sound_of_silence for it, and the wrap
// points that line at the part's item before the game posts it (sc::Asks, sc::retarget). A radio line through the game's
// engineer is the same with one part, an engineer radio item, whose file Wwise gets as the radio clip in memory (a hook on
// AK::SoundEngine::PostEvent swaps the external source) under a subtitle stem whose text is the radio line's.

namespace {

namespace game = swofty::game;
static_assert(offsetof(game::SpeechSystem, speakers) == swofty_core::speech::SPEAKERS);
static_assert(offsetof(game::SpeechSystem, speaker_count) == swofty_core::speech::SPEAKER_COUNT);
static_assert(offsetof(game::SpeechSpeaker, name) == swofty_core::speech::SPEAKER_NAME);
static_assert(offsetof(game::SpeechLine, speaker) == swofty_core::speech::LINE_SPEAKER);
static_assert(offsetof(game::SpeechLine, duration_ms) == swofty_core::speech::LINE_DURATION);
static_assert(offsetof(game::SpeechLine, id) == swofty_core::speech::LINE_ID);
static_assert(offsetof(game::SpeechLine, subtitle_stem) == swofty_core::speech::LINE_STEM);
static_assert(offsetof(game::SpeechLine, category) == swofty_core::speech::LINE_CATEGORY);
static_assert(offsetof(game::SpeechLine, state) == swofty_core::speech::LINE_STATE);

namespace bp = runtime::build_proof;
namespace sl = swofty_core::speech;
namespace mem = swofty::mem;

constexpr const char *MIXIN = "swofty_core.dll (speech events)";
constexpr const char *POST_FN = "Game_SpeechSystem_PostLine";
constexpr const char *const BINDINGS[] = {POST_FN};
constexpr uint32_t STEAM_SPEECH_BUILDS = bp::bit(bp::Build::kb) | bp::bit(bp::Build::steam_1_0_145);
// EA 1.0.145: PostLine at RVA a2f520 reads the speaker, duration and category.
// The update reads the line id/state at a369e4/a3675c and the subtitle stem at a38179.
constexpr bp::Proof LAYOUT{"the speech line layout (line +0x80 speaker index, +0x88 duration, +0x8c id, +0x138 subtitle stem, "
                           "+0x140 category, +0x144 state; the speech system's speaker table +0x728 and count +0x7cc)",
                           STEAM_SPEECH_BUILDS | bp::bit(bp::Build::ea_1_0_145)};
constexpr bp::Gate GATE{"[speech] voice line events", &LAYOUT, BINDINGS};
// EA's proof covers observation of stock lines. Leave muting, injected subtitles
// and the game's line request interface on their existing proven builds.
bool speech_changes_supported()
{
    static const bool supported = (STEAM_SPEECH_BUILDS & bp::bit(runtime::running_build())) != 0;
    return supported;
}

constexpr int32_t PRIORITY = -100;

using PostLine = void(void *speech, void *line, uint8_t retrigger);
using VoAvailable = bool(void *iface);
using VoRequest = uint32_t(void *iface, const char *event, uint8_t preload, uint8_t flag);

namespace sc = swofty_core::speech_control;

constexpr bp::Proof CONTROL{"the speech request interface ([global]+0xb0; vtable +0x90 available, +0x98 request by event "
                            "name; +0xa0 -> +0xc30 the speech system) and the speech event table (speech +0x6e8 to "
                            "+0x71c; a record's variants +0x10/+0x18, last index +0x30, backwards +0x38)",
                            bp::bit(bp::Build::kb) | bp::bit(bp::Build::steam_1_0_145)};
constexpr bp::Gate CONTROL_GATE{"[speech] saying the game's own lines", &CONTROL};
constexpr runtime::Sig VO_GLOBAL{"the speech request interface global",
                                 "56 57 48 83 EC 28 48 8B 05 ?? ?? ?? ?? 48 8B B0 B0 00 00 00 48 85 F6 74 ?? 8B B9 20 05 00 00",
                                 0x601db08,
                                 runtime::Sig::riprel,
                                 6,
                                 9,
                                 7};
constexpr uintptr_t VO_IFACE = 0xb0, VO_OWNER = 0xa0, VO_SPEECH = 0xc30, VT_AVAILABLE = 0x90, VT_REQUEST = 0x98;
constexpr uint32_t LOG_DROPPED = 8, LOG_ASKED = 20;

constexpr runtime::Sig AK_POST{"AK::SoundEngine::PostEvent by id",
                               "48 8B C4 48 89 58 08 48 89 68 10 48 89 70 18 4C 89 70 20 41 57 48 83 EC 70 45 33 D2 49 8B F1 "
                               "41 8B E8 4C 8B F2 44 8B F9 44 39 94 24 A8 00 00 00",
                               0x4908830};
constexpr char CARRY_SPEAKER[] = "engineer1";
constexpr uint32_t AK_CODEC_PCM = 1, LOG_CARRIED = 20;

struct AkExternalSource {
    uint32_t cookie, codec;
    const wchar_t *file;
    const void *memory;
    uint32_t memory_size, file_id;
};
static_assert(sizeof(AkExternalSource) == 32);

using AkPostEvent = uint32_t(uint32_t event, uint64_t object, uint32_t flags, void *callback, void *cookie, uint32_t externals,
                             AkExternalSource *sources, uint32_t playing);

PostLine *post_orig = nullptr;
runtime::loader::MixinGate gate;
std::atomic<bool> wanted{false}, armed{false};
sl::Tracker tracker;
std::atomic<uint32_t> posted{0};
sc::Mutes mutes;
sc::Retirer retirer;
std::atomic<uint32_t> dropped_count{0};
std::atomic<uintptr_t> vo_global{0};
std::atomic<bool> vo_tried{false};
std::mutex say_lock;
sc::Asks asks;
std::atomic<uint32_t> asked_count{0}, refused_count{0};
safetyhook::InlineHook h_post;
std::mutex post_hook_lock;
std::atomic<bool> post_hook_failed{false};
std::atomic<uint32_t> carried_count{0};
std::mutex carry_ends_lock;
std::vector<std::pair<uint32_t, bool>> carry_ends;
thread_local const std::vector<uint8_t> *carry_media = nullptr;
char carry_stems[sc::ASK_SLOTS][24];
bool carry_subtitle[sc::ASK_SLOTS];
std::mutex carrier_lock;
uintptr_t carrier_speech = 0;
uint64_t carrier_item = 0;
bool carrier_found = false;

double now() { return double(GetTickCount64()) / 1000.0; }

bool switched_on()
{
    char v[8] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_SPEECH_EVENTS", v, sizeof v);
    return !(n && n < sizeof v && !strcmp(v, "0"));
}

// SWOFTY_SPEECH_LOG=all: log every posted line, not only the first 4. Read once.
bool log_all()
{
    static const bool on = [] {
        char v[8] = {};
        DWORD n = GetEnvironmentVariableA("SWOFTY_SPEECH_LOG", v, sizeof v);
        return n && n < sizeof v && !_stricmp(v, "all");
    }();
    return on;
}

bool rd_str(uintptr_t at, std::string &out, size_t max) { return mem::c_string(at, out, max); }

auto guarded()
{
    return [](uintptr_t at, auto &v) { return mem::read(at, v); };
}

swofty::speech::events::Line line_payload(const sl::Posted &p)
{
    swofty::speech::events::Line l{};
    l.size = sizeof l;
    l.payload_version = swofty::speech::events::Line::version;
    l.id = p.id;
    l.speaker_index = p.speaker_index;
    l.category = p.category;
    l.retrigger = p.retrigger;
    l.reason = swofty::speech::End::finished;
    sl::copy_text(l.speaker, sizeof l.speaker, p.speaker);
    sl::copy_text(l.stem, sizeof l.stem, p.stem);
    return l;
}

uint64_t request_key(void *line)
{
    uint64_t key = 0;
    return mem::read(reinterpret_cast<uintptr_t>(line) - sc::LINE_REQUEST_KEY, key) ? key : 0;
}

bool hold_back(void *speech, void *line, uint8_t retrigger)
{
    sl::Posted p;
    auto rd = [](uintptr_t at, auto &v) { return mem::read(at, v); };
    double t = now();
    if (!sl::capture(reinterpret_cast<uintptr_t>(speech), reinterpret_cast<uintptr_t>(line), retrigger, t, rd, rd_str, p))
        return false;
    if (!mutes.muted(p.speaker, p.category, p.stem, request_key(line)))
        return false;
    *reinterpret_cast<const char **>(reinterpret_cast<uintptr_t>(line) + sl::LINE_STEM) = nullptr;
    sc::Muted m{reinterpret_cast<uintptr_t>(line), p.id, t, line_payload(p), false};
    if (retirer.add(m) && ++dropped_count <= LOG_DROPPED)
        swofty::log("[speech] line %u held back by a mute: speaker %s, category %u, stem %s", p.id,
                    p.speaker.empty() ? "?" : p.speaker.c_str(), unsigned(p.category),
                    p.stem.empty() ? "(none)" : p.stem.c_str());
    return true;
}

uint32_t post_event_hook(uint32_t event, uint64_t object, uint32_t flags, void *callback, void *cookie, uint32_t externals,
                         AkExternalSource *sources, uint32_t playing)
{
    const std::vector<uint8_t> *media = carry_media;
    if (media && externals == 1 && sources) {
        carry_media = nullptr;
        AkExternalSource own = sources[0];
        own.codec = AK_CODEC_PCM;
        own.file = nullptr;
        own.memory = media->data();
        own.memory_size = uint32_t(media->size());
        own.file_id = 0;
        return h_post.call<uint32_t>(event, object, flags, callback, cookie, externals, &own, playing);
    }
    return h_post.call<uint32_t>(event, object, flags, callback, cookie, externals, sources, playing);
}

bool post_hook()
{
    std::lock_guard<std::mutex> g(post_hook_lock);
    if (h_post)
        return true;
    if (post_hook_failed.load())
        return false;
    uintptr_t at = runtime::holds(CONTROL_GATE) ? runtime::find(AK_POST, "speech carry", "speech") : 0;
    if (!at) {
        post_hook_failed = true;
        swofty::log("[speech] radio through the game's engineer is off: AK::SoundEngine::PostEvent was not found");
        return false;
    }
    auto r = safetyhook::InlineHook::create(reinterpret_cast<void *>(at), reinterpret_cast<void *>(&post_event_hook));
    if (!r) {
        post_hook_failed = true;
        swofty::log("[speech] radio through the game's engineer is off: the hook on AK::SoundEngine::PostEvent failed");
        return false;
    }
    h_post = std::move(*r);
    swofty::log("[speech] radio through the game's engineer: AK::SoundEngine::PostEvent hooked at base+0x%llx",
                (unsigned long long)(at - swofty::api->module_base()));
    return true;
}

void track(void *speech, void *line, uint8_t retrigger)
{
    sl::Posted p;
    auto rd = [](uintptr_t at, auto &v) { return mem::read(at, v); };
    if (!sl::capture(reinterpret_cast<uintptr_t>(speech), reinterpret_cast<uintptr_t>(line), retrigger, now(), rd, rd_str, p))
        return;
    uint32_t n = ++posted;
    if (n <= 4 || log_all())
        swofty::log("[speech] line %u posted: speaker %s, category %u, stem %s, request key %016llx", p.id,
                    p.speaker.empty() ? "?" : p.speaker.c_str(), unsigned(p.category), p.stem.empty() ? "(none)" : p.stem.c_str(),
                    (unsigned long long)request_key(line));
    tracker.post(std::move(p));
}

void hold_ours(uintptr_t line, uint32_t id, const char *why)
{
    *reinterpret_cast<const char **>(line + sc::LINE_STEM) = nullptr;
    retirer.add(sc::Muted{line, id, now(), {}, true});
    swofty::log("[speech] line %u held back: %s", id, why);
}

void point(uintptr_t line, const sc::Retarget &r, bool first)
{
    *reinterpret_cast<uint64_t *>(line + sc::LINE_ITEM) = r.item;
    *reinterpret_cast<uintptr_t *>(line + sc::LINE_STEM) = r.stem;
    *reinterpret_cast<uint8_t *>(line + sc::LINE_CATEGORY) = r.category;
    *reinterpret_cast<uintptr_t *>(line + sc::LINE_EMITTER) = r.emitter;
    *reinterpret_cast<uint64_t *>(line + sc::LINE_FILE) = r.file;
    *reinterpret_cast<uint64_t *>(line + sc::LINE_ORDER) = r.order;
    std::memcpy(reinterpret_cast<void *>(r.path_at), r.path.c_str(), r.path.size() + 1);
    if (first && r.category == sc::CATEGORY_RADIO)
        *reinterpret_cast<uint8_t *>(line + sc::LINE_RADIO_OPEN) = 1;
}

void say_line(void *speech, void *line, uint8_t retrigger, const sc::Bound &b, uint32_t id)
{
    uintptr_t l = reinterpret_cast<uintptr_t>(line);
    uint32_t radio = asks.radio(b.slot);
    if (b.cancelled) {
        hold_ours(l, id, "its radio line stopped before the game posted it");
        return;
    }
    sc::Retarget r;
    if (!sc::retarget(guarded(), rd_str, reinterpret_cast<uintptr_t>(speech), l, b.item, r)) {
        hold_ours(l, id, "the core could not point it at the item it asked for");
        return;
    }
    point(l, r, b.part == 0);
    if (!radio) {
        if (retrigger == 0 && (asked_count.load() <= LOG_ASKED || log_all()))
            swofty::log("[speech] line %u is slot %d part %zu: %s (item %llu, category %u)", id, b.slot, b.part, r.path.c_str(),
                        (unsigned long long)r.item, unsigned(r.category));
        post_orig(speech, line, retrigger);
        track(speech, line, retrigger);
        return;
    }
    *reinterpret_cast<const char **>(l + sc::LINE_STEM) = carry_subtitle[b.slot] ? carry_stems[b.slot] : nullptr;
    sc::Asks::Media media = asks.media(b.slot);
    carry_media = media.get();
    post_orig(speech, line, retrigger);
    bool handed = media && !carry_media;
    carry_media = nullptr;
    if (handed || retrigger) {
        uint32_t n = ++carried_count;
        if (n <= LOG_CARRIED || log_all())
            swofty::log("[speech] carrier line %u (radio line %08x, slot %d, %s) posted with retrigger %u: %s", id, radio, b.slot,
                        r.path.c_str(), unsigned(retrigger),
                        handed ? "the radio clip went to Wwise in place of the game's file" : "no Wwise post in this call");
    }
}

void post_entry(void *speech, void *line, uint8_t retrigger)
{
    if (line && asks.any()) {
        uintptr_t l = reinterpret_cast<uintptr_t>(line);
        uint32_t id = 0;
        if (mem::read(l + sl::LINE_ID, id) && id) {
            uint64_t key = request_key(line);
            sc::Bound b = asks.match(l, id, key, now());
            if (b.slot >= 0) {
                say_line(speech, line, retrigger, b, id);
                return;
            }
            if (key == sc::event_key(sc::SILENCE) && asks.abandoned(id)) {
                hold_ours(l, id, "the core had given up on its ask");
                return;
            }
        }
    }
    if (line && mutes.any() && hold_back(speech, line, retrigger))
        return;
    post_orig(speech, line, retrigger);
    if (line)
        track(speech, line, retrigger);
}

sl::Read read_line(uintptr_t line)
{
    sl::Read r;
    r.ok = mem::read(line + sl::LINE_ID, r.id) && mem::read(line + sl::LINE_DURATION, r.duration_ms) &&
           mem::read(line + sl::LINE_STATE, r.state);
    return r;
}

void emit(const sl::Moment &m)
{
    namespace se = swofty::speech::events;
    switch (m.kind) {
    case sl::Kind::line: {
        se::Line p = m.payload;
        swofty_core::hooks::events::speech_line(p);
        break;
    }
    case sl::Kind::timed: {
        se::Timed p;
        static_cast<se::Line &>(p) = m.payload;
        swofty_core::hooks::events::speech_line_timed(p);
        break;
    }
    case sl::Kind::ended: {
        se::Ended p;
        static_cast<se::Line &>(p) = m.payload;
        swofty_core::hooks::events::speech_line_end(p);
        break;
    }
    }
}

std::vector<runtime::CoreMixins> speech_mixins()
{
    std::vector<runtime::CoreMixins> out;
    if (gate.offered() || !runtime::code_ready())
        return out;
    gate.offer();
    if (!runtime::enabled("events", nullptr))
        return out;
    if (!switched_on()) {
        swofty::log("[speech] voice line events off (SWOFTY_SPEECH_EVENTS=0)");
        return out;
    }
    if (!runtime::holds(GATE))
        return out;
    wanted = true;
    out.push_back({MIXIN, {{POST_FN, SWOFTY_MIXIN_WRAP, PRIORITY, (void *)&post_entry, (void **)&post_orig}}});
    return out;
}

void speech_commit()
{
    if (!wanted || !gate.settle())
        return;
    armed = runtime::core_mixins_active(MIXIN);
    swofty::log("[speech] voice line events %s",
                runtime::loader::install_state(armed.load(), "armed: speech.line, speech.line.timed and speech.line.end "
                                                             "fire from Game_SpeechSystem_PostLine"));
}

sc::Retire retire_step(uintptr_t line, uint32_t id)
{
    uint32_t cur = 0, state = 0;
    if (!mem::read(line + sl::LINE_ID, cur) || cur != id || !mem::read(line + sl::LINE_STATE, state))
        return sc::Retire::gone;
    if (state >= sc::STATE_WWISE_ENDED)
        return sc::Retire::done;
    if (!sc::retirable(state))
        return sc::Retire::wait;
    auto *at = reinterpret_cast<volatile LONG *>(line + sl::LINE_STATE);
    if (InterlockedCompareExchange(at, LONG(sc::STATE_WWISE_ENDED), LONG(state)) != LONG(state))
        return sc::Retire::wait;
    static std::atomic<uint32_t> retired{0};
    if (++retired <= LOG_DROPPED || log_all())
        swofty::log("[speech] muted line %u retired: state %u -> 8", id, state);
    return sc::Retire::done;
}

void fire_dropped(const swofty::speech::events::Line &l)
{
    swofty::speech::events::Dropped p;
    static_cast<swofty::speech::events::Line &>(p) = l;
    swofty_core::hooks::events::speech_line_dropped(p);
}

void retire_lost(const sc::Muted &m)
{
    uint32_t state = 0;
    mem::read(m.line + sl::LINE_STATE, state);
    swofty::log("[speech] muted line %u never reached playing (state %u); left to the game", m.id, state);
}

struct Vo {
    void *iface = nullptr;
    uintptr_t vtable = 0, speech = 0;
};

uintptr_t vo_slot()
{
    if (!vo_tried.exchange(true)) {
        if (runtime::holds(CONTROL_GATE))
            vo_global = runtime::find(VO_GLOBAL, "speech control", "speech");
        swofty::log("[speech] saying the game's own lines %s", vo_global.load() ? "is on" : "is off");
    }
    return vo_global.load();
}

bool vo(Vo &out)
{
    uintptr_t slot = vo_slot(), g = 0, iface = 0, vt = 0, owner = 0, speech = 0;
    if (!slot || !mem::read(slot, g) || !g || !mem::read(g + VO_IFACE, iface) || !iface || !mem::read(iface, vt) || !vt)
        return false;
    if (!mem::read(iface + VO_OWNER, owner) || !owner || !mem::read(owner + VO_SPEECH, speech) || !speech)
        return false;
    out = {reinterpret_cast<void *>(iface), vt, speech};
    return true;
}

template <class F> F *slot_fn(const Vo &v, uintptr_t off)
{
    uintptr_t fn = 0;
    return mem::read(v.vtable + off, fn) && fn ? reinterpret_cast<F *>(fn) : nullptr;
}

std::string caller(const void *from)
{
    std::string dll;
    return settings_addon(from, dll);
}

// Asks the game for the due slot's next line (sc::Asks::due): the name no request table holds, so the game queues
// sound_of_silence under the id it hands back. The slot and that id; slot -1 when nothing was asked.
std::pair<int, uint32_t> ask_due()
{
    std::lock_guard<std::mutex> g(say_lock);
    int slot = asks.due();
    if (slot < 0)
        return {-1, 0};
    Vo v;
    if (!vo(v))
        return {-1, 0};
    auto *available = slot_fn<VoAvailable>(v, VT_AVAILABLE);
    auto *request = slot_fn<VoRequest>(v, VT_REQUEST);
    if (!available || !request || !available(v.iface))
        return {-1, 0};
    uint32_t predicted = 0;
    mem::read(v.speech + sc::SPEECH_REQUEST_COUNTER, predicted);
    asks.asking(slot, predicted, now());
    uint32_t got = request(v.iface, sc::ASK_NAME, 0, 0);
    asks.asked(slot, got);
    if (!got) {
        if (++refused_count <= LOG_ASKED || log_all())
            swofty::log("[speech] the game refused the ask for slot %d part %zu; asking again in %.1f s", slot, asks.part(slot),
                        sc::ASK_RETRY_SECONDS);
    } else if (++asked_count <= LOG_ASKED || log_all()) {
        swofty::log("[speech] asked for slot %d part %zu: request %u", slot, asks.part(slot), got);
    }
    return {slot, got};
}

int say_parts(const std::vector<sc::Part> &parts, const std::string &addon, uint32_t *id)
{
    if (id)
        *id = 0;
    Vo v;
    if (!armed.load() || !vo(v))
        return SWOFTY_SPEECH_OFF;
    auto rd = guarded();
    std::vector<uint64_t> items;
    std::vector<std::pair<uintptr_t, int>> said;
    std::string names;
    for (const sc::Part &p : parts) {
        uint64_t item = 0;
        uintptr_t record = 0;
        int variant = -1;
        if (!sc::item_of(rd, v.speech, p, item, record, variant))
            return SWOFTY_SPEECH_UNKNOWN;
        items.push_back(item);
        said.emplace_back(record, variant);
        names += (names.empty() ? "" : " ") + p.event + "#" + std::to_string(variant);
    }
    int slot = asks.begin(std::move(items), 0, {}, now());
    if (slot < 0)
        return SWOFTY_SPEECH_FULL;
    for (const auto &[record, variant] : said)
        *reinterpret_cast<volatile uint64_t *>(record + sc::RECORD_INDEX) = uint64_t(variant);
    auto [asked, got] = ask_due();
    if (id && asked == slot)
        *id = got;
    swofty::log("[speech] %s says %s: slot %d, %s", addon.c_str(), names.c_str(), slot,
                asked == slot ? (got ? "asked" : "refused, asking again") : "waiting for the line before it");
    return SWOFTY_SPEECH_OK;
}

int c_mute(const char *speaker, uint8_t category)
{
    std::string addon = caller(__builtin_return_address(0));
    if (addon.empty())
        return SWOFTY_SPEECH_NO_ADDON;
    if (!armed.load() || !speech_changes_supported())
        return SWOFTY_SPEECH_OFF;
    int r = mutes.add(addon, speaker ? speaker : "", category);
    swofty::log("[speech] %s mutes %s (category %u): %d", addon.c_str(), speaker ? speaker : "", unsigned(category), r);
    return r;
}

int c_unmute(const char *speaker, uint8_t category)
{
    std::string addon = caller(__builtin_return_address(0));
    if (addon.empty())
        return SWOFTY_SPEECH_NO_ADDON;
    int r = mutes.remove(addon, speaker ? speaker : "", category);
    swofty::log("[speech] %s unmutes %s (category %u): %d", addon.c_str(), speaker ? speaker : "", unsigned(category), r);
    return r;
}

int c_mute_event(const char *event)
{
    std::string addon = caller(__builtin_return_address(0));
    if (addon.empty())
        return SWOFTY_SPEECH_NO_ADDON;
    if (!armed.load() || !speech_changes_supported())
        return SWOFTY_SPEECH_OFF;
    int r = mutes.add_event(addon, event ? event : "");
    swofty::log("[speech] %s mutes event %s: %d", addon.c_str(), event ? event : "", r);
    return r;
}

int c_unmute_event(const char *event)
{
    std::string addon = caller(__builtin_return_address(0));
    if (addon.empty())
        return SWOFTY_SPEECH_NO_ADDON;
    int r = mutes.remove_event(addon, event ? event : "");
    swofty::log("[speech] %s unmutes event %s: %d", addon.c_str(), event ? event : "", r);
    return r;
}

int c_say_event(const char *event, const SwoftySpeechValue *values, uint32_t count, uint32_t *id)
{
    std::string addon = caller(__builtin_return_address(0));
    if (id)
        *id = 0;
    if (addon.empty())
        return SWOFTY_SPEECH_NO_ADDON;
    if (!event || !sc::name_ok(event) || count > SWOFTY_SPEECH_VALUES || (count && !values))
        return SWOFTY_SPEECH_BAD;
    std::vector<sc::Part> parts{{event, -1}};
    for (uint32_t i = 0; i < count; i++)
        if (!sc::compose(values[i].kind, values[i].value, parts))
            return SWOFTY_SPEECH_BAD;
    if (parts.size() > SWOFTY_SPEECH_PARTS * 2)
        return SWOFTY_SPEECH_BAD;
    return say_parts(parts, addon, id);
}

int c_say_stems(const char *const *stems, uint32_t count, uint32_t *id)
{
    std::string addon = caller(__builtin_return_address(0));
    if (id)
        *id = 0;
    if (addon.empty())
        return SWOFTY_SPEECH_NO_ADDON;
    if (!stems || !count || count > SWOFTY_SPEECH_PARTS)
        return SWOFTY_SPEECH_BAD;
    for (uint32_t i = 0; i < count; i++) {
        sc::Part p;
        if (!stems[i] || !sc::parse_part(stems[i], p))
            return SWOFTY_SPEECH_BAD;
    }
    Vo v;
    if (!vo(v))
        return SWOFTY_SPEECH_OFF;
    std::vector<sc::Part> parts;
    for (uint32_t i = 0; i < count; i++) {
        sc::Part p;
        if (!sc::resolve(guarded(), rd_str, v.speech, stems[i], p))
            return SWOFTY_SPEECH_UNKNOWN;
        parts.push_back(std::move(p));
    }
    return say_parts(parts, addon, id);
}

int c_has_event(const char *event)
{
    Vo v;
    return event && sc::name_ok(event) && vo(v) && sc::find_event(guarded(), v.speech, sc::event_key(event)) ? 1 : 0;
}

int c_has_stem(const char *stem)
{
    Vo v;
    sc::Part p;
    return stem && vo(v) && sc::resolve(guarded(), rd_str, v.speech, stem, p) ? 1 : 0;
}

constinit const SwoftySpeech control_table{sizeof(SwoftySpeech), SWOFTY_SPEECH_VERSION, c_mute,     c_unmute,     c_say_event,
                                           c_say_stems,          c_has_event,           c_has_stem, c_mute_event, c_unmute_event};

runtime::loader::FunctionSet speech_core_set{runtime::loader::CoreSetId::speech, speech_mixins, speech_commit};

}

bool runtime::speech_live() { return armed.load() || (wanted.load() && !gate.settled()); }

bool runtime::speech_radio_active() { return armed.load() && tracker.radio_active(); }

// The subtitles view model registers a thunk (mov rax,[rcx]; jmp [rax+0x130]) and itself on the speech system's
// subtitle delegates (a vector of {fn, ctx} at speech+0x940+8..+0x10). Its vtable +0x130 shows a subtitle: (vm, id, ms,
// stem, speaker key, character key), the keys being fnv1a-64 of names such as "engineer", "drivers" or "none"; its
// +0x138 (vm, id) hides the subtitle of line id when that line ends. The core shows a std radio line that does not go
// through the game's engineer (a driver line, a transcript, a line without audio) there the same way, under a stem whose
// lng_subtitle_ text is the line's, and hides it when the line ends (SWOFTY_SUBTITLE_SHOW=0 turns that off). With
// SWOFTY_SUBTITLE_SPY=1 the core gives the view model a copy of its vtable whose +0x130 logs each call and passes it on.
namespace subtitles {
constexpr uintptr_t SET = 0x940, SET_BEGIN = 8, SET_END = 0x10, SHOW = 0x130, HIDE = 0x138, VT_BYTES = 0x400;
constexpr size_t MAX_ENTRIES = 32, VT_WORDS = VT_BYTES / 8 + 1, SLOTS = 4;
constexpr uint32_t LOG_CALLS = 60, LOG_SHOWN = 12, ID_BASE = 0x5f000000;
constexpr double EVERY_SECONDS = 2;
constexpr uint8_t THUNK[] = {0x48, 0x8b, 0x01, 0x48, 0x8b, 0x80, 0x30, 0x01, 0x00, 0x00, 0x48, 0xff, 0xe0};
using Show = void (*)(uintptr_t, uint32_t, int32_t, const char *, uint64_t, uint64_t);
using Hide = void (*)(uintptr_t, uint32_t);
alignas(16) constinit uintptr_t vt_copy[VT_WORDS] = {};
constinit std::atomic<Show> original{nullptr};
constinit std::atomic<Hide> hide_fn{nullptr};
constinit std::atomic<uintptr_t> model{0};
constinit std::atomic<uint32_t> calls{0}, shown{0}, next_slot{0};
constinit std::atomic<int> spy_on{-1}, show_on{-1};
constinit double next_look = 0;
std::mutex lock;
uint32_t slot_radio[SLOTS] = {};

uint64_t key(const char *name)
{
    uint64_t h = 0xcbf29ce484222325ull;
    for (const char *c = name; *c; c++)
        h = (h ^ uint8_t(*c >= 'A' && *c <= 'Z' ? *c - 'A' + 'a' : *c)) * 0x100000001b3ull;
    return h;
}

bool env_on(std::atomic<int> &flag, const char *name, bool otherwise)
{
    if (flag.load() < 0) {
        const char *e = std::getenv(name);
        flag = e && e[0] ? e[0] == '1' : otherwise;
    }
    return flag.load() == 1;
}

bool registered(uintptr_t vm)
{
    Vo v;
    uintptr_t begin = 0, end = 0;
    if (!vm || !vo(v) || !mem::read(v.speech + SET + SET_BEGIN, begin) || !mem::read(v.speech + SET + SET_END, end) || !begin ||
        end < begin || (end - begin) / 16 > MAX_ENTRIES)
        return false;
    for (uintptr_t e = begin; e < end; e += 16) {
        uintptr_t ctx = 0;
        if (mem::read(e + 8, ctx) && ctx == vm)
            return true;
    }
    return false;
}

void spy(uintptr_t vm, uint32_t id, int32_t ms, const char *stem, uint64_t speaker, uint64_t character)
{
    if (calls.fetch_add(1) < LOG_CALLS) {
        std::string s;
        rd_str(reinterpret_cast<uintptr_t>(stem), s, 96);
        swofty::log("[speech] subtitle %u for %d ms: stem %s, speaker key %016llx, character key %016llx", id, ms,
                    s.empty() ? "(none)" : s.c_str(), static_cast<unsigned long long>(speaker),
                    static_cast<unsigned long long>(character));
    }
    original.load()(vm, id, ms, stem, speaker, character);
}

void watch()
{
    bool spying = env_on(spy_on, "SWOFTY_SUBTITLE_SPY", false);
    if ((!spying && !env_on(show_on, "SWOFTY_SUBTITLE_SHOW", true)) || now() < next_look)
        return;
    next_look = now() + EVERY_SECONDS;
    Vo v;
    uintptr_t begin = 0, end = 0;
    if (!vo(v) || !mem::read(v.speech + SET + SET_BEGIN, begin) || !mem::read(v.speech + SET + SET_END, end) || !begin ||
        end < begin || (end - begin) / 16 > MAX_ENTRIES) {
        model = 0;
        return;
    }
    const uintptr_t ours = reinterpret_cast<uintptr_t>(&vt_copy[1]);
    for (uintptr_t e = begin; e < end; e += 16) {
        uintptr_t fn = 0, vm = 0, vt = 0, show = 0, hide = 0;
        uint8_t code[sizeof THUNK] = {};
        if (!mem::read(e, fn) || !mem::read(e + 8, vm) || !fn || !vm || !mem::in_image(fn) || !mem::read(fn, code) ||
            std::memcmp(code, THUNK, sizeof THUNK) != 0 || (vm & 7) || !mem::read(vm, vt) || !vt)
            continue;
        if (vt == ours) {
            model = vm;
            return;
        }
        if (!mem::in_image(vt) || !mem::read(vt + SHOW, show) || !mem::in_image(show) || !mem::read(vt + HIDE, hide) ||
            !mem::in_image(hide))
            break;
        Show had = original.load();
        if (had && reinterpret_cast<uintptr_t>(had) != show)
            break;
        original = reinterpret_cast<Show>(show);
        hide_fn = reinterpret_cast<Hide>(hide);
        if (spying) {
            uintptr_t copy[VT_WORDS] = {};
            bool whole = true;
            for (size_t i = 0; i < VT_WORDS && whole; i++)
                whole = mem::read(vt - 8 + i * 8, copy[i]);
            if (whole) {
                copy[1 + SHOW / 8] = reinterpret_cast<uintptr_t>(&spy);
                if (!had)
                    std::memcpy(vt_copy, copy, sizeof copy);
                reinterpret_cast<std::atomic<uintptr_t> *>(vm)->store(ours);
            }
        }
        if (model.exchange(vm) != vm)
            swofty::log("[speech] subtitles view model %p (vtable %p, show %p)%s", reinterpret_cast<void *>(vm),
                        reinterpret_cast<void *>(vt), reinterpret_cast<void *>(show), spying ? ", its calls logged" : "");
        return;
    }
    model = 0;
}
}

bool runtime::speech_subtitle(uint32_t radio, const std::string &text, uint32_t ms, bool driver)
{
    namespace st = subtitles;
    if (!armed.load() || !speech_changes_supported() || !st::env_on(st::show_on, "SWOFTY_SUBTITLE_SHOW", true) || text.empty() ||
        !ms)
        return false;
    uintptr_t vm = st::model.load();
    st::Show show = st::original.load();
    if (!vm || !show || !st::registered(vm))
        return false;
    uint32_t slot = st::next_slot.fetch_add(1) % st::SLOTS;
    char stem[32];
    snprintf(stem, sizeof stem, "swofty_subtitle_%u", slot);
    std::string lng = std::string("lng_subtitle_") + stem;
    if (runtime::lang_batch({runtime::LangOp{false, "*", lng, text.c_str()}}) != 0)
        return false;
    {
        std::lock_guard<std::mutex> g(st::lock);
        st::slot_radio[slot] = radio;
    }
    uint64_t speaker = st::key(driver ? "drivers" : "engineer");
    show(vm, st::ID_BASE + slot, int32_t(ms), stem, speaker, 0);
    if (st::shown.fetch_add(1) < st::LOG_SHOWN || log_all())
        swofty::log("[speech] radio line %08x shown as subtitle %u (%s, %u ms)", radio, st::ID_BASE + slot,
                    driver ? "drivers" : "engineer", ms);
    return true;
}

void runtime::speech_subtitle_end(uint32_t radio)
{
    namespace st = subtitles;
    uintptr_t vm = st::model.load();
    st::Hide hide = st::hide_fn.load();
    if (!vm || !hide || !radio || !st::registered(vm))
        return;
    for (uint32_t slot = 0; slot < st::SLOTS; slot++) {
        bool ours = false;
        {
            std::lock_guard<std::mutex> g(st::lock);
            ours = st::slot_radio[slot] == radio;
            if (ours)
                st::slot_radio[slot] = 0;
        }
        if (ours)
            hide(vm, st::ID_BASE + slot);
    }
}

void runtime::speech_tick()
{
    if (!armed.load())
        return;
    if (speech_changes_supported())
        subtitles::watch();
    tracker.tick(now(), runtime::session_serial(), read_line, emit);
    retirer.tick(now(), retire_step, fire_dropped, retire_lost);
    if (!asks.any())
        return;
    std::vector<sc::AskEnd> ends;
    asks.tick(
        now(),
        [](uintptr_t line, uint32_t &id, uint32_t &state) {
            return mem::read(line + sl::LINE_ID, id) && mem::read(line + sl::LINE_STATE, state);
        },
        ends);
    for (const sc::AskEnd &e : ends) {
        if (e.radio) {
            std::lock_guard<std::mutex> g(carry_ends_lock);
            carry_ends.emplace_back(e.radio, e.finished);
        } else {
            swofty::log("[speech] slot %d said %s", e.slot,
                        e.finished ? "every part" : "not every part: one was refused or lost");
        }
    }
    ask_due();
}

// The engineer radio item a carrier line is pointed at, found once per speech system.
static bool find_carrier(uintptr_t speech, uint64_t &item)
{
    std::lock_guard<std::mutex> g(carrier_lock);
    if (carrier_speech != speech) {
        carrier_speech = speech;
        sc::ItemRows rows([](uintptr_t at, void *to, size_t n) {
            SIZE_T got = 0;
            return ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<const void *>(at), to, n, &got) && got == n;
        });
        carrier_found = sc::find_item(guarded(), rows, rd_str, speech, CARRY_SPEAKER, sc::CATEGORY_RADIO, carrier_item);
        if (carrier_found)
            swofty::log("[speech] radio lines through the game's engineer are carried by item %llu (%s, radio)",
                        (unsigned long long)carrier_item, CARRY_SPEAKER);
        else
            swofty::log("[speech] radio lines through the game's engineer are off: no %s radio item in the speech table",
                        CARRY_SPEAKER);
    }
    item = carrier_item;
    return carrier_found;
}

bool runtime::speech_carry(uint32_t radio, const int16_t *samples, size_t count, uint32_t rate, uint16_t channels,
                           const std::string &text)
{
    if (!armed.load() || !speech_changes_supported() || !post_hook())
        return false;
    auto media = std::make_shared<const std::vector<uint8_t>>(sc::wem_pcm(rate, channels, samples, count));
    Vo v;
    uint64_t item = 0;
    if (media->empty() || !vo(v) || !find_carrier(v.speech, item))
        return false;
    int slot = asks.begin({item}, radio, media, now());
    if (slot < 0)
        return false;
    snprintf(carry_stems[slot], sizeof carry_stems[slot], "swofty_radio_%d", slot);
    std::string key = std::string("lng_subtitle_") + carry_stems[slot];
    carry_subtitle[slot] = runtime::lang_batch({runtime::LangOp{false, "*", key, text.c_str()}}) == 0;
    auto [asked, got] = ask_due();
    if (carried_count.load() < LOG_CARRIED || log_all())
        swofty::log("[speech] radio line %08x goes through the game's engineer: slot %d (%s), %zu bytes of PCM, subtitle %s",
                    radio, slot, asked == slot ? (got ? "asked" : "refused, asking again") : "waiting for the line before it",
                    media->size(), carry_subtitle[slot] ? "on" : "off (no string override)");
    return true;
}

void runtime::speech_carry_stop(uint32_t radio) { asks.stop(radio); }

void runtime::speech_carry_ends(std::vector<std::pair<uint32_t, bool>> &out)
{
    std::lock_guard<std::mutex> g(carry_ends_lock);
    out.insert(out.end(), carry_ends.begin(), carry_ends.end());
    carry_ends.clear();
}

extern "C" __declspec(dllexport) const SwoftySpeech *SwoftyCoreSpeech(void) { return &control_table; }
