#pragma once
#include <swofty/systems/speech.hpp>

#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <memory>
#include <mutex>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

// Speech control (std lib speech, swofty/systems/speech.hpp): the mutes an addon holds on the game's voice lines, the
// lines the core says through the game's own speech system, and the reads that find a speech event in the game's
// event table. Pure: speech.cpp feeds it from the Game_SpeechSystem_PostLine wrap, the SwoftyCoreSpeech table and the
// flow tick.
//
// The game's speech system keeps its events in a hash map at speech+0x6e8 (the Game_SpeechSystem event poster,
// 0x140a34790 on the KB build): +0x6e8 the hash multiplier, +0x6f0 the slot array (8-byte pointers to records whose
// first qword is the key, fnv1a-64 of the lowercased event name), +0x6f8 the end of the slots and the start of their
// probe-distance bytes, +0x708 the slot mask, +0x718 the distance step and +0x71c its shift. A record's variants are
// 16-byte {u64 item, u8 flags} entries from +0x10 to +0x18; +0x30 is the index of the variant the event said last and
// +0x38 a byte that walks the list backwards. The poster walks on from that index (wrapping) to the first variant
// whose flags have 2, failing that 4, failing that 1, and takes a lone variant whatever its flags; an index of -1
// says nothing. A variant's item indexes the speech system's 0x88-byte item table at speech+0x728 (count +0x7cc),
// the table the line's +0x80 index reads its speaker from: item +0x18 is the line's subtitle stem (char *), +0x60 the
// speaker record (+0x18 its name), +0x68 the category, +0x81 set for a clip in the speaker's startup bank.
//
// That table is not what a request asks by. The request call (the owner's vtable +0x118, 0x140a20500 on the KB build)
// only knows the request-level names of three tables at speech +0x550, +0x5a8 and +0x670 (eng_trailing,
// eng_radiocheck, ...); a nested event such as eng_gap_ahd or a number fragment is not one, and a name none of them
// holds is queued as sound_of_silence. The leaf player then refuses a leaf whose line still plays, whose priority is
// under the current one, or whose play counts are used up. So the core asks for a name the game does not know, gets a
// sound_of_silence line with the request's id, and points that line at the item it wants before the game posts it.

