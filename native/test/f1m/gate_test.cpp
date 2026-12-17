// Host unit test of what the F1 Manager 2024 loader checks before it loads the core (native/f1m/common): the
// portable SHA-256 it hashes the exe with, the arm.json gate, and track.slots (track_slots.h, loader_rows.h).
#include "sha256.h"
#include "arm_gate.h"
#include "loader_rows.h"

#include <algorithm>
#include <cctype>
#include <cstring>
#include <string>
#include <vector>

#include "check.hpp"

using check::expect;

static const char *STEAM = "1198feb7b1f39653fe51f04c9b0acb4d125a67d0e8ba6bda1fa353b3368ab356";

static std::string sha(const std::string &data, size_t step = 0)
{
    SwoftySha256 s;
    swofty_sha256_init(&s);
    if (!step) {
        swofty_sha256_update(&s, data.data(), data.size());
    } else {
        for (size_t i = 0; i < data.size(); i += step)
            swofty_sha256_update(&s, data.data() + i, std::min(step, data.size() - i));
    }
    char hex[65];
    swofty_sha256_hex(&s, hex);
    return hex;
}

static int gate(const std::string &text, const char *exe, SwoftyF1mArm *a)
{
    static std::string buf;
    buf = text;
    return swofty_f1m_arm_check(buf.data(), exe, a);
}

static std::string with_slots(const std::string &slots)
{
    return std::string("{\"schema\": 1, \"exe_sha256\": \"") + STEAM +
           "\", \"capabilities\": [\"race.read\", \"track.slots\"], \"track_slots\": " + slots + "}";
}

static std::string slots_why(const std::vector<SwoftyF1mTrackSlot> &slots)
{
    char why[256] = "";
    return swofty_f1m_track_slots_check(slots.data(), static_cast<int>(slots.size()), why, sizeof why) ? "" : why;
}

