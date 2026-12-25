// Host unit test for speech control (std lib speech): the value composition, the speech event table probe, stem
// resolution, the variant the game picks next, the item search and the pointing of a line at an item against a fake
// speech system, the mutes, the retiring of muted lines and the asks for the core's own lines
// (core/audio/speech_control_logic.hpp), and the SDK calls in swofty/systems/speech.hpp through swofty/fake_speech.hpp.
#include "core/audio/speech_control_logic.hpp"

#include <swofty/fake_speech.hpp>
#include <swofty/systems/speech.hpp>

#include <cstdio>
#include <cstring>
#include <map>
#include <memory>
#include <string>
#include <vector>

namespace sc = swofty_core::speech_control;
namespace sp = swofty::speech;

static int fails;

static void expect(bool ok, const std::string &what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    fails += !ok;
}

static std::string parts(const std::vector<sc::Part> &ps)
{
    std::string o;
    for (const sc::Part &p : ps) {
        if (!o.empty())
            o += " ";
        o += p.event;
        if (p.variant >= 0)
            o += "#" + std::to_string(p.variant);
    }
    return o;
}

static std::string composed(uint32_t kind, double v)
{
    std::vector<sc::Part> ps;
    return sc::compose(kind, v, ps) ? parts(ps) : "refused";
}

struct Memory {
    std::map<uintptr_t, uint8_t> bytes;

    template <class T> void put(uintptr_t at, T v)
    {
        uint8_t b[sizeof(T)];
        std::memcpy(b, &v, sizeof v);
        for (size_t i = 0; i < sizeof v; i++)
            bytes[at + i] = b[i];
    }

    template <class T> bool get(uintptr_t at, T &v) const
    {
        uint8_t b[sizeof(T)];
        for (size_t i = 0; i < sizeof(T); i++) {
            auto it = bytes.find(at + i);
            if (it == bytes.end())
                return false;
            b[i] = it->second;
        }
        std::memcpy(&v, b, sizeof v);
        return true;
    }
};

constexpr uintptr_t SPEECH = 0x10000, SLOTS = 0x20000, META = SLOTS + 16 * 8, RECORDS = 0x30000, VARIANTS = 0x40000,
                    ITEMS = 0x50000, STRINGS = 0x60000;
static uint32_t items = 0;
static uintptr_t strings = STRINGS;
constexpr uint64_t SLOT_COUNT = 16;

static uint64_t home(uint64_t key)
{
    uint64_t h = key * 3;
    h = (h >> 33) ^ h;
    return (h >> 5) & (SLOT_COUNT - 1);
}

// A table of SLOT_COUNT slots with step 1 and shift 5, so a key at probe distance k from its home slot has meta k+1.
static void table(Memory &m)
{
    m.put<uint64_t>(SPEECH + sc::EVENT_MULT, 3);
    m.put<uint64_t>(SPEECH + sc::EVENT_SLOTS, SLOTS);
    m.put<uint64_t>(SPEECH + sc::EVENT_META, META);
    m.put<uint64_t>(SPEECH + sc::EVENT_MASK, SLOT_COUNT - 1);
    m.put<int32_t>(SPEECH + sc::EVENT_STEP, 1);
    m.put<uint8_t>(SPEECH + sc::EVENT_SHIFT, 5);
    items = 0;
    strings = STRINGS;
    m.put<uint64_t>(SPEECH + sc::ITEMS, ITEMS);
    m.put<uint32_t>(SPEECH + sc::ITEM_COUNT, 0);
    for (uint64_t i = 0; i < SLOT_COUNT + 8; i++) {
        m.put<uint64_t>(SLOTS + i * 8, 0);
        m.put<uint8_t>(META + i, 0);
    }
}

static void event(Memory &m, int n, std::string_view name, std::vector<std::string> stems, uint8_t flags = 2)
{
    uint64_t key = sc::event_key(name), idx = home(key);
    uint8_t dist = 1;
    while (true) {
        uint8_t used = 0;
        m.get(META + idx, used);
        if (!used)
            break;
        idx++;
        dist++;
    }
    uintptr_t rec = RECORDS + uintptr_t(n) * 0x100, var = VARIANTS + uintptr_t(n) * 0x1000;
    m.put<uint64_t>(SLOTS + idx * 8, rec);
    m.put<uint8_t>(META + idx, dist);
    m.put<uint64_t>(rec, key);
    m.put<uint64_t>(rec + sc::RECORD_VARIANTS, var);
    m.put<uint64_t>(rec + sc::RECORD_VARIANTS_END, var + stems.size() * sc::VARIANT_STRIDE);
    m.put<uint64_t>(rec + sc::RECORD_INDEX, 0);
    m.put<uint8_t>(rec + sc::RECORD_BACKWARDS, 0);
    for (size_t i = 0; i < stems.size(); i++) {
        uint32_t item = items++;
        for (size_t k = 0; k <= stems[i].size(); k++)
            m.put<char>(strings + k, k < stems[i].size() ? stems[i][k] : '\0');
        m.put<uint64_t>(ITEMS + item * sc::ITEM_STRIDE + sc::ITEM_STEM, strings);
        strings += 0x80;
        m.put<uint32_t>(SPEECH + sc::ITEM_COUNT, items);
        m.put<uint64_t>(var + i * sc::VARIANT_STRIDE, item);
        m.put<uint8_t>(var + i * sc::VARIANT_STRIDE + sc::VARIANT_FLAGS, flags);
    }
}