namespace swofty_core::speech_control {

namespace sp = swofty::speech;

inline constexpr uintptr_t EVENT_MULT = 0x6e8, EVENT_SLOTS = 0x6f0, EVENT_META = 0x6f8, EVENT_MASK = 0x708, EVENT_STEP = 0x718,
                           EVENT_SHIFT = 0x71c;
inline constexpr uintptr_t RECORD_VARIANTS = 0x10, RECORD_VARIANTS_END = 0x18, RECORD_INDEX = 0x30, RECORD_BACKWARDS = 0x38;
inline constexpr uintptr_t VARIANT_STRIDE = 0x10, VARIANT_FLAGS = 8;
inline constexpr uintptr_t ITEMS = 0x728, ITEM_COUNT = 0x7cc, ITEM_STRIDE = 0x88, ITEM_STEM = 0x18, ITEM_SPEAKER = 0x60,
                           ITEM_CATEGORY = 0x68, ITEM_FILE = 0x70, ITEM_ORDER = 0x78, ITEM_STARTUP = 0x81, SPEAKER_NAME = 0x18;
inline constexpr uint8_t VARIANT_TIERS[] = {2, 4, 1}, VARIANT_SAYABLE = 2 | 4 | 1;
inline constexpr uint32_t MAX_PROBE = 256;
inline constexpr size_t MAX_VARIANTS = 512;
inline constexpr uint32_t STATE_QUEUED = 1, STATE_PLAYING = 6, STATE_WWISE_ENDED = 8;
inline constexpr double RETIRE_SECONDS = 3.0;
inline constexpr size_t MAX_RETIRE = 32;

// The line a request posts lives at +0xe8 of the request object, whose +0xd0 holds the request key; the fields the
// event poster (0x140a34790) fills from the item before it calls PostLine sit at these line offsets: +0x28 the emitter,
// +0x70 and +0x78 the item's +0x70 and +0x78, +0x80 the item, +0xa8 and +0xb0 the capacity and text of the clip path
// buffer ("<speaker>[_startup]/<stem>.wem"), +0x138 the stem, +0x140 the category, +0x148 the car (0 or 1), +0x15e
// the radio-open flag PostLine reads for the click. The emitter is the owner's (speech+8) +0x10e0 + car * 8 for a radio
// line of car 0 or 1, else +0x10c0 + category * 8.
inline constexpr uintptr_t LINE_REQUEST_KEY = 0x18, LINE_EMITTER = 0x28, LINE_FILE = 0x70, LINE_ORDER = 0x78, LINE_ITEM = 0x80,
                           LINE_PATH_CAP = 0xa8, LINE_PATH = 0xb0, LINE_STEM = 0x138, LINE_CATEGORY = 0x140, LINE_CAR = 0x148,
                           LINE_RADIO_OPEN = 0x15e;
inline constexpr uintptr_t SPEECH_OWNER = 8, OWNER_EMITTERS = 0x10c0, OWNER_RADIO_EMITTERS = 0x10e0,
                           SPEECH_REQUEST_COUNTER = 0xb98;
inline constexpr uint8_t CATEGORY_RADIO = 2;
inline constexpr char ASK_NAME[] = "swofty_line";
inline constexpr char SILENCE[] = "sound_of_silence";
inline constexpr size_t PATH_MAX_CAP = 4096, MAX_ITEM_SCAN = 65536;

inline uint64_t event_key(std::string_view name)
{
    uint64_t h = 0xcbf29ce484222325ull;
    for (char c : name) {
        uint8_t b = uint8_t(c);
        if (b >= 'A' && b <= 'Z')
            b = uint8_t(b + 0x20);
        h = (h ^ b) * 0x100000001b3ull;
    }
    return h;
}

inline bool name_ok(std::string_view s)
{
    if (s.empty() || s.size() >= SWOFTY_SPEECH_NAME_BYTES)
        return false;
    for (char c : s) {
        bool ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_';
        if (!ok)
            return false;
    }
    return true;
}

// One request to the game's speech system: an event, and the variant to say (-1: the game picks).
struct Part {
    std::string event;
    int variant = -1;
    bool operator==(const Part &) const = default;
};

// "event#index" names a variant; any other name is an event or a stem, resolved by the caller.
inline bool parse_part(std::string_view s, Part &out)
{
    size_t hash = s.find('#');
    if (hash == std::string_view::npos) {
        if (!name_ok(s))
            return false;
        out = Part{std::string(s), -1};
        return true;
    }
    std::string_view ev = s.substr(0, hash), ix = s.substr(hash + 1);
    if (!name_ok(ev) || ix.empty() || ix.size() > 3)
        return false;
    int v = 0;
    for (char c : ix) {
        if (c < '0' || c > '9')
            return false;
        v = v * 10 + (c - '0');
    }
    out = Part{std::string(ev), v};
    return true;
}

inline std::string two(unsigned n)
{
    char b[8];
    std::snprintf(b, sizeof b, "%02u", n % 100);
    return b;
}

// The fragments the game's engineer says for a value, in its own order and with its own fragment events (from its
// speech events and subtitles: eng_time_s_NN / eng_time_s_0N_nozero for whole seconds, eng_time_t_s_D for ".D
// seconds", eng_time_m_M variant 1 "M minutes" with eng_time_sb_SS "and SS" past a minute, and for a lap time
// eng_time_m_M variant 0, eng_time_s_SS and eng_time_t_D). False for a value the game has no fragments for.
inline bool compose(uint32_t kind, double value, std::vector<Part> &out)
{
    if (!std::isfinite(value) || value < 0)
        return false;
    if (kind == SWOFTY_SPEECH_NUMBER) {
        double r = std::round(value);
        if (std::fabs(r - value) > 1e-6 || r > 59)
            return false;
        unsigned n = unsigned(r);
        out.push_back({n < 10 ? "eng_time_s_" + two(n) + "_nozero" : "eng_time_s_" + two(n), -1});
        return true;
    }
    if (kind != SWOFTY_SPEECH_SECONDS && kind != SWOFTY_SPEECH_LAPTIME)
        return false;
    double tr = std::round(value * 10.0);
    if (tr >= 2400)
        return false;
    unsigned t = unsigned(tr), d = t % 10;
    if (kind == SWOFTY_SPEECH_LAPTIME) {
        if (t < 600)
            return false;
        unsigned m = t / 600, ss = (t % 600) / 10;
        out.push_back({"eng_time_m_" + std::to_string(m), 0});
        out.push_back({"eng_time_s_" + two(ss), -1});
        out.push_back({"eng_time_t_" + std::to_string(d), -1});
        return true;
    }
    if (t < 10) {
        out.push_back({"eng_time_t_s_" + std::to_string(d), -1});
        return true;
    }
    if (t < 600) {
        unsigned i = t / 10;
        out.push_back({i < 10 ? "eng_time_s_" + two(i) + "_nozero" : "eng_time_s_" + two(i), -1});
        out.push_back({"eng_time_t_s_" + std::to_string(d), -1});
        return true;
    }
    unsigned m = t / 600, ss = (t % 600) / 10;
    if (!ss)
        return false;
    out.push_back({"eng_time_m_" + std::to_string(m), 1});
    out.push_back({"eng_time_sb_" + two(ss), -1});
    out.push_back({"eng_time_t_s_" + std::to_string(d), -1});
    return true;
}

// The record of an event in the game's event table, found the way the game's poster probes it; 0 when it is not
// there. rd(address, value&) -> bool is a guarded read.
template <class Rd> uintptr_t find_event(Rd &&rd, uintptr_t speech, uint64_t key)
{
    uint64_t mult = 0, mask = 0;
    uintptr_t slots = 0, meta = 0;
    int32_t step = 0;
    uint8_t shift = 0;
    if (!speech || !rd(speech + EVENT_MULT, mult) || !rd(speech + EVENT_SLOTS, slots) || !rd(speech + EVENT_META, meta) ||
        !rd(speech + EVENT_MASK, mask) || !rd(speech + EVENT_STEP, step) || !rd(speech + EVENT_SHIFT, shift) || !slots || !meta ||
        meta <= slots || shift > 63)
        return 0;
    uint64_t h = key * mult;
    h = (h >> 33) ^ h;
    uint32_t want = uint32_t(step) + ((uint32_t(h) & 0x1f) >> shift);
    uint64_t idx = (h >> 5) & mask;
    uint64_t count = (meta - slots) / 8;
    for (uint32_t probe = 0; probe < MAX_PROBE && idx < count; probe++, idx++, want += uint32_t(step)) {
        uint8_t dist = 0;
        if (!rd(meta + idx, dist) || want > dist)
            return 0;
        if (want != dist)
            continue;
        uintptr_t record = 0;
        uint64_t k = 0;
        if (rd(slots + idx * 8, record) && record && rd(record, k) && k == key)
            return record;
    }
    return 0;
}

struct Variants {
    uintptr_t begin = 0;
    size_t count = 0;
};

template <class Rd> Variants variants(Rd &&rd, uintptr_t record)
{
    uintptr_t b = 0, e = 0;
    if (!record || !rd(record + RECORD_VARIANTS, b) || !rd(record + RECORD_VARIANTS_END, e) || !b || e < b ||
        (e - b) % VARIANT_STRIDE || (e - b) / VARIANT_STRIDE > MAX_VARIANTS)
        return {};
    return {b, size_t((e - b) / VARIANT_STRIDE)};
}

// The variant the game's poster would pick next: from the last-said index (+0x30) one step on (backwards when +0x38
// is set), wrapping, the first whose flags have the first tier any variant has; a lone variant; -1 when none can.
template <class Rd> int next_variant(Rd &&rd, uintptr_t record)
{
    Variants v = variants(rd, record);
    uint64_t last = 0;
    uint8_t backwards = 0;
    if (!v.count || !rd(record + RECORD_INDEX, last) || last == UINT64_MAX)
        return -1;
    if (v.count == 1)
        return 0;
    rd(record + RECORD_BACKWARDS, backwards);
    size_t at = size_t(last % v.count);
    for (uint8_t tier : VARIANT_TIERS)
        for (size_t k = 1; k <= v.count; k++) {
            size_t i = backwards ? (at + v.count * 2 - k) % v.count : (at + k) % v.count;
            uint8_t flags = 0;
            if (rd(v.begin + i * VARIANT_STRIDE + VARIANT_FLAGS, flags) && (flags & tier))
                return int(i);
        }
    return -1;
}

inline bool prefix(std::string_view s, std::string_view p) { return s.size() >= p.size() && s.substr(0, p.size()) == p; }

// The event a stem's own name suggests: the stem less its variant suffix ("eng_gap_ahd_03" -> "eng_gap_ahd",
// "eng_time_laplast_02b" -> "eng_time_laplast"); empty when it has none.
inline std::string_view stem_event(std::string_view stem)
{
    size_t end = stem.size();
    if (end && stem[end - 1] >= 'a' && stem[end - 1] <= 'z')
        end--;
    size_t digits = end;
    while (digits && stem[digits - 1] >= '0' && stem[digits - 1] <= '9')
        digits--;
    if (digits == end || !digits || stem[digits - 1] != '_')
        return {};
    return stem.substr(0, digits - 1);
}

template <class Rd> bool sayable(Rd &&rd, uintptr_t record, int variant)
{
    Variants v = variants(rd, record);
    uint8_t flags = 0;
    return variant >= 0 && size_t(variant) < v.count &&
           (v.count == 1 || (rd(v.begin + size_t(variant) * VARIANT_STRIDE + VARIANT_FLAGS, flags) && (flags & VARIANT_SAYABLE)));
}

// The stem of the speech system's item `item` (a variant's u64), empty when it cannot be read.
template <class Rd, class Str> std::string item_stem(Rd &&rd, Str &&str, uintptr_t speech, uint64_t item)
{
    uintptr_t table = 0, stem = 0;
    uint32_t count = 0;
    std::string out;
    if (rd(speech + ITEMS, table) && table && rd(speech + ITEM_COUNT, count) && item < count &&
        rd(table + uintptr_t(item) * ITEM_STRIDE + ITEM_STEM, stem) && stem)
        str(stem, out, sp::STEM_CHARS - 1);
    return out;
}

inline bool same_name(std::string_view a, std::string_view b)
{
    if (a.size() != b.size())
        return false;
    for (size_t i = 0; i < a.size(); i++) {
        char x = a[i], y = b[i];
        if (x >= 'A' && x <= 'Z')
            x = char(x + 0x20);
        if (y >= 'A' && y <= 'Z')
            y = char(y + 0x20);
        if (x != y)
            return false;
    }
    return true;
}

// What to request for a stem or an "event#index": the event and the variant. A bare stem is an event of that name,
// or a variant (whose item's stem it is) of the event its name suggests. False when the game's table has neither.
// rd(address, value&) and str(address, std::string&, max) are guarded reads.
template <class Rd, class Str> bool resolve(Rd &&rd, Str &&str, uintptr_t speech, std::string_view text, Part &out)
{
    Part p;
    if (!parse_part(text, p))
        return false;
    if (p.variant >= 0) {
        uintptr_t rec = find_event(rd, speech, event_key(p.event));
        if (!rec || !sayable(rd, rec, p.variant))
            return false;
        out = p;
        return true;
    }
    std::string_view candidates[2] = {text, stem_event(text)};
    for (std::string_view c : candidates) {
        if (c.empty())
            continue;
        uintptr_t rec = find_event(rd, speech, event_key(c));
        if (!rec)
            continue;
        Variants v = variants(rd, rec);
        for (size_t i = 0; i < v.count; i++) {
            uint64_t item = 0;
            if (rd(v.begin + i * VARIANT_STRIDE, item) && same_name(item_stem(rd, str, speech, item), text)) {
                out = Part{std::string(c), v.count > 1 ? int(i) : -1};
                return true;
            }
        }
        if (c.data() == text.data() && c.size() == text.size() && v.count) {
            out = Part{std::string(c), -1};
            return true;
        }
    }
    return false;
}

// The item a part says: its variant's, or the variant the game would pick next. record and variant say which, so the
// caller can move the event's last-said index on as the game does.
template <class Rd> bool item_of(Rd &&rd, uintptr_t speech, const Part &p, uint64_t &item, uintptr_t &record, int &variant)
{
    record = find_event(rd, speech, event_key(p.event));
    if (!record)
        return false;
    variant = p.variant >= 0 ? p.variant : next_variant(rd, record);
    if (!sayable(rd, record, variant))
        return false;
    return rd(variants(rd, record).begin + size_t(variant) * VARIANT_STRIDE, item);
}

// The item table read ROWS items at a time: the engineer's first radio item is over 12,000 items in, and asking whether
// each field can be read held the game up for 2.9 seconds. copy(address, void *, bytes) copies all the bytes or answers
// false; a block it refuses is read item by item.
template <class Copy> class ItemRows {
public:
    static constexpr uint64_t ROWS = 512;

    explicit ItemRows(Copy copy) : copy_(std::move(copy)) {}

    const uint8_t *operator()(uintptr_t table, uint64_t item, uint64_t count)
    {
        if (table != table_ || item < first_ || item >= first_ + held_) {
            table_ = table;
            first_ = item;
            held_ = item < count ? (count - item < ROWS ? count - item : ROWS) : 0;
            data_.resize(size_t(ROWS * ITEM_STRIDE));
            uintptr_t at = table + uintptr_t(item) * ITEM_STRIDE;
            if (held_ && !copy_(at, data_.data(), size_t(held_ * ITEM_STRIDE)))
                held_ = copy_(at, data_.data(), size_t(ITEM_STRIDE)) ? 1 : 0;
            if (!held_)
                return nullptr;
        }
        return data_.data() + size_t(item - first_) * ITEM_STRIDE;
    }

private:
    Copy copy_;
    std::vector<uint8_t> data_;
    uintptr_t table_ = 0;
    uint64_t first_ = 0, held_ = 0;
};

// The first item of a speaker and category in the item table (an engineer's radio voice for a carrier line), scanning
// at most MAX_ITEM_SCAN items; false when there is none. rows(table, item, count) is the item's bytes, or null.
template <class Rd, class Rows, class Str>
bool find_item(Rd &&rd, Rows &&rows, Str &&str, uintptr_t speech, std::string_view speaker, uint8_t category, uint64_t &out)
{
    uintptr_t table = 0;
    uint32_t count = 0;
    if (!rd(speech + ITEMS, table) || !table || !rd(speech + ITEM_COUNT, count))
        return false;
    uintptr_t last_record = 0;
    bool last_match = false;
    for (uint64_t i = 0; i < count && i < MAX_ITEM_SCAN; i++) {
        const uint8_t *row = rows(table, i, count);
        if (!row || row[ITEM_CATEGORY] != category)
            continue;
        uintptr_t record = 0, name = 0;
        std::memcpy(&record, row + ITEM_SPEAKER, sizeof record);
        if (!record)
            continue;
        if (record != last_record) {
            std::string n;
            last_record = record;
            last_match = rd(record + SPEAKER_NAME, name) && name && str(name, n, sp::SPEAKER_CHARS - 1) && n == speaker;
        }
        if (last_match) {
            out = i;
            return true;
        }
    }
    return false;
}

// What pointing a posted line at an item writes: the item, its stem, category and emitter, its clip path (written into
// the line's own path buffer, which must hold it) and the item's +0x70 and +0x78.
struct Retarget {
    uint64_t item = 0, file = 0, order = 0;
    uintptr_t stem = 0, emitter = 0, path_at = 0;
    uint8_t category = 0;
    std::string path;
};

template <class Rd, class Str> bool retarget(Rd &&rd, Str &&str, uintptr_t speech, uintptr_t line, uint64_t item, Retarget &out)
{
    uintptr_t table = 0, record = 0, name = 0, owner = 0;
    uint32_t count = 0;
    uint64_t cap = 0;
    uint8_t startup = 0, car = 0;
    if (!rd(speech + ITEMS, table) || !table || !rd(speech + ITEM_COUNT, count) || item >= count)
        return false;
    uintptr_t at = table + uintptr_t(item) * ITEM_STRIDE;
    if (!rd(at + ITEM_STEM, out.stem) || !out.stem || !rd(at + ITEM_SPEAKER, record) || !record ||
        !rd(record + SPEAKER_NAME, name) || !name || !rd(at + ITEM_CATEGORY, out.category) || !rd(at + ITEM_FILE, out.file) ||
        !rd(at + ITEM_ORDER, out.order) || !rd(at + ITEM_STARTUP, startup))
        return false;
    std::string speaker, stem;
    if (!str(name, speaker, sp::SPEAKER_CHARS - 1) || !str(out.stem, stem, sp::STEM_CHARS - 1) || speaker.empty() || stem.empty())
        return false;
    out.path = speaker + (startup ? "_startup" : "") + "/" + stem + ".wem";
    if (!rd(line + LINE_PATH, out.path_at) || !out.path_at || !rd(line + LINE_PATH_CAP, cap) || cap <= out.path.size() ||
        cap > PATH_MAX_CAP || !rd(speech + SPEECH_OWNER, owner) || !owner)
        return false;
    rd(line + LINE_CAR, car);
    uintptr_t slot = out.category == CATEGORY_RADIO && car < 2 ? owner + OWNER_RADIO_EMITTERS + uintptr_t(car) * 8
                     : out.category <= 3                       ? owner + OWNER_EMITTERS + uintptr_t(out.category) * 8
                                                               : 0;
    if (!slot || !rd(slot, out.emitter) || !out.emitter)
        return false;
    out.item = item;
    return true;
}

inline std::string lowered(std::string_view s)
{
    std::string o(s);
    for (char &c : o)
        if (c >= 'A' && c <= 'Z')
            c = char(c + 0x20);
    return o;
}

// The line a speech event said: its request's event key (the request holds the line at +0xe8 and the key at +0xd0,
// so the key sits 0x18 before the line) is the event's, or its stem is the event's name or the name and a variant
// suffix.
// A line's stem lowered and its event name, worked out once for a check against every mute.
struct LineEvent {
    std::string stem;
    std::string_view event;
    uint64_t request_key = 0;