static void arm_slots()
{
    SwoftyF1mArm a;
    expect(gate(with_slots("[{\"name\": \"Autopolis\", \"id\": 29}, {\"id\": 30, \"x\": [1, {}], \"name\": \"Jerez\"}]"), STEAM,
                &a) == SWOFTY_F1M_ARM_OK,
           "arm.json with track_slots arms");
    expect(a.slot_count == 2 && !std::strcmp(a.slots[0].name, "Autopolis") && a.slots[0].id == 29 &&
               !std::strcmp(a.slots[1].name, "Jerez") && a.slots[1].id == 30 && !a.slots_error,
           "track_slots are read in order, other keys skipped");
    expect(swofty_f1m_arm_lists(&a, "track.slots") && !swofty_f1m_arm_lists(&a, "race.puppet"), "the capabilities it lists");
    expect(gate(with_slots("[]"), STEAM, &a) == SWOFTY_F1M_ARM_OK && a.slot_count == 0 && !a.slots_error,
           "an empty track_slots is no names and no error");
    const char *shapes[] = {
        "{}",
        "[1]",
        "[{\"name\": 3, \"id\": 29}]",
        "[{\"name\": \"A\", \"id\": 29.5}]",
        "[{\"name\": \"A\", \"id\": \"29\"}]",
        "[{\"name\": \"A\"}]",
        "[{\"name\": \"A\", \"name\": \"B\", \"id\": 29}]",
        "[{\"name\": \"A\", \"id\": 99999999999999999999}]",
    };
    for (const char *shape : shapes)
        expect(gate(with_slots(shape), STEAM, &a) == SWOFTY_F1M_ARM_OK && a.slots_error && a.count == 2,
               std::string("a track_slots of the wrong shape only sets slots_error: ") + shape);
    std::string many = "[";
    for (int i = 0; i <= SWOFTY_F1M_TRACK_SLOTS_MAX; i++)
        many += (i ? ",{\"name\": \"T" : "{\"name\": \"T") + std::to_string(i) + "\", \"id\": " + std::to_string(29 + i) + "}";
    many += "]";
    expect(gate(with_slots(many), STEAM, &a) == SWOFTY_F1M_ARM_OK && a.slots_error && a.slot_count == SWOFTY_F1M_TRACK_SLOTS_MAX,
           "more slots than the loader keeps sets slots_error");
    std::string seventy = "[";
    for (int i = 0; i < 70; i++)
        seventy += (i ? ",{\"name\": \"T" : "{\"name\": \"T") + std::to_string(i) + "\", \"id\": " + std::to_string(29 + i) + "}";
    seventy += "]";
    expect(gate(with_slots(seventy), STEAM, &a) == SWOFTY_F1M_ARM_OK && !a.slots_error && a.slot_count == 70,
           "70 own ids, more than the 64 the loader once kept, are all taken");
    expect(SWOFTY_F1M_TRACK_SLOTS_MAX == SWOFTY_F1M_TRACK_LAST_ID - SWOFTY_F1M_TRACK_FIRST_ID + 1,
           "the loader keeps a slot for every id it accepts");
    expect(gate(with_slots("[{\"name\": }]"), STEAM, &a) == SWOFTY_F1M_ARM_UNREADABLE,
           "track_slots that is not JSON is unreadable");
    expect(gate(std::string("{\"schema\": 1, \"exe_sha256\": \"") + STEAM +
                    "\", \"capabilities\": [\"game\"], \"track_slots\": [], \"track_slots\": []}",
                STEAM, &a) == SWOFTY_F1M_ARM_UNREADABLE,
           "a second track_slots key is unreadable");

    expect(slots_why({{"Autopolis", 29}, {"_Jerez2", 127}}).empty(), "identifiers at 29..127 in order are valid");
    expect(slots_why({}).empty(), "no slots is valid");
    struct Bad {
        std::vector<SwoftyF1mTrackSlot> slots;
        const char *says;
    } bads[] = {
        {{{"Autopolis", 28}}, "outside 29..127"},
        {{{"Autopolis", 128}}, "outside 29..127"},
        {{{"Autopolis", 255}}, "outside 29..127"},
        {{{"9Lives", 29}}, "not an identifier"},
        {{{"Twin Ring", 29}}, "not an identifier"},
        {{{"", 29}}, "not an identifier"},
        {{{nullptr, 29}}, "not an identifier"},
        {{{"count", 29}}, "stock ERaceTrack name"},
        {{{"ERaceTrack_MAX", 29}}, "stock ERaceTrack name"},
        {{{"MAX", 29}}, "stock ERaceTrack name"},
        {{{"Autopolis", 29}, {"AUTOPOLIS", 30}}, "also entry 0's"},
        {{{"Autopolis", 30}, {"Jerez", 29}}, "does not come after"},
        {{{"Autopolis", 29}, {"Jerez", 29}}, "does not come after"},
    };
    for (const auto &b : bads) {
        std::string why = slots_why(b.slots);
        expect(why.find(b.says) != std::string::npos, std::string("refused: ") + b.says + " (" + why + ")");
    }
    std::string long_name(64, 'a');
    expect(!slots_why({{long_name.c_str(), 29}}).empty() && slots_why({{long_name.c_str() + 1, 29}}).empty(),
           "a name of 63 characters is the longest");
}

// A stand-in for the exe's image: ERaceTrack's FEnumParams, its 30 enumerators and their names, at fixed offsets.
struct Image {
    std::vector<char> bytes = std::vector<char>(0x4000, 0);
    static constexpr size_t PARAMS = 0x100, TABLE = 0x200, NAMES = 0x800;
    uintptr_t base() const { return reinterpret_cast<uintptr_t>(bytes.data()); }
    SwoftyF1mEnumParams *params() { return reinterpret_cast<SwoftyF1mEnumParams *>(bytes.data() + PARAMS); }
    SwoftyF1mEnumerator *table() { return reinterpret_cast<SwoftyF1mEnumerator *>(bytes.data() + TABLE); }
    Image()
    {
        char *at = bytes.data() + NAMES;
        std::strcpy(at, "ERaceTrack");
        const char *enum_name = at;
        at += 16;
        for (int i = 0; i < SWOFTY_F1M_TRACK_STOCK; i++) {
            std::string n = std::string("ERaceTrack::") + SWOFTY_F1M_TRACK_STOCK_NAMES[i];
            std::memcpy(at, n.c_str(), n.size() + 1);
            table()[i] = {at, SWOFTY_F1M_TRACK_STOCK_VALUES[i]};
            at += n.size() + 1;
        }
        *params() = {reinterpret_cast<void *>(0x1234), nullptr, enum_name, enum_name, table(), 30, 0x45};
    }
};