static void test_compose()
{
    expect(composed(SWOFTY_SPEECH_SECONDS, 1.4) == "eng_time_s_01_nozero eng_time_t_s_4", "1.4 s: one point four seconds");
    expect(composed(SWOFTY_SPEECH_SECONDS, 0.3) == "eng_time_t_s_3", "0.3 s: point three seconds");
    expect(composed(SWOFTY_SPEECH_SECONDS, 10.04) == "eng_time_s_10 eng_time_t_s_0", "10.04 s rounds to 10.0");
    expect(composed(SWOFTY_SPEECH_SECONDS, 59.96) == "refused", "59.96 s rounds to a whole minute, which has no fragments");
    expect(composed(SWOFTY_SPEECH_SECONDS, 70.3) == "eng_time_m_1#1 eng_time_sb_10 eng_time_t_s_3",
           "70.3 s: a minute and ten point three seconds");
    expect(composed(SWOFTY_SPEECH_SECONDS, 239.9) == "eng_time_m_3#1 eng_time_sb_59 eng_time_t_s_9", "239.9 s");
    expect(composed(SWOFTY_SPEECH_SECONDS, 60.5) == "refused", "60.5 s has no fragments");
    expect(composed(SWOFTY_SPEECH_SECONDS, 240) == "refused", "240 s is past the fragments");
    expect(composed(SWOFTY_SPEECH_SECONDS, -1) == "refused", "a negative time");
    expect(composed(SWOFTY_SPEECH_SECONDS, 0.0 / 0.0) == "refused", "NaN");
    expect(composed(SWOFTY_SPEECH_LAPTIME, 83.4) == "eng_time_m_1#0 eng_time_s_23 eng_time_t_4", "lap 1:23.4");
    expect(composed(SWOFTY_SPEECH_LAPTIME, 120.0) == "eng_time_m_2#0 eng_time_s_00 eng_time_t_0", "lap 2:00.0");
    expect(composed(SWOFTY_SPEECH_LAPTIME, 59.9) == "refused", "a lap under a minute");
    expect(composed(SWOFTY_SPEECH_NUMBER, 7) == "eng_time_s_07_nozero", "number 7");
    expect(composed(SWOFTY_SPEECH_NUMBER, 12) == "eng_time_s_12", "number 12");
    expect(composed(SWOFTY_SPEECH_NUMBER, 60) == "refused", "number 60");
    expect(composed(SWOFTY_SPEECH_NUMBER, 1.5) == "refused", "a number with a fraction");
    expect(composed(9, 1) == "refused", "an unknown kind");
}

static void test_names()
{
    expect(sc::event_key("FileName") == 0x503e2ac46be8d2a8ull, "event_key is the game's fnv1a-64 of the lowercased name");
    sc::Part p;
    expect(sc::parse_part("eng_gap_ahd#2", p) && p == sc::Part{"eng_gap_ahd", 2}, "event#index");
    expect(sc::parse_part("RedFlag_Deploy", p) && p == sc::Part{"RedFlag_Deploy", -1}, "a bare name");
    expect(!sc::parse_part("", p) && !sc::parse_part("a b", p) && !sc::parse_part("x#", p) && !sc::parse_part("x#a", p) &&
               !sc::parse_part("x#1234", p) && !sc::parse_part(std::string(96, 'a'), p),
           "malformed names are refused");
    expect(sc::stem_event("eng_gap_ahd_03") == "eng_gap_ahd", "stem_event strips _03");
    expect(sc::stem_event("eng_time_laplast_02b") == "eng_time_laplast", "stem_event strips _02b");
    expect(sc::stem_event("eng_time_s_12") == "eng_time_s", "stem_event strips a number");
    expect(sc::stem_event("radio").empty() && sc::stem_event("_01").empty(), "no suffix, no event");
}