    LineEvent(std::string_view s, uint64_t key) : stem(lowered(s)), event(stem_event(stem)), request_key(key) {}

    bool of(std::string_view name, uint64_t key) const
    {
        return (request_key && request_key == key) || (!stem.empty() && (stem == name || event == name));
    }
};

// The mutes the addons hold. A speaker mute holds a line whose speaker starts with the mute's speaker and whose
// category matches; an event mute holds the lines of that speech event.
class Mutes {
public:
    int add(std::string_view addon, std::string_view speaker, uint8_t category)
    {
        if (!name_ok(speaker) || speaker.size() >= sp::SPEAKER_CHARS)
            return SWOFTY_SPEECH_BAD;
        return put(Mute{std::string(addon), std::string(speaker), category, false, 0});
    }

    int add_event(std::string_view addon, std::string_view event)
    {
        if (!name_ok(event))
            return SWOFTY_SPEECH_BAD;
        std::string name = lowered(event);
        uint64_t key = event_key(name);
        return put(Mute{std::string(addon), std::move(name), 0, true, key});
    }

    int remove(std::string_view addon, std::string_view speaker, uint8_t category)
    {
        return take(Mute{std::string(addon), std::string(speaker), category, false, 0});
    }

    int remove_event(std::string_view addon, std::string_view event)
    {
        return take(Mute{std::string(addon), lowered(event), 0, true, 0});
    }