static int plan(Image &im, const SwoftyF1mLoaderRow *rows, size_t n, const std::vector<SwoftyF1mTrackSlot> &slots,
                SwoftyF1mEnumerator *table, int cap, SwoftyF1mTrackPlan *out, std::string *why)
{
    static char names[SWOFTY_F1M_TRACK_NAMES_BYTES];
    char w[400] = "";
    int ok = swofty_f1m_track_plan(im.base(), im.bytes.size(), rows, n, STEAM, slots.data(), static_cast<int>(slots.size()),
                                   table, cap, names, sizeof names, out, w, sizeof w);
    *why = w;
    return ok;
}

static void track_plan()
{
    bool shipped = false;
    for (const auto &r : SWOFTY_F1M_LOADER_ROWS)
        shipped =
            shipped || (!std::strcmp(r.row, "track.slots.enum_params") && !std::strcmp(r.sha256, STEAM) && r.rva == 0x74c4fc8u);
    expect(shipped, "loader_rows.h has ERaceTrack's FEnumParams on Steam 1.11.0 at exe+0x74c4fc8");
    int epic = 0;
    for (const auto &r : SWOFTY_F1M_LOADER_ROWS)
        epic +=
            !std::strcmp(r.row, "track.slots.enum_params") &&
            ((!std::strcmp(r.sha256, "e1bee7f15ce20895ef060ea8b3646d68981f832ad33b80b45a30924f332e38c1") &&
              r.rva == 0x74fcab8u) ||
             (!std::strcmp(r.sha256, "e3dd88bd39aaca8a54edf2c082cf617dee889e7cfa2c7379dd708da2a9c341f7") && r.rva == 0x752a0c8u));
    expect(epic == 2,
           "loader_rows.h has ERaceTrack's FEnumParams on Epic 1.10.0 (exe+0x74fcab8) and Epic 1.11.0 (exe+0x752a0c8)");

    SwoftyF1mLoaderRow rows[] = {
        {"0000000000000000000000000000000000000000000000000000000000000000", "track.slots.enum_params", 8},
        {STEAM, "track.slots.enum_params", static_cast<uint32_t>(Image::PARAMS)}};
    std::string upper = STEAM;
    for (auto &c : upper)
        c = static_cast<char>(std::toupper(static_cast<unsigned char>(c)));
    expect(swofty_f1m_loader_rva(rows, 2, upper.c_str(), "track.slots.enum_params") == Image::PARAMS &&
               !swofty_f1m_loader_rva(rows, 2, STEAM, "other") &&
               !swofty_f1m_loader_rva(rows, 1, STEAM, "track.slots.enum_params"),
           "a row is looked up by build (any case) and name");

    SwoftyF1mEnumerator table[SWOFTY_F1M_TRACK_TABLE_CAP];
    SwoftyF1mTrackPlan p;
    std::string why;
    Image im;
    expect(plan(im, rows, 2, {}, table, SWOFTY_F1M_TRACK_TABLE_CAP, &p, &why) && p.params == im.params() && p.entries == 0,
           "no slots: the rows check out and there is nothing to write (" + why + ")");
    expect(plan(im, rows, 2, {{"Autopolis", 29}, {"Jerez", 40}}, table, SWOFTY_F1M_TRACK_TABLE_CAP, &p, &why) && p.entries == 33,
           "two slots: 30 stock entries, two new ones and MAX (" + why + ")");
    bool stock = true;
    for (int i = 0; i < SWOFTY_F1M_TRACK_STOCK; i++)
        stock = stock && table[i].name == im.table()[i].name && table[i].value == im.table()[i].value;
    expect(stock, "the table starts with the stock entries, the game's own strings");
    expect(!std::strcmp(table[30].name, "ERaceTrack::Autopolis") && table[30].value == 29 &&
               !std::strcmp(table[31].name, "ERaceTrack::Jerez") && table[31].value == 40 &&
               !std::strcmp(table[32].name, "ERaceTrack::ERaceTrack_MAX") && table[32].value == 28,
           "then ERaceTrack::<name> = id, then ERaceTrack_MAX kept at 28");
    expect(im.params()->enumerators == im.table() && im.params()->count == 30, "the plan writes nothing itself");

    expect(!plan(im, rows, 2, {{"Autopolis", 28}}, table, SWOFTY_F1M_TRACK_TABLE_CAP, &p, &why) &&
               why.rfind("track_slots: ", 0) == 0 && !p.params,
           "bad slots: refused before the rows are read (" + why + ")");
    expect(!plan(im, rows, 1, {}, table, SWOFTY_F1M_TRACK_TABLE_CAP, &p, &why) &&
               why.find("no row for this build") != std::string::npos,
           "another build: no row");
    expect(!plan(im, rows, 2, {{"Autopolis", 29}}, table, SWOFTY_F1M_TRACK_STOCK + 1, &p, &why) &&
               why.find("does not fit") != std::string::npos,
           "a table too small: refused");

    struct Breaks {
        void (*brk)(Image &);
        const char *says;
    } breaks[] = {
        {[](Image &i) { i.params()->count = 31; }, "NumEnumerators 31"},
        {[](Image &i) { i.params()->object_flags = 0x44; }, "ObjectFlags 0x44"},
        {[](Image &i) { i.params()->name = "ERaceTrack"; }, "Name/CppType"},
        {[](Image &i) { std::memcpy(i.bytes.data() + Image::NAMES, "ERaceTracc", 10); }, "Name/CppType"},
        {[](Image &i) { i.params()->enumerators = nullptr; }, "outside the image"},
        {[](Image &i) {
             i.params()->enumerators = reinterpret_cast<SwoftyF1mEnumerator *>(i.bytes.data() + i.bytes.size() - 32);
         },
         "outside the image"},
        {[](Image &i) { i.table()[27].value = 2; }, "enumerator 27 is not ERaceTrack::FIRST = 1"},
        {[](Image &i) { i.table()[29].name = "ERaceTrack::COUNT"; }, "enumerator 29"},
        {[](Image &i) { i.table()[5].name = nullptr; }, "enumerator 5"},
    };
    for (const auto &b : breaks) {
        Image broken;
        b.brk(broken);
        expect(!plan(broken, rows, 2, {{"Autopolis", 29}}, table, SWOFTY_F1M_TRACK_TABLE_CAP, &p, &why) &&
                   why.find(b.says) != std::string::npos,
               std::string("a changed enum is refused: ") + b.says + " (" + why + ")");
    }
    SwoftyF1mLoaderRow far[] = {{STEAM, "track.slots.enum_params", 0x3ff0}};
    expect(!plan(im, far, 1, {}, table, SWOFTY_F1M_TRACK_TABLE_CAP, &p, &why) &&
               why.find("outside the image") != std::string::npos,
           "a row past the image's end is refused");

    char list[24];
    SwoftyF1mTrackSlot two[] = {{"Autopolis", 29}, {"Jerez", 30}};
    swofty_f1m_track_list(two, 2, list, sizeof list);
    expect(!std::strcmp(list, "Autopolis=29, Jerez=30"), std::string("the list for the log: ") + list);
    SwoftyF1mTrackSlot three[] = {{"Autopolis", 29}, {"Jerez", 30}, {"Nurburgring", 31}};
    swofty_f1m_track_list(three, 3, list, sizeof list);
    expect(std::strlen(list) == sizeof list - 1 && !std::strcmp(list + sizeof list - 4, "..."),
           std::string("cut short: ") + list);
}