static void test_table()
{
    Memory m;
    table(m);
    event(m, 0, "eng_gap_ahd", {"eng_gap_ahd_01", "eng_gap_ahd_02", "eng_gap_ahd_03"});
    event(m, 1, "eng_time_s_12", {"eng_time_s_12"});
    event(m, 2, "eng_time_m_1", {"eng_time_m_1_01", "eng_time_m_1_02"});
    event(m, 3, "vc_pos01", {"eng_vc_pos1_01", "eng_vc_pos1_02"});
    event(m, 4, "eng_quiet", {"eng_quiet_01", "eng_quiet_02"}, 0);
    auto rd = [&](uintptr_t at, auto &v) { return m.get(at, v); };
    auto str = [&](uintptr_t at, std::string &out, size_t max) {
        out.clear();
        for (size_t k = 0; k < max; k++) {
            char c = 0;
            if (!m.get(at + k, c))
                return false;
            if (!c)
                return true;
            out += c;
        }
        return true;
    };
    expect(sc::find_event(rd, SPEECH, sc::event_key("eng_gap_ahd")) == RECORDS, "find_event finds an event");
    expect(sc::find_event(rd, SPEECH, sc::event_key("ENG_TIME_S_12")) == RECORDS + 0x100, "names are case-blind");
    expect(!sc::find_event(rd, SPEECH, sc::event_key("eng_nope")), "a missing event");
    expect(!sc::find_event(rd, 0x99000, sc::event_key("eng_gap_ahd")), "an unreadable speech system");
    expect(sc::variants(rd, RECORDS).count == 3, "variants counts the entries");
    expect(sc::item_stem(rd, str, SPEECH, 2) == "eng_gap_ahd_03" && sc::item_stem(rd, str, SPEECH, 99).empty(),
           "a variant's item names its stem");
    sc::Part p;
    expect(sc::resolve(rd, str, SPEECH, "eng_gap_ahd_03", p) && p == sc::Part{"eng_gap_ahd", 2}, "a stem picks its variant");
    expect(sc::resolve(rd, str, SPEECH, "eng_time_s_12", p) && p == sc::Part{"eng_time_s_12", -1}, "a single-variant fragment");
    expect(sc::resolve(rd, str, SPEECH, "eng_time_m_1_02", p) && p == sc::Part{"eng_time_m_1", 1}, "eng_time_m_1_02");
    expect(sc::resolve(rd, str, SPEECH, "eng_gap_ahd", p) && p == sc::Part{"eng_gap_ahd", -1},
           "an event name lets the game pick");
    expect(sc::resolve(rd, str, SPEECH, "vc_pos01#1", p) && p == sc::Part{"vc_pos01", 1}, "event#index");
    expect(!sc::resolve(rd, str, SPEECH, "eng_vc_pos1_02", p), "a stem its name does not lead to needs event#index");
    expect(!sc::resolve(rd, str, SPEECH, "vc_pos01#2", p), "an index past the variants");
    expect(!sc::resolve(rd, str, SPEECH, "eng_quiet#0", p), "a variant the game cannot say");
    expect(!sc::resolve(rd, str, SPEECH, "eng_gap_ahd_09", p), "a stem the event does not hold");
}

static void test_mutes()
{
    sc::Mutes mutes;
    expect(!mutes.any() && !mutes.muted("engineer1", 2), "no mutes");
    expect(mutes.add("a", "engineer", sp::CATEGORY_RADIO) == SWOFTY_SPEECH_OK, "mute engineer radio");
    expect(mutes.add("a", "engineer", sp::CATEGORY_RADIO) == SWOFTY_SPEECH_OK && mutes.size() == 1, "the same mute twice");
    expect(mutes.muted("engineer1", 2) && !mutes.muted("engineer1", 1) && !mutes.muted("drivers", 2), "prefix and category");
    expect(mutes.add("a", "", 2) == SWOFTY_SPEECH_BAD && mutes.add("a", "eng ineer", 2) == SWOFTY_SPEECH_BAD,
           "a malformed speaker");
    expect(mutes.add("b", "drivers", SWOFTY_SPEECH_ANY_CATEGORY) == SWOFTY_SPEECH_OK && mutes.muted("drivers", 0),
           "any category");
    static_assert(SWOFTY_SPEECH_MUTES == 32);
    for (int i = 0; i < 20; i++)
        expect(mutes.add("a", "s" + std::to_string(i), 2) == SWOFTY_SPEECH_OK, "speaker mutes under the cap");
    for (int i = 0; i < 11; i++)
        expect(mutes.add_event("a", "eng_event" + std::to_string(i)) == SWOFTY_SPEECH_OK, "event mutes under the cap");
    expect(mutes.add("a", "s0", 2) == SWOFTY_SPEECH_OK, "a held mute again at the cap");
    expect(mutes.add("a", "s99", 2) == SWOFTY_SPEECH_FULL && mutes.add_event("a", "eng_more") == SWOFTY_SPEECH_FULL &&
               mutes.add("c", "s99", 2) == SWOFTY_SPEECH_OK,
           "32 mutes an addon, speaker and event together");
    expect(mutes.muted("team1", 2, "eng_event10_02") && !mutes.muted("team1", 2, "eng_event11_02"), "the last event mute holds");
    expect(mutes.remove_event("a", "ENG_EVENT3") == SWOFTY_SPEECH_OK && mutes.add_event("a", "eng_more") == SWOFTY_SPEECH_OK,
           "an unmute frees a place");
    expect(mutes.remove("b", "engineer", 2) == SWOFTY_SPEECH_UNKNOWN, "another addon's mute is not lifted");
    expect(mutes.remove("a", "engineer", 2) == SWOFTY_SPEECH_OK && !mutes.muted("engineer1", 2), "unmute");

    sc::Mutes ev;
    expect(ev.add_event("a", "Eng_RadioCheck") == SWOFTY_SPEECH_OK && ev.any(), "mute an event");
    expect(ev.muted("engineer1", 2, "eng_radiocheck_04") && ev.muted("drivers", 0, "eng_radiocheck"),
           "its variants, whatever the speaker");
    expect(!ev.muted("engineer1", 2, "eng_radiocheckx_01") && !ev.muted("engineer1", 2, "eng_gap_ahd_01"),
           "other events are not held");
    expect(ev.muted("engineer1", 2, "", sc::event_key("eng_radiocheck")), "the request's event key");
    expect(!ev.muted("engineer1", 2) && ev.add_event("a", "bad name") == SWOFTY_SPEECH_BAD, "no stem, a bad name");
    expect(ev.remove("a", "eng_radiocheck", 0) == SWOFTY_SPEECH_UNKNOWN, "a speaker unmute does not lift an event mute");
    expect(ev.remove_event("a", "ENG_RADIOCHECK") == SWOFTY_SPEECH_OK && !ev.any(), "unmute the event");
}