    bool any() const { return on_.load(std::memory_order_acquire); }

    bool muted(std::string_view speaker, uint8_t category, std::string_view stem = {}, uint64_t request_key = 0) const
    {
        if (!any())
            return false;
        LineEvent line(stem, request_key);
        std::lock_guard<std::mutex> g(lock_);
        for (const Mute &m : mutes_) {
            if (m.event ? line.of(m.name, m.key)
                        : !speaker.empty() && prefix(speaker, m.name) &&
                              (m.category == SWOFTY_SPEECH_ANY_CATEGORY || m.category == category))
                return true;
        }
        return false;
    }

    size_t size() const
    {
        std::lock_guard<std::mutex> g(lock_);
        return mutes_.size();
    }

private:
    struct Mute {
        std::string addon, name;
        uint8_t category;
        bool event;
        uint64_t key = 0;
        bool same(const Mute &o) const
        {
            return addon == o.addon && name == o.name && category == o.category && event == o.event;
        }
    };

    int put(Mute m)
    {
        std::lock_guard<std::mutex> g(lock_);
        size_t held = 0;
        for (const Mute &x : mutes_) {
            if (x.same(m))
                return SWOFTY_SPEECH_OK;
            held += x.addon == m.addon;
        }
        if (held >= SWOFTY_SPEECH_MUTES)
            return SWOFTY_SPEECH_FULL;
        mutes_.push_back(std::move(m));
        on_.store(true, std::memory_order_release);
        return SWOFTY_SPEECH_OK;
    }