int main()
{
    expect(sha("") == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", "sha256 of nothing");
    expect(sha("abc") == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", "sha256 of abc");
    expect(sha("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq") ==
               "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
           "sha256 of the two-block FIPS vector");
    std::string million(1000000, 'a');
    expect(sha(million) == "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0", "sha256 of a million a");
    expect(sha(million, 4093) == sha(million), "sha256 over odd-sized updates matches one update");

    std::string good = std::string("{\"schema\": 1, \"exe_sha256\": \"") + STEAM +
                       "\", \"capabilities\": [\"career.live\", \"race.read\"],"
                       " \"addons\": {\"swofty.mp\": [\"career.live\", \"race.read\"], \"x\": []}}";
    SwoftyF1mArm a;
    expect(gate(good, STEAM, &a) == SWOFTY_F1M_ARM_OK, "arm.json naming this exe and two capabilities arms it");
    expect(a.count == 2 && !std::strcmp(a.capabilities[0], "career.live") && !std::strcmp(a.capabilities[1], "race.read"),
           "the capabilities are read in order");
    std::string upper = STEAM;
    for (auto &c : upper)
        c = static_cast<char>(std::toupper(static_cast<unsigned char>(c)));
    expect(gate(good, upper.c_str(), &a) == SWOFTY_F1M_ARM_OK, "the SHA-256 compares in any case");
    expect(gate("\xef\xbb\xbf" + good, STEAM, &a) == SWOFTY_F1M_ARM_OK, "a UTF-8 byte order mark is skipped");
    std::string other = "0000000000000000000000000000000000000000000000000000000000000000";
    expect(gate(good, other.c_str(), &a) == SWOFTY_F1M_ARM_OTHER_EXE, "another exe is not armed");
    expect(gate(std::string("{\"schema\": 1, \"exe_sha256\": \"") + STEAM + "\", \"capabilities\": []}", STEAM, &a) ==
               SWOFTY_F1M_ARM_NO_CAPABILITIES,
           "no capability: not armed");
    expect(gate(std::string("{\"schema\": 1, \"exe_sha256\": \"") + STEAM + "\", \"capabilities\": [\"\"]}", STEAM, &a) ==
               SWOFTY_F1M_ARM_NO_CAPABILITIES,
           "an empty name is no capability");
    expect(gate(std::string("{\"schema\": 2, \"exe_sha256\": \"") + STEAM + "\", \"capabilities\": [\"game\"]}", STEAM, &a) ==
               SWOFTY_F1M_ARM_OTHER_SCHEMA,
           "schema 2: not this loader's");
    expect(gate("{\"schema\": 1, \"exe_sha256\": \"abc\", \"capabilities\": [\"game\"]}", STEAM, &a) == SWOFTY_F1M_ARM_NO_EXE,
           "a short SHA-256 names no exe");
    expect(gate("{\"schema\": 1, \"capabilities\": [\"game\"]}", STEAM, &a) == SWOFTY_F1M_ARM_NO_EXE, "no SHA-256 names no exe");
    expect(gate(std::string("{\"schema\": 1, \"exe_sha256\": \"") + STEAM + "\", \"capabilities\": [\"game\"]} x", STEAM, &a) ==
               SWOFTY_F1M_ARM_UNREADABLE,
           "text after the object is unreadable");
    expect(gate(std::string("{\"schema\": 1, \"exe_sha256\": \"") + STEAM +
                    "\", \"capabilities\": [\"game\"], \"capabilities\": [\"race.read\"]}",
                STEAM, &a) == SWOFTY_F1M_ARM_UNREADABLE,
           "a second capabilities key is unreadable");
    expect(gate(std::string("{\"schema\": 1, \"exe_sha256\": \"") + STEAM + "\", \"capabilities\": \"game\"}", STEAM, &a) ==
               SWOFTY_F1M_ARM_UNREADABLE,
           "capabilities that is not a list is unreadable");
    expect(gate("", STEAM, &a) == SWOFTY_F1M_ARM_UNREADABLE && gate("[]", STEAM, &a) == SWOFTY_F1M_ARM_UNREADABLE,
           "empty text and a list are unreadable");
    std::string many = std::string("{\"schema\": 1, \"exe_sha256\": \"") + STEAM + "\", \"capabilities\": [";
    for (int i = 0; i <= SWOFTY_F1M_ARM_MAX_CAPS; i++)
        many += (i ? ",\"c" : "\"c") + std::to_string(i) + "\"";
    many += "]}";
    expect(gate(many, STEAM, &a) == SWOFTY_F1M_ARM_UNREADABLE, "more capabilities than the loader keeps is unreadable");
    expect(gate(std::string("{\"exe_sha256\": \"") + STEAM + "\", \"capabilities\": [\"game\"]}", STEAM, &a) ==
               SWOFTY_F1M_ARM_OTHER_SCHEMA,
           "no schema is another schema");
    expect(std::strlen(swofty_f1m_arm_why(SWOFTY_F1M_ARM_OTHER_EXE)) > 0, "every code has a reason");
    arm_slots();
    track_plan();
    return check::done("f1m gate");
}