static void test_retire()
{
    expect(sc::retirable(sc::STATE_QUEUED) && sc::retirable(sc::STATE_PLAYING),
           "retire: a line held back before its Wwise post (queued) and one playing");
    expect(!sc::retirable(0) && !sc::retirable(sc::STATE_WWISE_ENDED) && !sc::retirable(9), "not a fresh or ended line");
    sc::Retirer r;
    sc::Muted m{0x5000, 42, 1.0, {}, false};
    expect(r.add(m) && !r.add(m), "a reposted line is held once");
    int fired = 0, steps = 0, lost = 0;
    auto fire = [&](const sp::events::Line &) { fired++; };
    auto lose = [&](const sc::Muted &) { lost++; };
    r.tick(1.0, [&](uintptr_t, uint32_t) { return ++steps < 2 ? sc::Retire::wait : sc::Retire::done; }, fire, lose);
    expect(fired == 1 && r.size() == 1, "dropped fires at once, the line waits for playing");
    r.tick(1.1, [&](uintptr_t, uint32_t) { return ++steps < 2 ? sc::Retire::wait : sc::Retire::done; }, fire, lose);
    expect(fired == 1 && r.size() == 0 && !lost, "then it is retired");
    r.add(sc::Muted{0x6000, 43, 1.0, {}, false});
    r.tick(1.0 + sc::RETIRE_SECONDS + 1, [](uintptr_t, uint32_t) { return sc::Retire::wait; }, fire, lose);
    expect(lost == 1 && r.size() == 0, "a line that never plays is let go");
}

static void test_sdk()
{
    swofty::fake::Speech fake;
    expect(sp::say("eng_gap_ahd").result == sp::Result::off && !sp::control_available(), "no table: off");
    fake.install();
    fake.known("eng_gap_ahd");
    fake.known("eng_time_s_12");
    expect(sp::control_available(), "the fake has the table");
    sp::Said s = sp::say("eng_gap_ahd", {sp::seconds(1.4)});
    expect(s.result == sp::Result::ok && s.id == 1 && fake.said().back() == "eng_gap_ahd 1:1.4", "say an event with a value");
    expect(sp::say("eng_nope").result == sp::Result::unknown, "an unknown event");
    expect(
        sp::say(sp::Event{"eng_gap_ahd", {sp::number(1), sp::number(2), sp::number(3), sp::number(4), sp::number(5)}}).result ==
            sp::Result::bad,
        "too many values");
    s = sp::say(sp::Stems{{"eng_gap_ahd", "eng_time_s_12"}});
    expect(s.result == sp::Result::ok && fake.said().back() == "eng_gap_ahd eng_time_s_12", "say stems");
    expect(sp::say(sp::Stems{}).result == sp::Result::bad, "no stems");
    expect(sp::has_event("eng_gap_ahd") && !sp::has_stem("eng_gap_ahd_09"), "has_event, has_stem");
    expect(sp::mute("engineer", sp::CATEGORY_RADIO) == sp::Result::ok && fake.muted().size() == 1, "mute");
    expect(sp::unmute("engineer", sp::CATEGORY_RADIO) == sp::Result::ok && sp::unmute("engineer") == sp::Result::unknown,
           "unmute");
    expect(sp::mute_event("eng_radiocheck") == sp::Result::ok && fake.muted_events().count("eng_radiocheck") &&
               sp::unmute_event("eng_radiocheck") == sp::Result::ok && sp::unmute_event("eng_radiocheck") == sp::Result::unknown,
           "mute_event, unmute_event");
    std::vector<std::string> dropped;
    swofty::events::on<sp::events::Dropped>().after(
        [&](const sp::events::Dropped &l, const swofty::events::Context &) { dropped.push_back(std::string(sp::stem(l))); });
    fake.dropped(3, "engineer1", "eng_radiocheck_02");
    expect(dropped.size() == 1 && dropped[0] == "eng_radiocheck_02", "speech.line.dropped reaches a handler");
    fake.set_table_present(false);
    expect(sp::mute("engineer") == sp::Result::off && sp::say("eng_gap_ahd").result == sp::Result::off,
           "a core without the table answers off");
}