    int take(const Mute &m)
    {
        std::lock_guard<std::mutex> g(lock_);
        for (auto it = mutes_.begin(); it != mutes_.end(); ++it)
            if (it->same(m)) {
                mutes_.erase(it);
                on_.store(!mutes_.empty(), std::memory_order_release);
                return SWOFTY_SPEECH_OK;
            }
        return SWOFTY_SPEECH_UNKNOWN;
    }

    mutable std::mutex lock_;
    std::vector<Mute> mutes_;
    std::atomic<bool> on_{false};
};

// The muted lines the game still holds: each is retired on the flow tick by moving its state to the one the audio
// engine's end callback writes (8), so the game's speech update finishes it as if it had played. A line held back
// before its Wwise post stays queued (1); one the game moved on to playing (6) would wait for an end that never comes.
inline bool retirable(uint32_t state) { return state == STATE_QUEUED || state == STATE_PLAYING; }

struct Muted {
    uintptr_t line = 0;
    uint32_t id = 0;
    double at = 0;
    sp::events::Line payload{};
    bool fired = false;
};

enum class Retire : uint8_t { wait, done, gone };

class Retirer {
public:
    // False when the line is already held (the game posts a line again when it resumes it) or too many are.
    bool add(Muted m)
    {
        std::lock_guard<std::mutex> g(lock_);
        for (const Seen &s : seen_)
            if (s.line == m.line && s.id == m.id)
                return false;
        if (fresh_.size() >= MAX_RETIRE)
            return false;
        seen_[next_] = {m.line, m.id};
        next_ = (next_ + 1) % MAX_RETIRE;
        fresh_.push_back(m);
        return true;
    }

    // Once a frame on the flow thread. step(line, id) -> Retire moves one line on; fire(payload) fires
    // speech.line.dropped once per line. A line that does not reach playing within RETIRE_SECONDS is let go.
    template <class Step, class Fire, class Lost> void tick(double now, Step &&step, Fire &&fire, Lost &&lost)
    {
        {
            std::lock_guard<std::mutex> g(lock_);
            for (Muted &m : fresh_)
                lines_.push_back(m);
            fresh_.clear();
        }
        for (size_t i = 0; i < lines_.size();) {
            Muted &m = lines_[i];
            if (!m.fired) {
                m.fired = true;
                fire(m.payload);
            }
            Retire r = step(m.line, m.id);
            if (r == Retire::wait && now - m.at <= RETIRE_SECONDS) {
                i++;
                continue;
            }
            if (r == Retire::wait)
                lost(m);
            lines_.erase(lines_.begin() + ptrdiff_t(i));
        }
    }

    size_t size() const { return lines_.size(); }

private:
    struct Seen {
        uintptr_t line = 0;
        uint32_t id = 0;
    };
    std::mutex lock_;
    std::vector<Muted> fresh_, lines_;
    Seen seen_[MAX_RETIRE] = {};
    size_t next_ = 0;
};

// Wwise PCM media for an external source held in memory: RIFF/WAVE with the 0x18-byte fmt chunk Wwise writes for PCM
// (WAVE_FORMAT_EXTENSIBLE, cbSize 6, samples per block, then the AkChannelConfig serialized as channel count | type 1
// standard << 8 | mask << 12: centre for mono, left and right for stereo) and a data chunk.
inline std::vector<uint8_t> wem_pcm(uint32_t rate, uint16_t channels, const int16_t *samples, size_t count)
{
    std::vector<uint8_t> out;
    if (!rate || (channels != 1 && channels != 2) || !samples || !count || count % channels)
        return out;
    auto u16 = [&](uint32_t v) {
        out.push_back(uint8_t(v));
        out.push_back(uint8_t(v >> 8));
    };
    auto u32 = [&](uint32_t v) {
        u16(v & 0xffff);
        u16(v >> 16);
    };
    auto tag = [&](const char *t) { out.insert(out.end(), t, t + 4); };
    const uint32_t data = uint32_t(count * 2), block = channels * 2u;
    const uint32_t config = channels | (1u << 8) | ((channels == 1 ? 0x4u : 0x3u) << 12);
    out.reserve(44 + data + 8);
    tag("RIFF");
    u32(4 + 8 + 0x18 + 8 + data);
    tag("WAVE");
    tag("fmt ");
    u32(0x18);
    u16(0xfffe);
    u16(channels);
    u32(rate);
    u32(rate * block);
    u16(block);
    u16(16);
    u16(6);
    u16(0);
    u32(config);
    tag("data");
    u32(data);
    const uint8_t *b = reinterpret_cast<const uint8_t *>(samples);
    out.insert(out.end(), b, b + data);
    return out;
}

// The lines the core asks the game's speech system for: the parts of a `say`, and a radio line played through the
// game's engineer (a carrier, whose clip Wwise gets in place of the item's file). Each part asks for ASK_NAME, which the
// game queues as sound_of_silence under the request's id; the PostLine wrap binds the line of that id (or, if the game
// posts it before the request call returns, the line of the id the game was about to hand out, when its request key is
// sound_of_silence's) and points it at the part's item. One line at a time: the game will not play a second
// sound_of_silence line while one plays, so the next part, or the next saying in the order they came, is asked once the
// game has let go of the last line: the speech system refuses a sound_of_silence request while a line of that leaf is
// still on its active list, and an ended line leaves it only after the audio manager moves it from 9 to 10 and the
// next speech update drops it. So the next ask waits for state 10 and ASK_SETTLE_SECONDS more (at once when the line is
// gone or reused), or ASK_RELEASE_SECONDS after the end when 10 never shows. An ask the game has not posted within
// ASK_RETRY_SECONDS is asked again (the game refuses a request while a line of higher priority plays), its ids kept so
// that a late line for it is held back; a part not posted within ASK_GIVE_UP_SECONDS of its first ask fails the rest of
// its saying.
inline constexpr size_t ASK_SLOTS = 8, ASK_PARTS = 16, ABANDONED_IDS = 32;
inline constexpr double ASK_RETRY_SECONDS = 1.5, ASK_GIVE_UP_SECONDS = 20.0, ASK_KEEP_SECONDS = 5.0, ASK_PLAY_SECONDS = 120.0,
                        ASK_SETTLE_SECONDS = 0.1, ASK_RELEASE_SECONDS = 1.0;
inline constexpr uint32_t STATE_FINISHED = 9, STATE_RELEASED = 10;

enum class AskState : uint8_t { free, waiting, asked, posted, playing, ended, failed };

struct AskEnd {
    int slot = -1;
    uint32_t radio = 0;
    bool finished = false;
};

struct Bound {
    int slot = -1;
    uint64_t item = 0;
    size_t part = 0;
    bool cancelled = false;
};

class Asks {
public:
    using Media = std::shared_ptr<const std::vector<uint8_t>>;