static void test_wem()
{
    std::vector<int16_t> mono{1, -2, 3, -4};
    std::vector<uint8_t> w = sc::wem_pcm(48000, 1, mono.data(), mono.size());
    auto u16 = [&](size_t at) { return uint32_t(w[at] | w[at + 1] << 8); };
    auto u32 = [&](size_t at) { return u16(at) | u16(at + 2) << 16; };
    expect(w.size() == 12 + 8 + 0x18 + 8 + 8 && !memcmp(w.data(), "RIFF", 4) && u32(4) == w.size() - 8 &&
               !memcmp(w.data() + 8, "WAVE", 4),
           "a RIFF/WAVE the size of its chunks");
    expect(!memcmp(w.data() + 12, "fmt ", 4) && u32(16) == 0x18 && u16(20) == 0xfffe && u16(22) == 1 && u32(24) == 48000 &&
               u32(28) == 96000 && u16(32) == 2 && u16(34) == 16 && u16(36) == 6 && u32(40) == 0x4101,
           "Wwise's PCM fmt: extensible, cbSize 6, mono centre channel config");
    expect(!memcmp(w.data() + 44, "data", 4) && u32(48) == 8 && int16_t(u16(52)) == 1 && int16_t(u16(58)) == -4, "the samples");
    std::vector<int16_t> stereo{1, 2, 3, 4};
    std::vector<uint8_t> s2 = sc::wem_pcm(22050, 2, stereo.data(), stereo.size());
    expect(s2.size() > 44 && (s2[40] | s2[41] << 8) == 0x3102, "stereo: left and right");
    expect(sc::wem_pcm(48000, 2, mono.data(), 3).empty() && sc::wem_pcm(48000, 3, mono.data(), 3).empty() &&
               sc::wem_pcm(0, 1, mono.data(), 4).empty(),
           "odd sample counts, 3 channels and no rate are refused");
}

static uintptr_t text(Memory &m, std::string_view t)
{
    uintptr_t at = strings;
    for (size_t k = 0; k <= t.size(); k++)
        m.put<char>(at + k, k < t.size() ? t[k] : '\0');
    strings += 0x80;
    return at;
}

static void item_fields(Memory &m, uint32_t item, uintptr_t speaker, uint8_t category, uint8_t startup)
{
    uintptr_t at = ITEMS + item * sc::ITEM_STRIDE;
    m.put<uint64_t>(at + sc::ITEM_SPEAKER, speaker);
    m.put<uint8_t>(at + sc::ITEM_CATEGORY, category);
    m.put<uint64_t>(at + sc::ITEM_FILE, 0x1000 + item);
    m.put<uint64_t>(at + sc::ITEM_ORDER, 0x2000 + item);
    m.put<uint8_t>(at + sc::ITEM_STARTUP, startup);
}

// A table as long as the game's, filled in only where the search looks.
static void test_item_rows()
{
    constexpr uint64_t COUNT = 12100, WANTED = 12077, HOLE = 600;
    constexpr uintptr_t TABLE = 0x1000000, OTHER = 0x70000, ENG = 0x70100;
    std::vector<uint8_t> bytes(size_t(COUNT * sc::ITEM_STRIDE));
    auto item = [&](uint64_t i, uintptr_t speaker, uint8_t category) {
        std::memcpy(&bytes[size_t(i) * sc::ITEM_STRIDE + sc::ITEM_SPEAKER], &speaker, sizeof speaker);
        bytes[size_t(i) * sc::ITEM_STRIDE + sc::ITEM_CATEGORY] = category;
    };
    for (uint64_t i = 0; i < COUNT; i++)
        item(i, OTHER, 2);
    item(HOLE, ENG, 2);
    item(WANTED, ENG, 2);
    Memory m;
    m.put<uint64_t>(SPEECH + sc::ITEMS, TABLE);
    m.put<uint32_t>(SPEECH + sc::ITEM_COUNT, uint32_t(COUNT));
    m.put<uint64_t>(OTHER + sc::SPEAKER_NAME, 1);
    m.put<uint64_t>(ENG + sc::SPEAKER_NAME, 2);
    auto rd = [&](uintptr_t at, auto &v) { return m.get(at, v); };
    auto str = [](uintptr_t at, std::string &out, size_t) {
        out = at == 2 ? "engineer1" : "commentator1";
        return true;
    };
    int copies = 0;
    bool hole = true;
    auto copy = [&](uintptr_t at, void *to, size_t n) {
        copies++;
        size_t from = size_t(at - TABLE), gap = size_t(HOLE * sc::ITEM_STRIDE);
        if (from + n > bytes.size() || (hole && from < gap + sc::ITEM_STRIDE && from + n > gap))
            return false;
        std::memcpy(to, bytes.data() + from, n);
        return true;
    };
    uint64_t it = 0;
    sc::ItemRows holed(copy);
    expect(sc::find_item(rd, holed, str, SPEECH, "engineer1", 2, it) && it == WANTED,
           "an item that can't be read is left out, and the ones after it are still found");
    hole = false;
    copies = 0;
    sc::ItemRows whole(copy);
    expect(sc::find_item(rd, whole, str, SPEECH, "engineer1", 2, it) && it == HOLE && copies == 2,
           "the table is read in blocks, not item by item");
    item(HOLE, OTHER, 2);
    copies = 0;
    sc::ItemRows again(copy);
    expect(sc::find_item(rd, again, str, SPEECH, "engineer1", 2, it) && it == WANTED && copies == 24,
           "an item 12,077 in takes 24 reads");
}