    // items: what to say, in order; radio: the radio line a carrier plays (0 for a saying) and media its clip. -1 when
    // every slot is taken or the items are none or too many.
    int begin(std::vector<uint64_t> items, uint32_t radio, Media media, double now)
    {
        if (items.empty() || items.size() > ASK_PARTS)
            return -1;
        std::lock_guard<std::mutex> g(lock_);
        for (size_t i = 0; i < ASK_SLOTS; i++) {
            Slot &s = slots_[i];
            if (s.state != AskState::free)
                continue;
            s = Slot{};
            s.state = AskState::waiting;
            s.items = std::move(items);
            s.radio = radio;
            s.media = std::move(media);
            s.queued = s.part_since = now;
            s.order = ++order_;
            on_.store(true, std::memory_order_release);
            return int(i);
        }
        return -1;
    }

    // The slot to ask for now, -1 when none: the oldest waiting slot, while no other slot's ask or line is out.
    int due() const
    {
        std::lock_guard<std::mutex> g(lock_);
        return due_locked();
    }

    // Right before the request call: predicted is the id the game will hand out next (its request counter).
    void asking(int slot, uint32_t predicted, double now)
    {
        std::lock_guard<std::mutex> g(lock_);
        if (!valid(slot) || slots_[slot].state != AskState::waiting)
            return;
        Slot &s = slots_[slot];
        s.state = AskState::asked;
        s.predicted = predicted;
        s.request = 0;
        s.asked = now;
    }

    // After it: the id the game handed back; 0 when it refused, so the ask is made again after ASK_RETRY_SECONDS.
    void asked(int slot, uint32_t request)
    {
        std::lock_guard<std::mutex> g(lock_);
        if (!valid(slot))
            return;
        Slot &s = slots_[slot];
        if (s.state == AskState::asked && !request)
            s.predicted = 0;
        if (s.state == AskState::asked || ((s.state == AskState::posted || s.state == AskState::playing) && !s.request))
            s.request = request;
    }

    bool any() const { return on_.load(std::memory_order_acquire); }

    // On PostLine: the slot and item of a line the core asked for, binding it on its first post; slot -1 for any other
    // line. key is the line's request key.
    Bound match(uintptr_t line, uint32_t id, uint64_t key, double now)
    {
        std::lock_guard<std::mutex> g(lock_);
        for (size_t i = 0; i < ASK_SLOTS; i++) {
            Slot &s = slots_[i];
            if ((s.state == AskState::posted || s.state == AskState::playing) && s.line == line && s.line_id == id)
                return {int(i), s.items[s.part], s.part, s.cancelled};
        }
        for (size_t i = 0; i < ASK_SLOTS; i++) {
            Slot &s = slots_[i];
            if (s.state != AskState::asked || !id)
                continue;
            if (s.request ? s.request != id : !(s.predicted == id && key == event_key(SILENCE)))
                continue;
            s.state = AskState::posted;
            s.line = line;
            s.line_id = id;
            s.posted = now;
            s.started = -1;
            return {int(i), s.items[s.part], s.part, s.cancelled};
        }
        return {};
    }

    // A line posted for an ask the core gave up on: held back, so a late sound_of_silence line never plays.
    bool abandoned(uint32_t id) const
    {
        std::lock_guard<std::mutex> g(lock_);
        for (uint32_t a : abandoned_)
            if (a && a == id)
                return true;
        return false;
    }

    Media media(int slot) const
    {
        std::lock_guard<std::mutex> g(lock_);
        return valid(slot) ? slots_[slot].media : Media{};
    }

    uint32_t radio(int slot) const
    {
        std::lock_guard<std::mutex> g(lock_);
        return valid(slot) ? slots_[slot].radio : 0;
    }

    // Stops a carrier's radio line: not asked yet, it ends; asked, its line is held back when it comes; posted, the line
    // comes in cancelled and is held back; playing, it runs out (the game ends it). A stopped line is not reported.
    bool stop(uint32_t radio)
    {
        std::lock_guard<std::mutex> g(lock_);
        for (Slot &s : slots_) {
            if (s.state == AskState::free || !s.radio || s.radio != radio || s.cancelled)
                continue;
            s.cancelled = true;
            s.reported = true;
            if (s.state == AskState::waiting || s.state == AskState::asked) {
                abandon(s);
                end(s, AskState::failed, s.asked > s.queued ? s.asked : s.queued);
            }
            return true;
        }
        return false;
    }

    // Once a frame. read(line, id, state) reads a bound line (false when it cannot be read). Fills ends with the slots
    // that ended (finished: every part played) or failed, each once, and frees them ASK_KEEP_SECONDS later.
    template <class Read> void tick(double now, Read &&read, std::vector<AskEnd> &ends)
    {
        std::lock_guard<std::mutex> g(lock_);
        bool live = false;
        for (size_t i = 0; i < ASK_SLOTS; i++) {
            Slot &s = slots_[i];
            switch (s.state) {
            case AskState::free:
                continue;
            case AskState::waiting:
                if (now - s.part_since > ASK_GIVE_UP_SECONDS)
                    end(s, AskState::failed, now);
                break;
            case AskState::asked:
                if (now - s.asked > ASK_RETRY_SECONDS) {
                    abandon(s);
                    s.state = AskState::waiting;
                    if (now - s.part_since > ASK_GIVE_UP_SECONDS)
                        end(s, AskState::failed, now);
                }
                break;
            case AskState::posted:
            case AskState::playing: {
                uint32_t id = 0, state = 0;
                bool ok = read(s.line, id, state) && id == s.line_id;
                if (ok && state == STATE_PLAYING && s.state == AskState::posted) {
                    s.state = AskState::playing;
                    s.started = now;
                } else if (!ok || state >= STATE_WWISE_ENDED) {
                    if (s.ended < 0)
                        s.ended = now;
                    if (s.released < 0 && ok && state >= STATE_RELEASED)
                        s.released = now;
                    if (!ok || (s.released >= 0 && now - s.released >= ASK_SETTLE_SECONDS) ||
                        now - s.ended >= ASK_RELEASE_SECONDS)
                        next_part(s, s.state == AskState::playing || s.started >= 0, now);
                } else if (now - s.posted > ASK_PLAY_SECONDS) {
                    end(s, AskState::failed, now);
                }
                break;
            }
            case AskState::ended:
            case AskState::failed:
                break;
            }
            if ((s.state == AskState::ended || s.state == AskState::failed) && !s.reported) {
                s.reported = true;
                ends.push_back({int(i), s.radio, s.state == AskState::ended});
            }
            if ((s.state == AskState::ended || s.state == AskState::failed) && now - s.done >= ASK_KEEP_SECONDS) {
                s = Slot{};
                continue;
            }
            live = true;
        }
        on_.store(live, std::memory_order_release);
    }

    AskState state(int slot) const
    {
        std::lock_guard<std::mutex> g(lock_);
        return valid(slot) ? slots_[slot].state : AskState::free;
    }

    size_t part(int slot) const
    {
        std::lock_guard<std::mutex> g(lock_);
        return valid(slot) ? slots_[slot].part : 0;
    }

    int slot_of(uint32_t radio) const
    {
        std::lock_guard<std::mutex> g(lock_);
        for (size_t i = 0; i < ASK_SLOTS; i++)
            if (slots_[i].state != AskState::free && radio && slots_[i].radio == radio)
                return int(i);
        return -1;
    }

private:
    struct Slot {
        AskState state = AskState::free;
        std::vector<uint64_t> items;
        size_t part = 0;
        uint32_t radio = 0, request = 0, predicted = 0, line_id = 0;
        uint64_t order = 0;
        uintptr_t line = 0;
        Media media;
        double queued = 0, part_since = 0, asked = 0, posted = -1, started = -1, ended = -1, released = -1, done = 0;
        bool cancelled = false, reported = false, all_played = true;
    };

    static bool valid(int slot) { return slot >= 0 && size_t(slot) < ASK_SLOTS; }

    int due_locked() const
    {
        int best = -1;
        for (size_t i = 0; i < ASK_SLOTS; i++) {
            const Slot &s = slots_[i];
            if (s.state == AskState::asked || s.state == AskState::posted || s.state == AskState::playing)
                return -1;
            if (s.state == AskState::waiting && !s.cancelled && (best < 0 || s.order < slots_[best].order))
                best = int(i);
        }
        return best;
    }

    void abandon(const Slot &s)
    {
        for (uint32_t id : {s.request, s.predicted})
            if (id) {
                abandoned_[next_abandoned_] = id;
                next_abandoned_ = (next_abandoned_ + 1) % ABANDONED_IDS;
            }
    }

    static void end(Slot &s, AskState to, double now)
    {
        s.state = to;
        s.done = now;
    }

    static void next_part(Slot &s, bool played, double now)
    {
        s.all_played = s.all_played && played;
        s.part++;
        s.line = 0;
        s.line_id = s.request = s.predicted = 0;
        s.ended = s.released = -1;
        if (s.part < s.items.size() && !s.cancelled) {
            s.state = AskState::waiting;
            s.part_since = now;
            return;
        }
        end(s, s.all_played && !s.cancelled && s.part >= s.items.size() ? AskState::ended : AskState::failed, now);
    }

    mutable std::mutex lock_;
    Slot slots_[ASK_SLOTS];
    uint32_t abandoned_[ABANDONED_IDS] = {};
    size_t next_abandoned_ = 0;
    uint64_t order_ = 0;
    std::atomic<bool> on_{false};
};

}