static void test_retarget()
{
    Memory m;
    table(m);
    event(m, 0, "eng_gap_ahd", {"eng_gap_ahd_01", "eng_gap_ahd_02", "eng_gap_ahd_03"});
    event(m, 1, "sound_of_silence", {"sound_of_silence"});
    event(m, 2, "com1_intro", {"com1_intro_01"});
    constexpr uintptr_t ENG = 0x70000, MENU = 0x70100, COM = 0x70200, OWNER = 0x80000, LINE = 0x90000, PATH = 0x91000;
    m.put<uint64_t>(MENU + sc::SPEAKER_NAME, text(m, "engineer1_menu"));
    m.put<uint64_t>(COM + sc::SPEAKER_NAME, text(m, "commentator1"));
    m.put<uint64_t>(ENG + sc::SPEAKER_NAME, text(m, "engineer1"));
    item_fields(m, 3, MENU, 0, 0);
    for (uint32_t i = 0; i < 3; i++)
        item_fields(m, i, ENG, 2, 0);
    item_fields(m, 4, COM, 0, 1);
    m.put<uint64_t>(SPEECH + sc::SPEECH_OWNER, OWNER);
    for (uintptr_t c = 0; c < 4; c++)
        m.put<uint64_t>(OWNER + sc::OWNER_EMITTERS + c * 8, 0xe000 + c);
    for (uintptr_t car = 0; car < 2; car++)
        m.put<uint64_t>(OWNER + sc::OWNER_RADIO_EMITTERS + car * 8, 0xf000 + car);
    m.put<uint64_t>(LINE + sc::LINE_PATH, PATH);
    m.put<uint64_t>(LINE + sc::LINE_PATH_CAP, 0x40);
    m.put<uint8_t>(LINE + sc::LINE_CAR, 0);
    auto rd = [&](uintptr_t at, auto &v) { return m.get(at, v); };
    auto str = [&](uintptr_t at, std::string &out, size_t max) {
        out.clear();
        for (size_t k = 0; k < max; k++) {
            char c = 0;
            if (!m.get(at + k, c))
                return false;
            if (!c)
                return true;
            out += c;
        }
        return true;
    };

    auto copy = [&](uintptr_t at, void *to, size_t n) {
        for (size_t k = 0; k < n; k++) {
            uint8_t b = 0;
            m.get(at + k, b);
            static_cast<uint8_t *>(to)[k] = b;
        }
        return true;
    };
    sc::ItemRows rows(copy);
    uint64_t it = 99;
    expect(sc::find_item(rd, rows, str, SPEECH, "engineer1", 2, it) && it == 0, "find_item: the first engineer1 radio item");
    expect(sc::find_item(rd, rows, str, SPEECH, "engineer1_menu", 0, it) && it == 3, "a speaker name is matched whole");
    expect(!sc::find_item(rd, rows, str, SPEECH, "engineer1", 1, it) &&
               !sc::find_item(rd, rows, str, 0x99000, "engineer1", 2, it),
           "no item of that category, no table");

    uint64_t stem2 = 0;
    m.get(ITEMS + 2 * sc::ITEM_STRIDE + sc::ITEM_STEM, stem2);
    sc::Retarget r;
    expect(sc::retarget(rd, str, SPEECH, LINE, 2, r) && r.item == 2 && r.category == 2 && r.emitter == 0xf000 &&
               r.path == "engineer1/eng_gap_ahd_03.wem" && r.path_at == PATH && r.stem == stem2 && r.file == 0x1002 &&
               r.order == 0x2002,
           "retarget: an engineer radio item, its car's radio emitter, stem and clip path");
    m.put<uint8_t>(LINE + sc::LINE_CAR, 1);
    expect(sc::retarget(rd, str, SPEECH, LINE, 0, r) && r.emitter == 0xf001, "car 1's radio emitter");
    expect(sc::retarget(rd, str, SPEECH, LINE, 4, r) && r.category == 0 && r.emitter == 0xe000 &&
               r.path == "commentator1_startup/com1_intro_01.wem",
           "commentary from a startup bank: the category's emitter");
    m.put<uint8_t>(LINE + sc::LINE_CAR, 7);
    expect(sc::retarget(rd, str, SPEECH, LINE, 1, r) && r.emitter == 0xe002, "a radio line of no car: the category's emitter");
    m.put<uint64_t>(LINE + sc::LINE_PATH_CAP, 28);
    expect(!sc::retarget(rd, str, SPEECH, LINE, 2, r), "a path the line's buffer cannot hold with its terminator");
    m.put<uint64_t>(LINE + sc::LINE_PATH_CAP, 29);
    expect(sc::retarget(rd, str, SPEECH, LINE, 2, r), "one that it can");
    expect(!sc::retarget(rd, str, SPEECH, LINE, 99, r), "an item past the table");
    m.put<uint64_t>(OWNER + sc::OWNER_EMITTERS + 2 * 8, 0);
    expect(!sc::retarget(rd, str, SPEECH, LINE, 2, r), "no emitter");

    uint64_t item = 0;
    uintptr_t rec = 0;
    int var = -1;
    expect(sc::item_of(rd, SPEECH, sc::Part{"eng_gap_ahd", 2}, item, rec, var) && item == 2 && var == 2 && rec == RECORDS,
           "item_of: a named variant");
    expect(sc::item_of(rd, SPEECH, sc::Part{"eng_gap_ahd", -1}, item, rec, var) && var == 1 && item == 1,
           "the variant after the last-said one");
    m.put<uint64_t>(RECORDS + sc::RECORD_INDEX, 2);
    expect(sc::item_of(rd, SPEECH, sc::Part{"eng_gap_ahd", -1}, item, rec, var) && var == 0, "wrapping");
    m.put<uint8_t>(RECORDS + sc::RECORD_BACKWARDS, 1);
    expect(sc::next_variant(rd, RECORDS) == 1, "backwards");
    m.put<uint8_t>(RECORDS + sc::RECORD_BACKWARDS, 0);
    m.put<uint8_t>(VARIANTS + 0 * sc::VARIANT_STRIDE + sc::VARIANT_FLAGS, 0);
    expect(sc::next_variant(rd, RECORDS) == 1, "skipping a variant the game cannot say");
    expect(!sc::item_of(rd, SPEECH, sc::Part{"eng_gap_ahd", 0}, item, rec, var), "naming it");
    m.put<uint8_t>(VARIANTS + 1 * sc::VARIANT_STRIDE + sc::VARIANT_FLAGS, 4);
    m.put<uint8_t>(VARIANTS + 2 * sc::VARIANT_STRIDE + sc::VARIANT_FLAGS, 1);
    expect(sc::next_variant(rd, RECORDS) == 1, "no variant of the first tier: the second");
    m.put<uint8_t>(VARIANTS + 1 * sc::VARIANT_STRIDE + sc::VARIANT_FLAGS, 0);
    expect(sc::next_variant(rd, RECORDS) == 2 && sc::item_of(rd, SPEECH, sc::Part{"eng_gap_ahd", 2}, item, rec, var),
           "then the third");
    m.put<uint64_t>(RECORDS + sc::RECORD_INDEX, UINT64_MAX);
    expect(sc::next_variant(rd, RECORDS) == -1, "an index of -1 says nothing");
    expect(!sc::item_of(rd, SPEECH, sc::Part{"eng_nope", -1}, item, rec, var), "an unknown event");
}

static void test_asks()
{
    const uint64_t silence = sc::event_key("sound_of_silence");
    auto media = std::make_shared<const std::vector<uint8_t>>(std::vector<uint8_t>{1, 2, 3});
    uint32_t id = 0, state = 1;
    bool readable = true;
    auto read = [&](uintptr_t, uint32_t &i, uint32_t &st) {
        i = id;
        st = state;
        return readable;
    };
    std::vector<sc::AskEnd> ends;

    sc::Asks a;
    expect(!a.any() && a.due() == -1, "asks: nothing asked");
    int s0 = a.begin({5, 6}, 0, {}, 10.0), s1 = a.begin({7}, 0x80000001, media, 10.1);
    expect(s0 == 0 && s1 == 1 && a.any() && a.due() == s0, "the oldest saying is due first");
    a.asking(s0, 40, 10.2);
    expect(a.due() == -1, "nothing else is due while an ask is out");
    expect(a.match(0x1000, 40, sc::event_key("eng_trailing"), 10.2).slot == -1,
           "before the id comes back, the predicted id binds only a sound_of_silence line");
    sc::Bound b = a.match(0x1000, 40, silence, 10.2);
    expect(b.slot == s0 && b.item == 5 && b.part == 0 && !b.cancelled && a.state(s0) == sc::AskState::posted,
           "a line posted before the request call returns");
    a.asked(s0, 40);
    b = a.match(0x1000, 40, silence, 10.3);
    expect(b.slot == s0 && b.item == 5, "the bound line again on its second post");
    id = 40;
    a.tick(10.4, read, ends);
    state = sc::STATE_PLAYING;
    a.tick(10.5, read, ends);
    expect(a.state(s0) == sc::AskState::playing && a.due() == -1, "playing; the carrier waits");
    state = sc::STATE_WWISE_ENDED;
    a.tick(12.0, read, ends);
    expect(a.state(s0) == sc::AskState::playing && a.due() == -1, "an ended line the game has not finished holds the next ask");
    state = sc::STATE_FINISHED;
    a.tick(12.02, read, ends);
    expect(a.state(s0) == sc::AskState::playing && a.due() == -1, "a finished line still on the game's list holds it too");
    state = sc::STATE_RELEASED;
    a.tick(12.05, read, ends);
    a.tick(12.05 + sc::ASK_SETTLE_SECONDS / 2, read, ends);
    expect(a.state(s0) == sc::AskState::playing && a.due() == -1, "until the speech update has dropped the released line");
    a.tick(12.06 + sc::ASK_SETTLE_SECONDS, read, ends);
    expect(a.state(s0) == sc::AskState::waiting && a.part(s0) == 1 && a.due() == s0 && ends.empty(),
           "the next part is due once the game lets go of the last, before the next saying");
    a.asking(s0, 41, 12.1);
    a.asked(s0, 43);
    expect(a.match(0x2000, 41, silence, 12.2).slot == -1, "with the id handed back the predicted one binds nothing");
    b = a.match(0x2000, 43, silence, 12.2);
    expect(b.slot == s0 && b.item == 6 && b.part == 1, "the second part's line");
    id = 43;
    state = sc::STATE_PLAYING;
    a.tick(12.3, read, ends);
    state = sc::STATE_WWISE_ENDED;
    a.tick(13.0, read, ends);
    state = sc::STATE_FINISHED;
    a.tick(13.0 + sc::ASK_RELEASE_SECONDS / 2, read, ends);
    expect(a.state(s0) == sc::AskState::playing && ends.empty(), "a line the game never moves to 10 holds it a while");
    a.tick(13.01 + sc::ASK_RELEASE_SECONDS, read, ends);
    expect(a.state(s0) == sc::AskState::ended && ends.size() == 1 && ends[0].slot == s0 && !ends[0].radio && ends[0].finished,
           "every part said, reported once");

    expect(a.due() == s1, "then the carrier");
    a.asking(s1, 50, 13.1);
    a.asked(s1, 50);
    ends.clear();
    a.tick(13.1 + sc::ASK_RETRY_SECONDS + 0.1, read, ends);
    expect(a.state(s1) == sc::AskState::waiting && a.abandoned(50) && a.due() == s1 && ends.empty(),
           "an ask the game does not post is made again");
    a.asking(s1, 51, 15.0);
    a.asked(s1, 0);
    expect(a.match(0x3000, 51, silence, 15.0).slot == -1, "a refused ask binds nothing");
    a.tick(15.0 + sc::ASK_RETRY_SECONDS + 0.1, read, ends);
    a.asking(s1, 52, 17.0);
    a.asked(s1, 52);
    b = a.match(0x3000, 52, silence, 17.1);
    expect(b.slot == s1 && b.item == 7 && a.media(s1) == media && a.radio(s1) == 0x80000001 && a.slot_of(0x80000001) == s1,
           "the carrier's line");
    expect(a.match(0x4000, 50, silence, 17.2).slot == -1 && a.abandoned(50), "a late line of an abandoned ask is not bound");
    id = 52;
    state = sc::STATE_PLAYING;
    a.tick(17.3, read, ends);
    expect(a.stop(0x80000001) && !a.stop(0x80000001), "stop, once");
    state = sc::STATE_RELEASED;
    a.tick(18.0, read, ends);
    a.tick(18.01 + sc::ASK_SETTLE_SECONDS, read, ends);
    expect(ends.empty() && a.state(s1) == sc::AskState::failed, "a stopped line that played out is not reported");

    int s2 = a.begin({8}, 0x80000002, media, 20.0);
    expect(a.due() == s2, "ended and failed slots do not hold the next ask back");
    a.asking(s2, 60, 20.0);
    a.asked(s2, 60);
    expect(a.stop(0x80000002) && a.state(s2) == sc::AskState::failed && a.match(0x5000, 60, silence, 20.1).slot == -1 &&
               a.abandoned(60) && a.due() == -1,
           "a carrier stopped before its line came: the line is held back when it does");
    int s3 = a.begin({9}, 0x80000003, media, 21.0);
    a.asking(s3, 70, 21.0);
    a.asked(s3, 70);
    expect(a.match(0x6000, 70, silence, 21.1).slot == s3 && a.stop(0x80000003) && a.match(0x6000, 70, silence, 21.2).cancelled,
           "a carrier stopped after its line was bound: it comes in cancelled");
    ends.clear();
    a.tick(21.0 + sc::ASK_KEEP_SECONDS + 1, read, ends);
    expect(a.state(s0) == sc::AskState::free && a.state(s1) == sc::AskState::free, "ended slots are freed after the keep time");

    sc::Asks g;
    int x = g.begin({1}, 0, {}, 0.0);
    ends.clear();
    g.tick(sc::ASK_GIVE_UP_SECONDS + 1, read, ends);
    expect(x == 0 && ends.size() == 1 && !ends[0].finished && g.state(x) == sc::AskState::failed,
           "a part never asked within the give-up time fails");
    sc::Asks f;
    for (size_t i = 0; i < sc::ASK_SLOTS; i++)
        f.begin({1}, 0, {}, 0.0);
    expect(f.begin({1}, 0, {}, 0.0) == -1 && f.begin({}, 0, {}, 0.0) == -1 &&
               g.begin(std::vector<uint64_t>(sc::ASK_PARTS + 1, 1), 0, {}, 0.0) == -1,
           "full, no items, too many items");

    sc::Asks h;
    int y = h.begin({1, 2}, 0, {}, 0.0);
    h.asking(y, 5, 0.0);
    h.asked(y, 5);
    h.match(0x7000, 5, silence, 0.0);
    readable = false;
    ends.clear();
    h.tick(0.1, read, ends);
    expect(h.state(y) == sc::AskState::waiting && h.part(y) == 1, "a lost line: the saying goes on");
    readable = true;
    h.asking(y, 6, 0.2);
    h.asked(y, 6);
    h.match(0x7000, 6, silence, 0.2);
    id = 6;
    state = sc::STATE_PLAYING;
    h.tick(0.3, read, ends);
    state = sc::STATE_RELEASED;
    h.tick(1.0, read, ends);
    h.tick(1.01 + sc::ASK_SETTLE_SECONDS, read, ends);
    expect(ends.size() == 1 && !ends[0].finished, "but it does not finish");
}

int main()
{
    test_wem();
    test_asks();
    test_item_rows();
    test_retarget();
    test_compose();
    test_names();
    test_table();
    test_mutes();
    test_retire();
    test_sdk();
    printf(fails ? "speech control test: %d failure(s)\n" : "speech control test: ok\n", fails);
    return fails ? 1 : 0;
}
