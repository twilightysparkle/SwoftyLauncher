// Host unit test of swofty_std.dll's portable core (native/f1m/core): statuses, arm.json and session.json, the build
// gate, the row resolver, the capability table and its call checks, the game-thread queue, the WebSocket codec, the
// conflict check, a whole core start, the core methods over a real bridge (local_command, serve and emit), and the plugin
// ABI tables over it.
#include <algorithm>
#include <cstring>
#include <string>
#include <vector>

#include <swofty/json.hpp>

#include "arm.hpp"
#include "capabilities.hpp"
#include "clock.hpp"
#include "conflicts.hpp"
#include "core.hpp"
#include "live.hpp"
#include "log.hpp"
#include "net.hpp"
#include "paths.hpp"
#include "plugins.hpp"
#include "queue.hpp"
#include "sites.hpp"
#include "status.hpp"
#include "ws.hpp"

#include "check.hpp"
#include "ws_client.hpp"

using check::expect;
using check::has;

static const std::string STEAM = "1198feb7b1f39653fe51f04c9b0acb4d125a67d0e8ba6bda1fa353b3368ab356";
static const std::string EPIC = "e1bee7f15ce20895ef060ea8b3646d68981f832ad33b80b45a30924f332e38c1";
static const std::string EPIC_111 = "e3dd88bd39aaca8a54edf2c082cf617dee889e7cfa2c7379dd708da2a9c341f7";
static const std::string NONCE = "0123456789abcdef0123456789abcdef";
static const int64_t NOW = 1'800'000'000;

static std::string arm_json(const std::string &caps, const std::string &addons = "{}")
{
    return "{\"schema\": 1, \"exe_sha256\": \"" + STEAM + "\", \"capabilities\": " + caps + ", \"addons\": " + addons + "}";
}

static std::string grant_json(int64_t issued, int64_t expires, const std::string &caps, const std::string &extra = "")
{
    return "{\"schema\": 1, \"nonce\": \"" + NONCE + "\", \"issued\": " + std::to_string(issued) +
           ", \"expires\": " + std::to_string(expires) + ", \"capabilities\": " + caps + extra + "}";
}

static void statuses()
{
    using namespace f1m;
    expect(text(Status::good()) == "ok", "an ok status reads ok");
    expect(text(Status::unavailable("build")) == "unavailable: build", "unavailable reads with its reason");
    expect(text(Status::refused("x")) == "refused: x" && text(Status::busy("y")) == "busy: y" &&
               text(Status::failed("z")) == "failed: z",
           "refused, busy and failed read with their reasons");
    auto c = to_c(Status::unavailable("engine.tick"));
    auto d = to_c(Status::unavailable("engine.tick"));
    expect(c.code == SWOFTY_F1M_UNAVAILABLE && !std::strcmp(c.reason, "engine.tick") && c.reason == d.reason,
           "a C status keeps its reason, one copy per text");
    expect(!std::strcmp(to_c(Status::good()).reason, "ok"), "a C ok status reads ok");
}

static void arm_files()
{
    using namespace f1m;
    std::string why;
    auto a = parse_arm(arm_json("[\"career.live\", \"race.read\", \"race.read\"]",
                                "{\"swofty.mp\": [\"career.live\"], \"swofty.hud\": [\"race.read\"]}"),
                       &why);
    expect(a.has_value(), "arm.json the launcher writes parses");
    if (a) {
        expect(a->capabilities.size() == 2, "a repeated capability counts once");
        expect(a->armed("career.live") && a->armed("race.read") && !a->armed("race.puppet") && a->armed("game"),
               "armed: the listed ones, and game with any");
        expect(a->allows("swofty.mp", "career.live") && !a->allows("swofty.mp", "race.read") &&
                   a->allows("swofty.hud", "race.read") && !a->allows("other", "race.read"),
               "each addon is allowed only what it listed");
        expect(a->allows("swofty.mp", "game") && !a->allows("other", "game"), "game: allowed to an addon that listed anything");
    }
    expect(a && a->backups.empty(), "an arm.json without a folder for career backups names none");
    auto b = parse_arm("{\"schema\": 1, \"backups\": \"Z:\\\\career-backups\", " +
                           arm_json("[]").substr(arm_json("[]").find("\"exe_sha256\"")),
                       &why);
    expect(b && b->backups == "Z:\\career-backups", "the folder for career backups is read from arm.json");
    expect(!parse_arm("{\"schema\": 2}", &why) && has(why, "schema"), "another schema does not parse");
    expect(!parse_arm("{\"schema\": 1, \"exe_sha256\": \"12\", \"capabilities\": []}", &why) && has(why, "exe_sha256"),
           "a short SHA-256 does not parse");
    expect(!parse_arm(arm_json("\"game\""), &why) && has(why, "capabilities"), "capabilities as a string does not parse");
    expect(!parse_arm(arm_json("[]", "[]"), &why) && has(why, "addons"), "addons as a list does not parse");
    expect(!parse_arm(arm_json("[]", "{\"a\": 3}"), &why) && has(why, "addons.a"), "an addon's list as a number does not parse");
    expect(!parse_arm("not json", &why) && has(why, "JSON"), "text that is not JSON does not parse");
    auto slots = parse_arm("{\"schema\": 1, \"exe_sha256\": \"" + STEAM +
                               "\", \"capabilities\": [\"track.slots\", \"track.ai_base\"], \"track_slots\": ["
                               "{\"name\": \"A\", \"id\": 30, \"base\": 16}, {\"name\": \"B\", \"id\": 31}, "
                               "{\"name\": \"C\", \"id\": 32, \"base\": 27}, {\"name\": \"D\", \"id\": 33, \"base\": 5}]}",
                           &why);
    expect(slots && slots->track_bases.size() == 2 && slots->track_bases[0] == std::make_pair<int64_t, int64_t>(30, 16) &&
               slots->track_bases[1] == std::make_pair<int64_t, int64_t>(33, 5),
           "track_slots entries with a base 1..26 give the AI table stand-ins, the rest none");
    auto none = parse_arm(arm_json("[]"), &why);
    expect(none && !none->armed("game"), "no capability arms nothing, game included");
}

static void twin_builds()
{
    using namespace f1m;
    auto *steam = known_build(STEAM);
    expect(steam && twin_build(steam->image_size, steam->pe_timestamp) == steam,
           "a known build is its own twin by image size and timestamp");
    expect(!twin_build(steam->image_size + 1, steam->pe_timestamp) && !twin_build(steam->image_size, steam->pe_timestamp + 1) &&
               !twin_build(0, 0),
           "another image size or timestamp has no twin, and a build with no image size on record never matches");
    std::string why;
    auto a = parse_arm(arm_json("[\"track.guard\", \"heap.guard\", \"career.live\", \"career.guard\", \"track.entry\"]"), &why);
    TableInputs in;
    in.build = "Steam 1.11.0 (other file)";
    in.twin = true;
    in.arm = *a;
    in.row_missing = [](const std::string &) { return std::string(); };
    CapabilityTable t;
    t.compute(in);
    expect(t.status("track.guard").ok() && t.status("heap.guard").ok(), "on a twin the fault guards are on");
    expect(!t.status("career.live").ok() && has(t.status("career.live").reason, "known file") && !t.status("career.guard").ok() &&
               !t.status("track.entry").ok(),
           "on a twin the features and career.guard are off");
    in.twin = false;
    t.compute(in);
    expect(t.status("career.live").ok(), "the same arm on a known file has career.live");
}

static void grants()
{
    using namespace f1m;
    auto r = read_grant(std::nullopt, NOW);
    expect(r.state == GrantState::none, "no session.json: no grant");
    r = read_grant(grant_json(NOW - 10, NOW + 3600, "[\"career.live\", \"race.puppet\"]",
                              ", \"log\": \"C:\\\\Users\\\\x\\\\session\", \"room\": \"r1\""),
                   NOW);
    expect(r.state == GrantState::fresh, "a fresh grant reads fresh");
    expect(r.grant.covers("career.live") && r.grant.covers("race.puppet") && !r.grant.covers("race.control"),
           "it covers what it names");
    expect(r.grant.log == "C:\\Users\\x\\session" && r.grant.room == "r1" && r.grant.nonce == NONCE,
           "it carries the session folder, the room and the nonce");
    r = read_grant(grant_json(NOW - 10, NOW + 3600, "[\"race.read\", \"race.control\"]"), NOW);
    expect(r.state == GrantState::fresh && !r.grant.covers("race.read") && r.grant.covers("race.control") &&
               has(r.why, "race.read"),
           "a name that is not session-scoped is ignored and named in the log");
    r = read_grant(grant_json(NOW - 10, NOW + 3600, "[]"), NOW);
    expect(r.state == GrantState::fresh && r.grant.capabilities.empty(), "a grant of nothing is fresh (the log path only)");
    expect(read_grant(std::string("{"), NOW).state == GrantState::unreadable, "broken JSON is unreadable");
    expect(read_grant(std::string("{\"schema\": 2}"), NOW).state == GrantState::other_schema, "schema 2 is another schema");
    expect(read_grant(std::string("{\"schema\": 1, \"nonce\": \"abc\", \"issued\": 1, \"expires\": 2}"), NOW).state ==
               GrantState::bad_nonce,
           "a short nonce is refused");
    expect(read_grant(grant_json(NOW, NOW, "[]"), NOW).state == GrantState::bad_window, "expires at issue: a bad window");
    expect(read_grant(grant_json(NOW - 10, NOW - 10 + GRANT_LIFE + GRANT_SKEW + 1, "[]"), NOW).state == GrantState::bad_window,
           "a window longer than 12 hours (and the skew) is not one the launcher writes");
    expect(read_grant(grant_json(NOW - 10, NOW - 10 + GRANT_LIFE, "[]"), NOW).state == GrantState::fresh,
           "a 12 hour window is fine");
    expect(read_grant(grant_json(NOW - 3600, NOW - 1, "[]"), NOW).state == GrantState::expired, "an expired grant is refused");
    expect(read_grant(grant_json(NOW + GRANT_SKEW + 5, NOW + 3600, "[]"), NOW).state == GrantState::ahead,
           "a grant written after the game started (beyond the skew) is refused");
    expect(read_grant(grant_json(NOW + GRANT_SKEW - 5, NOW + 3600, "[]"), NOW).state == GrantState::fresh,
           "a launcher clock a little ahead is fine");
    expect(
        read_grant(std::string("{\"schema\": 1, \"nonce\": \"" + NONCE + "\", \"issued\": \"1\", \"expires\": 2}"), NOW).state ==
            GrantState::bad_window,
        "times that are not integers are a bad window");
}

static void builds()
{
    using namespace f1m;
    auto *b = known_build(STEAM);
    expect(b && !std::strcmp(b->name, "Steam 1.11.0"), "Steam 1.11.0 is the known build");
    std::string upper = STEAM;
    for (auto &c : upper)
        if (c >= 'a' && c <= 'f')
            c = static_cast<char>(c - 'a' + 'A');
    expect(known_build(upper) != nullptr, "the SHA-256 compares in any case");
    std::string other = STEAM;
    other[63] = other[63] == '6' ? '7' : '6';
    expect(!known_build(other) && !known_build("") && !known_build(STEAM.substr(1)), "any other exe is unknown");
    auto *epic = known_build(EPIC);
    expect(epic && !std::strcmp(epic->name, "Epic 1.10.0"), "Epic 1.10.0 is a known build");
    expect(epic && epic->section_count == 2 && !std::strcmp(epic->sections[0].from, ".udata") &&
               !std::strcmp(epic->sections[0].to, ".srdata"),
           "its section names map onto the analysed ones");
    expect(known_build_names() == "Epic 1.10.0, Epic 1.11.0, Steam 1.11.0", "the log names the known builds");
}

static void build_rows()
{
    using namespace f1m;
    std::vector<uint8_t> text(4096, 0xcc), other(4096, 0xcc);
    const uint8_t fn[] = {0x48, 0x89, 0x54, 0x24, 0x10, 0x53, 0x57, 0x48, 0x83, 0xec, 0x48, 0x48, 0x8b, 0xf9};
    std::memcpy(text.data() + 64, fn, sizeof fn);
    auto id = [](const std::vector<RowResult> &rs, const char *row) -> const RowResult & {
        for (const auto &r : rs)
            if (r.id == row)
                return r;
        static RowResult none;
        return none;
    };
    const auto *steam = known_build(STEAM);
    const auto *epic = known_build(EPIC);
    auto on_steam = resolve_rows(*steam, {{".udata", text.data(), text.size(), 0x1000}});
    expect(id(on_steam, "ue.find_function_checked").why.empty() &&
               id(on_steam, "ue.find_function_checked").address == reinterpret_cast<uintptr_t>(text.data() + 64),
           "on Steam a row scans the section it names");
    auto steam_in_epic_name = resolve_rows(*steam, {{".srdata", text.data(), text.size(), 0x1000}});
    expect(has(id(steam_in_epic_name, "ue.find_function_checked").why, "no .udata section"),
           "on Steam a section under another name is not scanned");
    auto on_epic =
        resolve_rows(*epic, {{".srdata", text.data(), text.size(), 0x1000}, {".udata", other.data(), other.size(), 0x9000}});
    expect(id(on_epic, "ue.find_function_checked").why.empty(),
           "on Epic the analysed .udata is its .srdata, and its own .udata (a data section) is not scanned");
    auto miss = id(on_epic, "career.export");
    expect(has(miss.why, "does not resolve on this build") && !miss.address, "a row the build file lists as a miss says so");

    const uint8_t at[] = {0x40, 0x53, 0x48, 0x83};
    std::memcpy(text.data() + 200, at, sizeof at);
    SwoftyF1mRowOverride ov[] = {
        {{"ue.process_event", "func_start", nullptr, nullptr, 0, 0, 0, 0, "40 53 48 83", 0}, 0x1000 + 200},
        {{"ue.name_pool", "data", ".srdata", "AA BB CC DD", 0, 0, 0, 4, nullptr, 0}, 0}};
    SwoftyF1mSectionMap map[] = {{".udata", ".srdata"}};
    SwoftyF1mKnownBuild fake = {"x", "Test 1", map, 1, ov, 2, nullptr, 0, 0, 0};
    auto o = resolve_rows(fake, {{".srdata", text.data(), text.size(), 0x1000}});
    expect(id(o, "ue.process_event").why.empty() &&
               id(o, "ue.process_event").address == reinterpret_cast<uintptr_t>(text.data() + 200),
           "a row given as a target is checked at that image offset against its bytes");
    expect(has(id(o, "ue.name_pool").why, "no match"), "an override with its own pattern scans for it");
    text[201] = 0;
    o = resolve_rows(fake, {{".srdata", text.data(), text.size(), 0x1000}});
    expect(has(id(o, "ue.process_event").why, "not the ones it expects"),
           "the bytes at a given target must be the expected ones");

    const uint8_t mapped[] = {0x11, 0x22, 0x33, 0x44, 0x55, 0x66};
    std::memcpy(text.data() + 400, mapped, sizeof mapped);
    SwoftyF1mRowOverride analysed[] = {{{"ue.name_pool", "data", ".udata", "11 22 33 44 55 66", 0, 0, 0, 0, nullptr, 0}, 0}};
    SwoftyF1mKnownBuild renamed = {"y", "Test 2", map, 1, analysed, 1, nullptr, 0, 0, 0};
    o = resolve_rows(renamed, {{".srdata", text.data(), text.size(), 0x1000}, {".udata", other.data(), other.size(), 0x9000}});
    expect(id(o, "ue.name_pool").why.empty() && id(o, "ue.name_pool").address == reinterpret_cast<uintptr_t>(text.data() + 400),
           "an override's section is the analysed build's name, mapped onto this build's like every row's");

    const auto *epic111 = known_build(EPIC_111);
    std::vector<uint8_t> code(4096, 0xcc);
    const uint8_t thunk[] = {0xe9, 0x10, 0x20, 0x30, 0x40, 0x09, 0x3b, 0xc1, 0xbb, 0xac, 0xd9, 0xeb, 0x31};
    std::memcpy(code.data() + 128, thunk, sizeof thunk);
    auto on_epic111 = resolve_rows(*epic111, {{".rsrc", code.data(), code.size(), 0x1000}});
    expect(id(on_epic111, "career.export").why.empty() &&
               id(on_epic111, "career.export").address == reinterpret_cast<uintptr_t>(code.data() + 128),
           "on Epic 1.11.0 career.export's thunk is found in .rsrc, the analysed .udata");
    const uint8_t second_row[] = {0x49, 0x6b, 0xd6, 0x3c, 0x4c, 0x89, 0x7c, 0x24, 0x68, 0x8b, 0xc1, 0xf3, 0x48, 0x0f, 0x2a, 0xc0,
                                  0x48, 0x63, 0xc1, 0x4c, 0x69, 0xe8, 0x30, 0x05, 0x00, 0x00, 0xf3, 0x0f, 0x5c, 0xf8, 0x0f, 0x57,
                                  0xc0, 0x49, 0x63, 0xc0, 0x4c, 0x69, 0xf8, 0x30, 0x05, 0x00, 0x00, 0xf3, 0x0f, 0x5c, 0xdf, 0x49,
                                  0x81, 0xc5, 0x84, 0x8c, 0x00, 0x00, 0x4c, 0x03, 0xea, 0x49, 0x81, 0xc7, 0x84, 0x8c, 0x00, 0x00};
    std::memcpy(code.data() + 256, second_row, sizeof second_row);
    const std::vector<Section> sections = {{".rsrc", code.data(), code.size(), 0x1000}};
    auto writes = id(resolve_rows(*epic111, sections), "race.puppet.writes");
    expect(writes.why.empty() && writes.address == reinterpret_cast<uintptr_t>(code.data() + 256),
           "race.puppet.writes is found on Epic 1.11.0");
    writes = id(resolve_rows(*epic, sections), "race.puppet.writes");
    expect(has(writes.why, "not ported") && !writes.address, "and stays off on Epic 1.10.0, whatever its code holds");
}

static void rows()
{
    using namespace f1m;
    std::vector<uint8_t> text(4096, 0xcc), data(512, 0);
    const uint8_t once[] = {0x48, 0x8b, 0x05, 0x11, 0x22, 0x33, 0x44, 0xc3};
    std::memcpy(text.data() + 100, once, sizeof once);
    const uint8_t twice[] = {0x40, 0x53, 0x48, 0x83, 0xec, 0x20};
    std::memcpy(text.data() + 300, twice, sizeof twice);
    std::memcpy(text.data() + 900, twice, sizeof twice);
    std::vector<Section> secs = {{".text", text.data(), text.size()}, {".data", data.data(), data.size()}};
    const SwoftyF1mSiteRow rs[] = {
        {"a.once", "function", ".text", "48 8B 05 ?? ?? ?? ?? C3", SWOFTY_F1M_RESOLVE_ADDR, 0, 0, 0, nullptr, 0},
        {"a.twice", "function", ".text", "40 53 48 83 EC 20", SWOFTY_F1M_RESOLVE_ADDR, 0, 0, 0, nullptr, 0},
        {"a.none", "function", ".text", "DE AD BE EF", SWOFTY_F1M_RESOLVE_ADDR, 0, 0, 0, nullptr, 0},
        {"a.unfound", "function", ".text", nullptr, SWOFTY_F1M_RESOLVE_ADDR, 0, 0, 0, nullptr, 0},
        {"a.nosection", "data", ".rdata", "48 8B", SWOFTY_F1M_RESOLVE_ADDR, 0, 0, 0, nullptr, 0},
        {"a.anywhere", "data", nullptr, "48 8B 05 11", SWOFTY_F1M_RESOLVE_ADDR, 0, 0, 0, nullptr, 0},
        {"a.broken", "function", ".text", "zz", SWOFTY_F1M_RESOLVE_ADDR, 0, 0, 0, nullptr, 0},
    };
    auto out = resolve_rows(rs, sizeof rs / sizeof *rs, secs);
    expect(out.size() == 7, "one result per row");
    expect(out[0].why.empty() && out[0].address == reinterpret_cast<uintptr_t>(text.data() + 100),
           "a pattern with wildcards that matches once resolves to its address");
    expect(has(out[1].why, "2 matches"), "two matches do not resolve");
    expect(out[2].why == "no match on this build", "no match does not resolve");
    expect(has(out[3].why, "not found yet"), "a row with no signature is not found yet");
    expect(has(out[4].why, ".rdata"), "a row in a section the exe lacks names it");
    expect(out[5].why.empty(), "a row with no section searches every section");
    expect(has(out[6].why, "parse"), "a pattern that is not hex does not parse");
    auto db = resolve_rows(*known_build(STEAM), secs);
    bool none = db.size() == site_row_count();
    for (size_t i = 0; i < db.size(); i++)
        none = none && !db[i].why.empty() && (SWOFTY_F1M_SITE_ROWS[i].pattern || has(db[i].why, "not found yet"));
    expect(none, "no row of the shipped database resolves in an image that is not the game's");
}

static void table()
{
    using namespace f1m;
    const auto &defs = capability_defs();
    expect(defs.size() == 43,
           "forty-three capabilities (std-native 1.0, race.control.release_cards, race.rules.ers_limit, career.import_file, "
           "career.import_in_place, "
           "race.control.no_pause, "
           "race.control.practice_drivers, race.control.line_up, race.control.session_setup, "
           "race.control.start_tyres, race.control.practice_setups, race.puppet.writes, "
           "race.puppet.knowledge, race.puppet.feedback, race.puppet.events, "
           "race.puppet.replays, race.puppet.laps, race.puppet.start, race.puppet.weather, race.puppet.tyres, "
           "race.puppet.stints, race.puppet.restart_camera, "
           "track.ai_base, "
           "career.looks, career.guard, track.guard, "
           "heap.guard, sql.guard, track.entry, track.fallback, career.advance_lock, career.flow.after_save, string.guard, "
           "career.season_rollover and career.board_objectives)");
    auto *slots = capability_def("track.slots");
    expect(slots && !slots->needs_grant("list") && slots->rows.size() == 1 && slots->rows[0] == "track.slots.enum_params",
           "track.slots: no grant, its one row and none of the game's");
    expect(loader_applied("track.slots") && !loader_applied("race.read"), "the loader applies track.slots");
    auto *live = capability_def("career.live");
    expect(live && live->needs_grant("import") && live->needs_grant("load_slot") && !live->needs_grant("export"),
           "career.live: import and load_slot need the grant, export does not");
    auto *file = capability_def("career.import_file");
    expect(file && file->needs_grant("import") &&
               std::all_of(
                   live->rows.begin(), live->rows.end(),
                   [&](const std::string &r) { return std::find(file->rows.begin(), file->rows.end(), r) != file->rows.end(); }),
           "career.import_file: needs the grant, and every row of career.live");
    auto *puppet = capability_def("race.puppet");
    expect(puppet && puppet->needs_grant("anything"), "race.puppet: every method needs the grant");
    auto *read = capability_def("race.read");
    expect(read && !read->needs_grant("frame") && read->rows.size() == 11 && read->rows[0] == "ue.guobjectarray",
           "race.read: no grant, the game's rows then its own");

    std::string why;
    TableInputs in;
    in.arm = *parse_arm(arm_json("[\"career.live\", \"race.read\"]", "{\"swofty.mp\": [\"career.live\", \"race.read\"]}"), &why);
    in.row_missing = [](const std::string &) { return std::string(); };
    CapabilityTable t;
    t.compute(in);
    expect(t.status("race.read").reason == "build" && t.status("game").reason == "build",
           "an unknown build: every capability is unavailable: build");
    in.build = "Steam 1.11.0";
    in.conflict = "F1M24OnlineNative";
    t.compute(in);
    expect(t.status("career.live").reason == "conflicting mod F1M24OnlineNative", "a conflict: unavailable: conflicting mod");
    in.conflict.clear();
    t.compute(in);
    expect(t.status("race.read").ok() && t.status("career.live").ok() && t.status("game").ok(),
           "armed with every row resolved: ok");
    expect(has(t.status("race.puppet").reason, "not armed"), "a capability no addon asked for is not armed");
    expect(has(t.status("nope").reason, "unknown capability"), "an unknown name is unavailable");
    in.held["race.read"] = "held back";
    t.compute(in);
    expect(t.status("race.read").reason == "held back" && t.status("career.live").ok(),
           "a held one stays off with every row resolved, and it alone");
    in.held.clear();
    in.row_missing = [](const std::string &row) { return row == "ue.guobjectarray" ? std::string() : std::string("x"); };
    t.compute(in);
    expect(t.status("race.read").reason == "ue.name_pool", "the first row that does not resolve is the reason");

    in.row_missing = [](const std::string &) { return std::string(); };
    in.arm = *parse_arm(arm_json("[\"career.live\", \"race.read\", \"race.puppet\"]",
                                 "{\"swofty.mp\": [\"career.live\", \"race.puppet\"], \"swofty.hud\": [\"race.read\"]}"),
                        &why);
    t.compute(in);
    std::string mp = "swofty.mp", hud = "swofty.hud", none;
    Grant g;
    g.capabilities = {"career.live"};
    expect(t.check_call("race.read", "frame", in.arm, &hud, nullptr).ok(), "an addon that listed race.read may read");
    auto s = t.check_call("race.read", "frame", in.arm, &mp, nullptr);
    expect(s.code == Code::refused && has(s.reason, "swofty.mp did not list race.read"),
           "an addon that did not list it is refused");
    expect(t.check_call("race.read", "frame", in.arm, &none, nullptr).code == Code::refused, "a call naming no addon is refused");
    expect(t.check_call("career.live", "export", in.arm, &mp, nullptr).ok(), "career.live.export needs no grant");
    s = t.check_call("career.live", "import", in.arm, &mp, nullptr);
    expect(s.code == Code::refused && has(s.reason, "session grant"), "career.live.import without a grant is refused");
    expect(t.check_call("career.live", "import", in.arm, &mp, &g).ok(), "career.live.import with the grant may run");
    expect(t.check_call("race.puppet", "begin", in.arm, &mp, &g).code == Code::refused,
           "a grant of career.live does not cover race.puppet");
    expect(t.check_call("race.puppet", "begin", in.arm, nullptr, nullptr).code == Code::refused,
           "a plugin's session-scoped call needs the grant too");
    expect(t.check_call("race.control", "command", in.arm, nullptr, &g).code == Code::unavailable,
           "an unavailable capability answers its status before any check");

    swofty::json::Error err;
    const swofty::json::Value j = swofty::json::parse(t.json(), &err);
    expect(err.ok() && j["race.read"].as_string() == "ok" && has(j["race.control"].as_string(), "unavailable: not armed"),
           "the table as JSON: name to status text");

    in.arm = *parse_arm(arm_json("[\"track.slots\"]", "{\"swofty.tracks\": [\"track.slots\"]}"), &why);
    in.loader.clear();
    t.compute(in);
    expect(has(t.status("track.slots").reason, "the loader did not apply it"), "track.slots with no word from the loader");
    in.loader["track.slots"] = "unavailable: track_slots: entry 0 (Autopolis): id 28 is outside 29..127";
    t.compute(in);
    expect(t.status("track.slots").reason == "track_slots: entry 0 (Autopolis): id 28 is outside 29..127",
           "track.slots: the loader's reason");
    in.loader["track.slots"] = "ok";
    t.compute(in);
    expect(t.status("track.slots").ok(), "track.slots: ok when the loader says so and its row resolves");
    in.row_missing = [](const std::string &row) { return row == "track.slots.enum_params" ? std::string("x") : std::string(); };
    t.compute(in);
    expect(t.status("track.slots").reason == "track.slots.enum_params", "track.slots: its row first");
    in.row_missing = [](const std::string &) { return std::string(); };
    in.conflict = "F1M24OnlineNative";
    t.compute(in);
    expect(has(t.status("track.slots").reason, "conflicting mod"), "track.slots: a conflict first");
}

static void on_demand()
{
    using namespace f1m;
    TableInputs in;
    std::string why;
    in.build = "Steam 1.11.0";
    in.arm = *parse_arm(arm_json("[\"api\", \"track.guard\"]", "{}"), &why);
    in.row_missing = [](const std::string &row) { return row == "race.sim_step" ? std::string("x") : std::string(); };
    CapabilityTable t;
    t.compute(in);
    expect(has(t.offered("race.read").reason, "not armed"), "the api name alone changes nothing without on_demand");
    in.on_demand = true;
    t.compute(in);
    expect(t.offered("race.read").ok() && t.offered("game").ok() && t.offered("career.flow").ok(),
           "with the api every capability this build has is offered");
    expect(!t.status("race.read").ok() && !t.status("game").ok() && t.status("track.guard").ok(),
           "and only what the launcher armed is in use");
    expect(t.offered("race.puppet").reason == "race.sim_step", "one whose row does not resolve is not offered");
    for (const char *c :
         {"career.looks", "race.rules", "race.rules.ers_limit", "track.ai_base", "track.slots", "heap.guard", "career.guard"})
        expect(has(t.offered(c).reason, "not armed") && !demandable(c), "one that follows the launcher's files is not offered");
    expect(has(t.json(), "\"race.read\":\"ok\""), "the hello tells what is offered");
    expect(t.use("race.control.no_pause") && t.status("race.control").ok() && t.status("race.control.line_up").ok() &&
               t.status("game").ok(),
           "a use takes the capability, those that come with it, and game");
    expect(!t.status("race.read").ok() && !t.use("race.control"), "and no other; a second use changes nothing");
    expect(t.use("race.puppet") && t.status("race.puppet").reason == "race.sim_step",
           "what is not offered stays off, and says why");
    t.set_unavailable("race.read", "hook X: no");
    expect(t.offered("race.read").reason == "hook X: no", "one a hook turned off is not offered again");
    in.row_missing = [](const std::string &) { return std::string(); };
    t.recheck(in);
    expect(t.status("race.puppet").ok() && t.offered("race.puppet").ok(), "a row that resolves late brings it back, in use");
    expect(t.offered("race.read").reason == "hook X: no", "and not one a hook turned off");
    expect(capability_of_event("race.tick") == "race.read" && capability_of_event("day_advanced") == "career.flow" &&
               capability_of_event("state_changed") == "game" && capability_of_event("swofty.mp.said").empty(),
           "the events and the capabilities that send them");
    expect(!needs_game(in.arm), "the api alone needs nothing of the game at the start");
}

static void plugin_files()
{
    using namespace f1m;
    std::string why;
    expect(!parse_plugins("{\"schema\": 2}", &why) && !parse_plugins("[", &why), "another schema or no JSON: no plugins");
    expect(!parse_plugins("{\"schema\":1,\"plugins\":[{\"file\":\"../x.dll\",\"addon\":\"a\"}]}", &why),
           "a plugin's file is a name, never a path");
    auto f = parse_plugins("{\"schema\":1,\"plugins\":[{\"file\":\"000-a.b-0.dll\",\"addon\":\"a.b\",\"name\":\"A\",\"version\":"
                           "\"1.0.0\",\"dir\":\"d\","
                           "\"data\":\"e\",\"options\":{\"on\":true,\"n\":3,\"t\":\"x\"}}],\"tracks\":[{\"id\":31,\"enum\":"
                           "\"Swofty31\",\"key\":\"a.b/q\","
                           "\"addon\":\"a.b\",\"version\":\"1.0.0\",\"name\":\"Q\",\"hash\":\"00\"},{\"id\":30,\"enum\":"
                           "\"Swofty30\",\"key\":\"a.b/p\"},"
                           "{\"id\":40,\"enum\":\"Swofty40\",\"key\":\"a.b/r\"}]}",
                           &why);
    expect(f && f->plugins.size() == 1 && f->tracks.size() == 3, "plugins.json reads");
    if (!f)
        return;
    check::TempDir dir{"plugins"};
    f->plugins[0].data = utf8(dir.path / "data");
    Plugins ps;
    ps.set(std::move(*f), {{"Swofty31", 31}, {"Swofty30", 30}});
    expect(ps.tracks().size() == 2 && ps.tracks()[0].id == 30 && !std::strcmp(ps.tracks()[1].key, "a.b/q"),
           "the tracks are those the game took, by id");
    const Plugin *p = ps.named("000-a.b-0.dll");
    expect(p && !ps.named("other.dll"), "a DLL the launcher did not list has no entry");
    if (!p)
        return;
    ps.loaded(p, 0x1000, 0x2000);
    expect(ps.at(0x1000) == p && ps.at(0x1fff) == p && !ps.at(0x2000) && !ps.at(0xfff), "a call is told by its return address");
    ps.unloaded(p);
    expect(!ps.at(0x1000), "and not once the plugin is gone");

    for (const char *bad : {"../x", "a/../../x", "/etc/x", "C:/x", "a\\b", "a/.. /x", "x.", "", "a//b"})
        expect(storage_write(*p, bad, "1", 1, false).code == Code::refused, "a path outside the data folder is refused");
    expect(storage_write(*p, "a/b.json", "one", 3, false).ok() && storage_write(*p, "a/b.json", "two", 3, false).ok() &&
               storage_write(*p, "a/b.json", "!", 1, true).ok(),
           "write replaces and append adds");
    char buf[2];
    size_t len = 0;
    expect(storage_read(*p, "a/b.json", buf, sizeof buf, &len).ok() && len == 4 && buf[0] == 't' && buf[1] == 'w',
           "read gives what fits and the whole size");
    std::string names;
    expect(storage_list(*p, "", &names).ok() && names == "a/\n" && storage_list(*p, "a", &names).ok() && names == "b.json\n",
           "list names files, and folders with a slash");
    expect(storage_remove(*p, "a/b.json").ok() && !storage_remove(*p, "a/b.json").ok() &&
               !storage_read(*p, "a/b.json", buf, 2, &len).ok(),
           "remove");
}

static void queue()
{
    using namespace f1m;
    GameQueue q;
    auto s = q.post([] {});
    expect(s.code == Code::unavailable && s.reason == "engine.tick",
           "the queue is off until the tick hook: unavailable: engine.tick");
    q.set_available(true);
    std::vector<int> order;
    expect(q.post([&] { order.push_back(1); }).ok() && q.post([&] { order.push_back(2); }).ok() &&
               q.post([&] { order.push_back(3); }).ok(),
           "with the tick hook in, posts queue");
    expect(q.post(nullptr).code == Code::refused, "no job is refused");
    expect(q.drain(2) == 2 && q.pending() == 1, "a drain runs at most what it is told");
    expect(q.drain() == 1 && order == std::vector<int>({1, 2, 3}), "jobs run oldest first");
    q.set_available(false, "engine.tick (unhooked)");
    expect(q.post([] {}).reason == "engine.tick (unhooked)", "off again with its reason");
    expect(game_queue().post([] {}).code == Code::unavailable, "the core's queue starts off");
}

static void websocket()
{
    using namespace f1m::ws;
    auto d = sha1("abc");
    expect(base64(d.data(), d.size()) == "qZk+NkcGgWq6PiVxeFDCbJzQ2J0=", "sha1 of abc");
    auto e = sha1("");
    expect(base64(e.data(), e.size()) == "2jmj7l5rSw0yVb/vlWAYkK/YBwk=", "sha1 of nothing");
    std::string long_text(1000, 'x');
    auto l = sha1(long_text);
    expect(base64(l.data(), l.size()).size() == 28, "sha1 of a long text is 20 bytes");
    const uint8_t b[] = {'f', 'o', 'o', 'b', 'a', 'r'};
    expect(base64(b, 1) == "Zg==" && base64(b, 2) == "Zm8=" && base64(b, 3) == "Zm9v" && base64(b, 6) == "Zm9vYmFy",
           "base64 pads as RFC 4648");
    expect(accept_key("dGhlIHNhbXBsZSBub25jZQ==") == "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=", "the RFC 6455 accept key example");

    Request r;
    std::string req = "GET /swofty/std/hello?x=1 HTTP/1.1\r\nHost: 127.0.0.1\r\nupgrade: WebSocket\r\n"
                      "Connection: keep-alive, Upgrade\r\nSec-WebSocket-Key:  abc== \r\n\r\nrest";
    long used = parse_request(req, r);
    expect(used == static_cast<long>(req.size() - 4), "a request head parses up to its blank line");
    expect(r.method == "GET" && r.path() == "/swofty/std/hello" && r.header("UPGRADE") == "WebSocket" &&
               r.header("sec-websocket-key") == "abc==",
           "method, path without the query and headers in any case");
    expect(has_token(r.header("Connection"), "upgrade") && !has_token(r.header("Connection"), "close"),
           "a token in a comma list");
    expect(parse_request("GET / HTTP/1.1\r\nHost: x\r\n", r) == 0, "an unfinished head waits");
    expect(parse_request("GARBAGE\r\n\r\n", r) == -1, "a head with no target is malformed");
    expect(parse_request("GET / FTP/1.0\r\n\r\n", r) == -1, "not HTTP/1 is malformed");
    expect(parse_request("GET / HTTP/1.1\r\nno colon\r\n\r\n", r) == -1, "a header with no colon is malformed");
    expect(parse_request(std::string(20000, 'a'), r) == -1, "a head longer than the cap is malformed");

    expect(browser_origin("http://evil.example") && browser_origin("HTTPS://x") && browser_origin("https://127.0.0.1"),
           "http and https origins are web pages");
    expect(!browser_origin("http://127.0.0.1") && !browser_origin(" http://127.0.0.1:3000") &&
               !browser_origin("http://localhost") && !browser_origin("HTTP://LOCALHOST:8080") &&
               !browser_origin("http://[::1]:5") && loopback_origin("http://[::1]"),
           "the game's own loopback origins are not");
    expect(browser_origin("http://127.0.0.1.evil.example") && browser_origin("http://localhost@evil.example") &&
               browser_origin("http://127.0.0.1:80/x") && browser_origin("http://127.0.0.1:") && browser_origin("http://[::1") &&
               browser_origin("http://127.0.0.2") && !loopback_origin("https://localhost"),
           "look-alike and non-loopback hosts stay web pages");
    expect(!browser_origin("") && !browser_origin("coui://uiresources") && !browser_origin("file://"),
           "no origin, coui and file are not");
    expect(browser_origin("null") && browser_origin(" NULL") && browser_origin("chrome-extension://abc") &&
               browser_origin("moz-extension://abc"),
           "null and a browser extension's origins are a browser's");

    Frame f;
    std::string small = encode_masked(TEXT, "hello", 0x01020304);
    expect(decode(small, f, true, 1024) == static_cast<long>(small.size()) && f.payload == "hello" && f.opcode == TEXT && f.fin,
           "a masked frame round-trips");
    std::string mid(300, 'm'), big(70000, 'b');
    std::string fm = encode_masked(BINARY, mid, 0xdeadbeef), fb = encode(TEXT, big);
    expect(decode(fm, f, true, 1 << 20) == static_cast<long>(fm.size()) && f.payload == mid, "a 16-bit length round-trips");
    expect(decode(fb, f, false, 1 << 20) == static_cast<long>(fb.size()) && f.payload == big, "a 64-bit length round-trips");
    expect(decode(fb.substr(0, 9), f, false, 1 << 20) == 0 && decode(fb.substr(0, 100), f, false, 1 << 20) == 0,
           "a partial frame waits");
    expect(decode(fb, f, false, 1000) == -1, "a payload over the cap is an error");
    expect(decode(encode(TEXT, "x"), f, true, 1024) == -1, "an unmasked client frame is an error");
    std::string reserved = encode(TEXT, "x");
    reserved[0] = static_cast<char>(reserved[0] | 0x40);
    expect(decode(reserved, f, false, 1024) == -1, "reserved bits are an error");
    expect(decode(encode(PING, std::string(126, 'p')), f, false, 1024) == -1, "a control frame over 125 bytes is an error");
    expect(decode(encode(PING, "p", false), f, false, 1024) == -1, "a fragmented control frame is an error");
    std::string op3 = encode(TEXT, "x");
    op3[0] = static_cast<char>(0x83);
    expect(decode(op3, f, false, 1024) == -1, "a reserved opcode is an error");
    std::string part = encode(TEXT, "ab", false);
    expect(decode(part, f, false, 1024) > 0 && !f.fin, "a first fragment reads with fin clear");
}

static void conflicts()
{
    using namespace f1m;
    check::TempDir t("conflicts");
    auto exe_dir = t.path / "F1Manager24" / "Binaries" / "Win64";
    auto paks = t.path / "F1Manager24" / "Content" / "Paks";
    std::filesystem::create_directories(exe_dir);
    std::filesystem::create_directories(paks);
    auto never = [](uint16_t) { return false; };
    expect(find_conflict(exe_dir, paks, never, 47624).name.empty(), "a clean game has no conflict");

    std::string index =
        std::string(1000, '\0') + "../../../F1Manager24/Content/project/mods/Multiplayer/index.js" + std::string(64, '\0');
    check::write(paks / "pakchunk0-Windows.pak", index);
    check::write(paks / "zzzz_swofty_mods_P.pak", index);
    expect(find_conflict(exe_dir, paks, never, 47624).name.empty(), "the game's own paks and ours are not scanned");
    check::write(paks / "~mods" / "other.pak", std::string(4000, 'x'));
    expect(find_conflict(exe_dir, paks, never, 47624).name.empty(), "a pak without the modules is no conflict");
    check::write(paks / "~mods" / "f1mp_P.pak", index);
    auto c = find_conflict(exe_dir, paks, never, 47624);
    expect(c.name == "F1M24OnlineNative" && has(c.where, "f1mp_P.pak"),
           "a pak with project/mods/Multiplayer/ is the community mod");
    std::filesystem::remove(paks / "~mods" / "f1mp_P.pak");

    std::filesystem::create_directories(exe_dir / "ue4ss" / "Mods" / "F1M24OnlineNative");
    c = find_conflict(exe_dir, paks, never, 47624);
    expect(c.name == "F1M24OnlineNative" && c.where == "ue4ss/Mods/F1M24OnlineNative", "its UE4SS mod folder is a conflict");
    std::filesystem::remove_all(exe_dir / "ue4ss");

    uint16_t asked = 0;
    c = find_conflict(
        exe_dir, paks,
        [&](uint16_t p) {
            asked = p;
            return true;
        },
        47700);
    expect(c.name == "F1M24OnlineNative" && asked == 47700 && has(c.where, "127.0.0.1:47700"),
           "its server answering on the loopback is a conflict");

    expect(find_ue4ss(exe_dir).name.empty(), "a clean game has no UE4SS");
    check::write(exe_dir / "dwmapi.dll", "x");
    expect(find_ue4ss(exe_dir).name.empty(), "dwmapi.dll alone is not UE4SS");
    std::filesystem::create_directories(exe_dir / "ue4ss");
    c = find_ue4ss(exe_dir);
    expect(c.name == "UE4SS" && c.where == "dwmapi.dll and ue4ss/", "dwmapi.dll with the ue4ss folder is UE4SS");
    std::filesystem::remove(exe_dir / "dwmapi.dll");
    expect(find_ue4ss(exe_dir).name.empty(), "the ue4ss folder alone is not UE4SS");
    check::write(exe_dir / "ue4ss" / "UE4SS.dll", "x");
    expect(find_ue4ss(exe_dir).where == "ue4ss/UE4SS.dll", "UE4SS.dll in the folder is UE4SS");
    std::filesystem::remove_all(exe_dir / "ue4ss");
    check::write(exe_dir / "UE4SS.dll", "x");
    expect(find_ue4ss(exe_dir).where == "UE4SS.dll", "UE4SS.dll next to the exe is UE4SS");
    expect(find_conflict(exe_dir, paks, never, 47624).name.empty(), "UE4SS is not the community mod");
    std::filesystem::remove(exe_dir / "UE4SS.dll");

    ::unsetenv("F1MP_BRIDGE_PORT");
    expect(community_port() == 47624, "the community port defaults to 47624");
    ::setenv("F1MP_BRIDGE_PORT", "47999", 1);
    expect(community_port() == 47999, "F1MP_BRIDGE_PORT moves it");
    ::setenv("F1MP_BRIDGE_PORT", "nope", 1);
    expect(community_port() == 47624, "a bad F1MP_BRIDGE_PORT is ignored");
    ::unsetenv("F1MP_BRIDGE_PORT");
}

struct Game {
    check::TempDir dir{"core"};
    f1m::Env env;
    Game(const std::string &sha)
    {
        env.exe = dir.path / "F1Manager24" / "Binaries" / "Win64" / "F1Manager24.exe";
        env.native_dir = env.exe.parent_path() / "swofty" / "native";
        env.paks_dir = dir.path / "F1Manager24" / "Content" / "Paks";
        env.saved_dir = dir.path / "Saved";
        env.exe_sha256 = sha;
        env.now = NOW;
        env.port_answers = [](uint16_t) { return false; };
        env.loader_log = "armed: career.live\nhashed the exe";
        env.bridge = false;
        std::filesystem::create_directories(env.native_dir);
        std::filesystem::create_directories(env.paks_dir);
    }
};

static std::string json_path(const std::filesystem::path &p)
{
    std::string out;
    for (char c : f1m::utf8(p)) {
        if (c == '\\' || c == '"')
            out.push_back('\\');
        out.push_back(c);
    }
    return out;
}

struct Answer {
    bool called = false;
    f1m::Status status;
    std::string result;
};

static f1m::Reply catcher(Answer &a)
{
    return [&a](const f1m::Status &s, const std::string &r) {
        a.called = true;
        a.status = s;
        a.result = r;
    };
}

static void serve_echo(const char *method, const char *args, SwoftyF1mDoneFn done, void *call, void *user)
{
    std::string out = std::string("{\"method\":\"") + method + "\",\"args\":" + args +
                      ",\"user\":" + std::to_string(*static_cast<int *>(user)) + "}";
    done(SwoftyF1mStatus{SWOFTY_F1M_OK, "ok"}, out.data(), out.size(), call);
}

static void serve_text(const char *, const char *, SwoftyF1mDoneFn done, void *call, void *)
{
    done(SwoftyF1mStatus{SWOFTY_F1M_FAILED, "nope"}, "plain words", 11, call);
}

// ui-orders.test.mjs has the page's side of the same press.
static void order_events()
{
    using namespace f1m;
    using ws_client::json;
    const auto press = json("{\"car\": 4, \"command\": \"setup_submit\", \"args\": {}, \"at\": 1766450000123}");
    const auto said = json(order_event(4, "car_setup", "{\"fuel\":12.5}", press["at"]));
    expect(said["car"].as_int() == 4 && said["command"].as_string() == "car_setup" && said["args"]["fuel"].as_double() == 12.5,
           "a confirmed set-up leaves as the car_setup that says all of it");
    expect(said["at"].is_int() && said["at"].as_int() == 1766450000123, "with the time of its press");
    expect(!json(order_event(4, "car_setup", "{}", press["none"])).find("at"), "and none where the page gave none");
}

static void core_start()
{
    using namespace f1m;
    {
        Game g("ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff");
        check::write(g.env.native_dir / "arm.json", arm_json("[\"race.read\"]", "{\"a\": [\"race.read\"]}"));
        Core c;
        expect(c.start(g.env) == 0, "the core starts on an unknown build");
        bool all_build = true;
        for (const auto &[n, s] : c.table().all())
            all_build = all_build && s.code == Code::unavailable && s.reason == "build";
        expect(all_build, "on an unknown build every capability is unavailable: build");
        auto lines = check::read(g.env.saved_dir / "Swofty" / "native.log");
        expect(has(lines, "loader: armed: career.live") && has(lines, "loader: hashed the exe"),
               "the loader's lines head the log");
        expect(has(lines, "build: unknown") && has(lines, "capability race.read: unavailable: build"),
               "the log says the build is unknown and each capability's status");
        expect(has(c.hello_json(), "\"build\":\"unknown\""), "the hello says the build is unknown");
        c.stop();
        f1m::log().close();
    }
    for (const char *ers_limit : {"", "0", "off"}) {
        Game g(STEAM);
        check::write(g.env.native_dir / "arm.json", arm_json("[\"race.rules\"]", "{\"swofty.std.career\": [\"race.rules\"]}"));
        g.env.ers_limit_env = ers_limit;
        Core c;
        c.start(g.env);
        swofty::json::Error err;
        const swofty::json::Value hello = swofty::json::parse(c.hello_json(), &err);
        expect(err.ok() && hello["capabilities"]["race.rules.ers_limit"].as_string() ==
                               (*ers_limit ? "unavailable: SWOFTY_F1M_ERS_LIMIT turns it off" : "unavailable: ue.guobjectarray"),
               "the environment leaves the ERS penalties to the game");
        expect(hello["capabilities"]["race.rules"].as_string() == "unavailable: ue.guobjectarray",
               "and nothing else of the rules");
        c.stop();
        f1m::log().close();
    }
    for (const char *release_cards : {"", "0", "off"}) {
        Game g(STEAM);
        check::write(g.env.native_dir / "arm.json", arm_json("[\"race.control\"]", "{\"swofty.mp\": [\"race.control\"]}"));
        g.env.release_cards_env = release_cards;
        Core c;
        c.start(g.env);
        const std::string said =
            *release_cards ? "unavailable: SWOFTY_F1M_RELEASE_CARDS turns it off" : "unavailable: ue.guobjectarray";
        swofty::json::Error err;
        const swofty::json::Value hello = swofty::json::parse(c.hello_json(), &err);
        expect(err.ok() && hello["capabilities"]["race.control.release_cards"].as_string() == said,
               "the environment leaves the pit cards to the game");
        expect(hello["capabilities"]["race.control.practice_setups"].as_string() == "unavailable: ue.guobjectarray",
               "and nothing else of race.control");
        expect(has(check::read(g.env.saved_dir / "Swofty" / "native.log"), "capability race.control.release_cards: " + said),
               "the log has one line that says why it is off");
        c.stop();
        f1m::log().close();
    }
    for (const char *replays : {"", "0", "off"}) {
        Game g(STEAM);
        check::write(g.env.native_dir / "arm.json",
                     arm_json("[\"race.control\", \"race.puppet\"]", "{\"swofty.mp\": [\"race.control\", \"race.puppet\"]}"));
        g.env.replays_env = g.env.messages_env = replays;
        Core c;
        c.start(g.env);
        swofty::json::Error err;
        const swofty::json::Value hello = swofty::json::parse(c.hello_json(), &err);
        expect(err.ok() && hello["capabilities"]["race.control"].as_string() == "unavailable: ue.guobjectarray" &&
                   hello["capabilities"]["race.control.session_setup"].as_string() == "unavailable: ue.guobjectarray",
               "a room is told that another player's car can be set up between runs wherever its addresses are found");
        expect(hello["capabilities"]["race.puppet.knowledge"].as_string() == "unavailable: ue.guobjectarray",
               "and that a guest's game shows what practice taught its cars");
        expect(hello["capabilities"]["race.puppet.feedback"].as_string() == "unavailable: ue.guobjectarray",
               "and what their drivers say of the set-ups");
        expect(hello["capabilities"]["race.puppet.laps"].as_string() == "unavailable: ue.guobjectarray",
               "and the wear of their finished laps");
        expect(hello["capabilities"]["race.puppet.replays"].as_string() ==
                   (*replays ? "unavailable: SWOFTY_F1M_REPLAYS turns it off" : "unavailable: ue.guobjectarray"),
               "the environment turns the shared replays off");
        expect(has(check::read(c.log_path()), "SWOFTY_F1M_MESSAGES") == (*replays != 0), "and the messages, and the log says so");
        c.stop();
        f1m::log().close();
    }
    for (const char *render_check : {"", "0", "off"}) {
        Game g(STEAM);
        check::write(g.env.native_dir / "arm.json", arm_json("[\"race.read\"]", "{\"a\": [\"race.read\"]}"));
        g.env.render_check_env = render_check;
        Core c;
        c.start(g.env);
        expect(live().render_check_allowed() == !*render_check, "the environment switches the render data check off");
        expect(has(check::read(c.log_path()), "render data check: off, SWOFTY_F1M_RENDER_CHECK") == (*render_check != 0),
               "and the log says so");
        c.stop();
        f1m::log().close();
    }
    {
        Game g(STEAM);
        check::write(
            g.env.native_dir / "arm.json",
            arm_json("[\"race.read\", \"career.live\"]", "{\"swofty.mp\": [\"career.live\"], \"swofty.hud\": [\"race.read\"]}"));
        g.env.track_slots = "ok";
        g.env.track_slot_list = {{"Autopolis", 29}, {"Jerez", 30}};
        auto session = g.dir.path / "session folder";
        check::write(g.env.native_dir / "session.json",
                     grant_json(NOW - 5, NOW + 3600, "[\"career.live\"]", ", \"log\": \"" + json_path(session) + "\""));
        check::write(session / "native.log", "the run before");
        Core c;
        c.start(g.env);
        expect(c.status("race.read").reason == "ue.guobjectarray",
               "on Steam 1.11.0 with no image to scan: unavailable: ue.guobjectarray");
        expect(c.status("race.puppet").reason.find("not armed") != std::string::npos, "an unarmed capability says so");
        expect(c.grant() && c.grant()->covers("career.live"), "the session grant is read");
        expect(c.log_path() == session / "native.log", "with a session folder named, the log goes there");
        expect(check::read(session / "native.1.log") == "the run before", "the run before is kept as native.1.log");
        auto lines = check::read(session / "native.log");
        expect(has(lines, "build: Steam 1.11.0") && has(lines, "rows: 0 of " + std::to_string(site_row_count()) + " resolve") &&
                   has(lines, "ue.guobjectarray: the exe has no .udata section") && has(lines, "granted career.live"),
               "the log has the build, the rows and why each does not resolve, and the grant");
        expect(has(lines, "game thread queue: unavailable: ue.guobjectarray"), "the log says the queue is off and why");
        expect(has(lines, "track.slots (the loader, before the game started): ok; ERaceTrack gained Autopolis=29, Jerez=30"),
               "the log says what the loader did for track.slots");
        expect(c.track_slots().size() == 2 && c.track_slots()[1].name == "Jerez" && c.track_slots()[1].id == 30,
               "the core keeps the names the loader added");

        swofty::json::Error err;
        const swofty::json::Value hello = swofty::json::parse(c.hello_json(), &err);
        expect(err.ok() && hello["name"].as_string() == "swofty-std-native" && hello["build"].as_string() == "Steam 1.11.0" &&
                   hello["api"].as_int() == SWOFTY_F1M_API_VERSION &&
                   hello["capabilities"]["race.read"].as_string() == "unavailable: ue.guobjectarray" &&
                   hello["session"]["state"].as_string() == "fresh" &&
                   hello["session"]["capabilities"][0].as_string() == "career.live",
               "the hello: name, build, api, capability table and session");
        expect(hello["capabilities"]["race.control.no_pause"].is_string(),
               "the hello tells whether a list of layers that do not pause is safe to give");
        expect(hello["import_args"].size() == 2 && hello["import_args"][0].as_string() == "career" &&
                   hello["import_args"][1].as_string() == "own",
               "the hello lists what the imports take besides the image");
        expect(!hello["advance_args"].is_array() && hello["capabilities"]["career.flow.after_save"].is_string(),
               "and no after_save where the game's autosaves cannot be told");
        expect(hello["stands"].as_bool(), "the hello tells that a guest can stop with the host's session");
        expect(hello["track_slots"].is_array() && hello["track_slots"].size() == 0,
               "the hello lists no track names while track.slots is not ok");

        Answer a;
        c.dispatch({1, "swofty.mp", "", "capabilities", "null"}, catcher(a));
        expect(a.called && a.status.ok() && has(a.result, "swofty-std-native"),
               "the core's capabilities method answers the hello");
        a = {};
        c.dispatch({2, "swofty.mp", "", "explode", "null"}, catcher(a));
        expect(a.status.code == Code::refused, "an unknown core method is refused");
        a = {};
        c.dispatch({3, "swofty.hud", "race.read", "frame", "null"}, catcher(a));
        expect(a.status.code == Code::unavailable && a.status.reason == "ue.guobjectarray",
               "a call answers the capability's status first");
        a = {};
        c.dispatch({4, ROOM_ADDON, "race.puppet", "begin", "null"}, catcher(a));
        expect(a.status.code == Code::unavailable, "an unarmed capability's call is unavailable");

        int user = 7;
        expect(c.serve("swofty.mp", serve_echo, &user).ok(), "a plugin serves a name");
        expect(c.serve("swofty.mp", serve_echo, &user).code == Code::refused, "a name is served once");
        expect(c.serve("", serve_echo, &user).code == Code::refused && c.serve("x", nullptr, &user).code == Code::refused,
               "a service needs a name and a function");
        a = {};
        c.dispatch({5, "swofty.hud", "plugin:swofty.mp", "ping", "{\"n\":1}"}, catcher(a));
        expect(a.called && a.status.ok() && a.result == "{\"method\":\"ping\",\"args\":{\"n\":1},\"user\":7}",
               "a call to plugin:<name> reaches its service and answers its JSON");
        expect(c.serve("text", serve_text, nullptr).ok(), "a second service");
        a = {};
        c.dispatch({6, "swofty.hud", "plugin:text", "x", "null"}, catcher(a));
        expect(a.status.code == Code::failed && a.status.reason == "nope" && a.result == "\"plain words\"",
               "a result that is not JSON goes back as a JSON string");
        a = {};
        c.dispatch({7, "swofty.hud", "plugin:missing", "x", "null"}, catcher(a));
        expect(a.status.code == Code::unavailable && has(a.status.reason, "no plugin serves missing"),
               "an unserved name is unavailable");
        size_t dropped = c.unserve_where([](void *fn) { return fn == reinterpret_cast<void *>(serve_text); });
        expect(dropped == 1 && c.unserve("text").code == Code::refused && c.unserve("swofty.mp").ok(),
               "a plugin's services drop when it unloads");
        expect(c.emit("x", "{}").code == Code::unavailable, "with the bridge off an event is unavailable: bridge");
        a = {};
        c.dispatch({8, "swofty.mp", "", "serve", "{\"name\":\"swofty.mp2\",\"nonce\":\"" + NONCE + "\"}"}, catcher(a));
        expect(a.status.code == Code::refused && has(a.status.reason, "bridge connection"), "serve is for a bridge connection");
        c.stop();
        f1m::log().close();
    }
    {
        Game g(STEAM);
        check::write(g.env.native_dir / "arm.json", arm_json("[\"race.read\"]", "{\"a\": [\"race.read\"]}"));
        std::filesystem::create_directories(g.env.exe.parent_path() / "ue4ss" / "Mods" / "F1M24OnlineNative");
        Core c;
        c.start(g.env);
        expect(c.status("race.read").reason == "conflicting mod F1M24OnlineNative",
               "with the community mod in, every capability says so");
        expect(has(check::read(g.env.saved_dir / "Swofty" / "native.log"), "conflict: F1M24OnlineNative is installed"),
               "the log names the conflict");
        c.stop();
        f1m::log().close();
    }
    {
        Game g(STEAM);
        check::write(g.env.native_dir / "arm.json", arm_json("[\"race.read\"]", "{\"a\": [\"race.read\"]}"));
        auto exe_dir = g.env.exe.parent_path();
        g.env.retry_interval_ms = 0;
        g.env.scan = [](const std::set<std::string> *) {
            std::vector<RowResult> rows;
            for (size_t i = 0; i < site_row_count(); i++) {
                RowResult r;
                r.id = SWOFTY_F1M_SITE_ROWS[i].id;
                r.address = 0x1000;
                if (r.id == "ue.game_engine_tick")
                    r.why = ROW_NO_MATCH;
                rows.push_back(r);
            }
            return rows;
        };
        Core c;
        c.start(g.env);
        auto before = c.status("race.read").reason;
        expect(before == "ue.game_engine_tick", "without UE4SS the missing tick row is the reason");
        c.stop();
        f1m::log().close();
        check::write(exe_dir / "dwmapi.dll", "x");
        std::filesystem::create_directories(exe_dir / "ue4ss");
        Core d;
        d.start(g.env);
        expect(has(d.status("race.read").reason, "conflicting mod UE4SS") &&
                   has(d.status("race.read").reason, "Move them out of the Win64 folder"),
               "with UE4SS in and the tick row missing, every capability says UE4SS hooks it");
        expect(has(d.status("game").reason, "UE4SS"), "game says so too");
        expect(has(check::read(g.env.saved_dir / "Swofty" / "native.log"), "conflict: UE4SS is installed"),
               "the log names UE4SS");
        d.stop();
        f1m::log().close();
        g.env.retry_interval_ms = 20;
        g.env.retry_limit_ms = 200;
        Core e;
        e.start(g.env);
        expect(e.status("race.read").reason == "ue.game_engine_tick", "while the tick row is retried it is the reason");
        for (int i = 0; i < 100 && !has(e.status("race.read").reason, "UE4SS"); i++) {
            check::pass_time(g.env.retry_interval_ms);
            std::this_thread::sleep_for(std::chrono::milliseconds(20));
        }
        expect(has(e.status("race.read").reason, "conflicting mod UE4SS"), "when the retries give up it names UE4SS");
        e.stop();
        f1m::log().close();
    }
    {
        Game g(STEAM);
        check::write(g.env.native_dir / "arm.json", arm_json("[\"track.slots\"]", "{\"swofty.tracks\": [\"track.slots\"]}"));
        g.env.track_slots = "ok";
        g.env.track_slot_list = {{"Autopolis", 29}};
        Core c;
        c.start(g.env);
        swofty::json::Error err;
        const swofty::json::Value hello = swofty::json::parse(c.hello_json(), &err);
        expect(err.ok() && hello["capabilities"]["game"].as_string() == std::string("unavailable: ") + NO_GAME_NEEDED &&
                   hello["capabilities"]["track.slots"].as_string() == "unavailable: track.slots.enum_params",
               "an arm of only track.slots starts the core, and its hello says game is off: nothing armed needs it");
        auto lines = check::read(g.env.saved_dir / "Swofty" / "native.log");
        expect(has(lines, std::string("game thread queue: unavailable: ") + NO_GAME_NEEDED) &&
                   has(lines, "track.slots (the loader, before the game started): ok"),
               "the log says the queue is off for that, and what the loader did");
        c.stop();
        f1m::log().close();
    }
    {
        Game g(STEAM);
        check::write(g.env.native_dir / "session.json", grant_json(NOW - 7200, NOW - 3600, "[\"race.puppet\"]"));
        Core c;
        c.start(g.env);
        expect(!c.grant(), "an expired grant grants nothing");
        auto lines = check::read(g.env.saved_dir / "Swofty" / "native.log");
        expect(has(lines, "arm.json: missing") && has(lines, "session: expired"),
               "the log says arm.json is missing and the grant expired");
        c.stop();
        f1m::log().close();
    }
}

static void relay()
{
    using namespace f1m;
    using ws_client::json;
    const std::string ID = ROOM_ADDON;
    Game g(STEAM);
    check::write(g.env.native_dir / "arm.json",
                 arm_json("[\"race.control\"]", "{\"" + ID + "\": [\"race.control\"], \"swofty.hud\": [\"race.read\"]}"));
    check::write(g.env.native_dir / "session.json", grant_json(NOW - 5, NOW + 3600, "[\"race.control\"]"));
    uint16_t first = ws_client::base_port();
    expect(first != 0, "free loopback ports for the core's bridge");
    g.env.bridge = true;
    g.env.first_port = first;
    g.env.last_port = static_cast<uint16_t>(first + 2);
    Core c;
    c.start(g.env);
    expect(c.port() == first, "the core's bridge listens");
    ws_client::Client page, module;
    expect(page.open(first) && module.open(first), "a page and the launcher's module connect");
    auto call = [](ws_client::Client &to, int id, const std::string &addon, const std::string &cap, const std::string &method,
                   const std::string &args) {
        to.text("{\"id\": " + std::to_string(id) + ", \"addon\": \"" + addon + "\", \"capability\": \"" + cap +
                "\", \"method\": \"" + method + "\", \"args\": " + args + "}");
        return json(to.message());
    };

    auto a = call(page, 2, ID, "", "local_command", "{\"car\": 1, \"command\": \"pace\", \"args\": {\"value\": 2}}");
    expect(a["status"].as_string() == "unavailable" && a["reason"].as_string() == "ue.guobjectarray",
           "local_command is a core method that answers race.control's status");
    a = call(page, 2, ID, "", "local_command",
             "{\"car\": null, \"command\": \"car_driver\", \"args\": {\"seat\": 1, \"driver\": 11}}");
    expect(a["status"].as_string() == "unavailable", "and so does the player's pick of a driver, which names a seat and no car");
    a = call(page, 8, ID, "race.control", "frame_limit", "{\"on\": true}");
    expect(a["status"].as_string() == "unavailable", "frame_limit answers race.control's status");
    a = call(page, 2, "swofty.core", "", "screen", "{\"id\": \"hub\"}");
    expect(a["status"].as_string() == "ok", "the page tells which screen it shows");
    a = call(page, 2, "swofty.core", "", "screen", "{}");
    expect(a["status"].as_string() == "refused", "a screen needs its name");
    a = call(module, 1, "", "", "serve", "{\"name\": \"swofty.mp\", \"nonce\": \"wrong\"}");
    expect(a["status"].as_string() == "refused" && has(a["reason"].as_string(), "nonce"), "serve needs the session's nonce");
    a = call(module, 2, "", "", "serve", "{\"name\": \"race.mp\", \"nonce\": \"" + NONCE + "\"}");
    expect(a["status"].as_string() == "refused" && has(a["reason"].as_string(), "the core's"),
           "a service can't take a name whose events would pass for the core's");
    a = call(module, 3, "", "", "serve", "{\"name\": \"swofty.mp\", \"nonce\": \"" + NONCE + "\"}");
    expect(a["status"].as_string() == "ok" && a["result"]["name"].as_string() == "swofty.mp", "the module serves swofty.mp");
    std::vector<std::string> logged;
    f1m::log().set_sink([&](const std::string &l) { logged.push_back(l); });
    const std::string line = "{\"level\": \"warn\", \"source\": \"core\", \"text\": \"team radio:\\ncar 3\"}";
    a = call(page, 2, "swofty.core", "", "log", line);
    expect(a["status"].as_string() == "ok" && std::count(logged.begin(), logged.end(), "ui warn core: team radio: car 3") == 1,
           "the page's core writes one marked line");
    a = call(page, 2, ID, "", "log", line);
    expect(a["status"].as_string() == "refused", "an addon writes no line itself");
    a = call(page, 2, "swofty.core", "", "log", "{\"level\": \"debug\", \"source\": \"core\", \"text\": \"x\"}");
    expect(a["status"].as_string() == "refused", "only info, warn and error lines are taken");
    f1m::log().set_sink(nullptr);
    a = call(page, 3, ID, "", "serve", "{\"name\": \"swofty.mp\", \"nonce\": \"" + NONCE + "\"}");
    expect(a["status"].as_string() == "refused" && has(a["reason"].as_string(), "served already"), "a name is served once");
    int user = 1;
    expect(c.serve("swofty.mp", serve_echo, &user).code == Code::refused, "a plugin can't take a name a connection serves");

    a = call(page, 8, "swofty.hud", "plugin:swofty.mp", "ready", "null");
    expect(a["status"].as_string() == "refused" && has(a["reason"].as_string(), "not in a room"),
           "without the api too, what the room's launcher serves is for the room's addon only");
    expect(c.may_load("by-hand.dll"), "without the api a DLL plugins.json does not list loads");
    a = call(page, 9, ID, "plugin:swofty.none", "x", "null");
    expect(a["status"].as_string() == "unavailable", "a name nobody serves is unavailable");
    page.text("{\"id\": 4, \"addon\": \"" + ID +
              "\", \"capability\": \"plugin:swofty.mp\", \"method\": \"ready\", \"args\": "
              "{\"ready\": true}}");
    auto fwd = json(module.message());
    expect(fwd["call"]["addon"].as_string() == ID && fwd["call"]["method"].as_string() == "ready" &&
               fwd["call"]["args"]["ready"].as_bool(),
           "a page's call to plugin:swofty.mp goes to the module");
    module.text("{\"reply\": " + std::to_string(fwd["call"]["id"].as_int()) + ", \"status\": \"ok\", \"result\": {\"live\": 1}}");
    a = json(page.message());
    expect(a["id"].as_int() == 4 && a["status"].as_string() == "ok" && a["result"]["live"].as_int() == 1,
           "the module's reply answers the page's call");

    a = call(module, 4, "", "", "emit", "{\"event\": \"state\", \"data\": {\"n\": 1}}");
    expect(a["status"].as_string() == "ok", "the module emits");
    a = json(page.message());
    expect(a["event"].as_string() == "swofty.mp.state" && a["data"]["n"].as_int() == 1,
           "its event reaches the page under the served name");
    c.emit("probe", "1");
    expect(json(module.message())["event"].as_string() == "probe" && json(page.message())["event"].as_string() == "probe",
           "the module does not get its own event back");
    a = call(module, 5, "", "", "emit", "{\"event\": \"\"}");
    expect(a["status"].as_string() == "refused", "an event needs a name");
    a = call(module, 6, "", "", "emit", "{\"name\": \"other.svc\", \"event\": \"x\"}");
    expect(a["status"].as_string() == "refused" && has(a["reason"].as_string(), "does not serve other.svc"),
           "a connection emits only under a name it serves");
    a = call(page, 5, ID, "", "emit", "{\"event\": \"state\"}");
    expect(a["status"].as_string() == "refused" && has(a["reason"].as_string(), "serves a name"),
           "a connection that serves nothing can't emit");

    page.text("{\"id\": 6, \"addon\": \"" + ID +
              "\", \"capability\": \"plugin:swofty.mp\", \"method\": \"state\", \"args\": null}");
    expect(json(module.message())["call"]["method"].as_string() == "state", "a second call waits on the module");
    net::close(module.h);
    module.h = net::INVALID;
    a = json(page.message());
    expect(a["id"].as_int() == 6 && a["status"].as_string() == "unavailable" &&
               has(a["reason"].as_string(), "swofty.mp closed its connection"),
           "the module closing answers what waited on it");
    auto log_path = g.env.saved_dir / "Swofty" / "native.log";
    expect(check::wait_for([&] { return has(check::read(log_path), "plugin:swofty.mp is no longer served"); }),
           "its name is no longer served once it closes");
    a = call(page, 7, ID, "plugin:swofty.mp", "state", "null");
    expect(a["status"].as_string() == "unavailable" && has(a["reason"].as_string(), "no plugin serves swofty.mp"),
           "then a call to it is unavailable");
    expect(has(check::read(log_path), "bridge: connection ") && has(check::read(log_path), " serves plugin:swofty.mp"),
           "the log says which connection served the name");
    c.stop();
    f1m::log().close();
}

static void relay_in_a_room_with_the_api()
{
    using namespace f1m;
    using ws_client::json;
    Game g(STEAM);
    check::write(g.env.native_dir / "arm.json", arm_json("[\"api\", \"race.control\"]"));
    check::write(g.env.native_dir / "session.json", grant_json(NOW - 5, NOW + 3600, "[\"race.control\"]"));
    uint16_t first = ws_client::base_port();
    expect(first != 0, "free loopback ports for the core's bridge");
    g.env.bridge = true;
    g.env.first_port = first;
    g.env.last_port = static_cast<uint16_t>(first + 2);
    Core c;
    c.start(g.env);
    ws_client::Client page, module;
    expect(page.open(first) && module.open(first), "a page and the launcher's module connect");
    module.text("{\"id\": 1, \"addon\": \"\", \"capability\": \"\", \"method\": \"serve\", \"args\": "
                "{\"name\": \"swofty.mp\", \"nonce\": \"" +
                NONCE + "\"}}");
    expect(json(module.message())["status"].as_string() == "ok", "the module serves swofty.mp");
    page.text("{\"id\": 2, \"addon\": \"swofty.hud\", \"capability\": \"plugin:swofty.mp\", \"method\": \"ready\", "
              "\"args\": {\"ready\": true}}");
    auto a = json(page.message());
    expect(a["status"].as_string() == "refused" && has(a["reason"].as_string(), "not in a room"),
           "what the room's launcher serves is for the room's addon only");
    expect(!c.may_load("by-hand.dll"), "with the api a DLL plugins.json does not list is not loaded");
    c.stop();
    f1m::log().close();
}

static void abi_tables()
{
    using namespace f1m;
    Game g(STEAM);
    check::write(g.env.native_dir / "arm.json",
                 arm_json("[\"race.read\", \"race.puppet\"]", "{\"p\": [\"race.read\", \"race.puppet\"]}"));
    core().start(g.env);
    const SwoftyF1mGame *game = SwoftyF1mCoreGame();
    const SwoftyF1mRace *race = SwoftyF1mCoreRace();
    const SwoftyF1mCareer *career = SwoftyF1mCoreCareer();
    const SwoftyF1mBridge *bridge = SwoftyF1mCoreBridge();
    expect(game->size == sizeof(SwoftyF1mGame) && game->version == SWOFTY_F1M_GAME_VERSION &&
               race->size == sizeof(SwoftyF1mRace) && career->size == sizeof(SwoftyF1mCareer) &&
               bridge->size == sizeof(SwoftyF1mBridge),
           "every table has its size and version");
    auto s = game->capability("race.read");
    expect(s.code == SWOFTY_F1M_UNAVAILABLE && !std::strcmp(s.reason, "ue.guobjectarray"),
           "capability answers the table's status");
    expect(!std::strcmp(game->build(), STEAM.c_str()), "build answers the exe's SHA-256");
    expect(!std::strcmp(game->session_nonce(), "") && !game->granted("race.puppet"),
           "without a session.json: no nonce, nothing granted");
    char buf[16] = "junk";
    size_t len = 99;
    s = race->frame(buf, sizeof buf, &len);
    expect(s.code == SWOFTY_F1M_UNAVAILABLE && buf[0] == 0 && len == 0, "frame answers unavailable and writes nothing");
    expect(race->puppet_begin().code == SWOFTY_F1M_UNAVAILABLE, "race.puppet answers its status before the grant");
    expect(career->import_live(nullptr, 0, SWOFTY_F1M_IMPORT_LIVE, nullptr, nullptr).code == SWOFTY_F1M_UNAVAILABLE,
           "an unarmed career.live is unavailable");
    expect(career->version == SWOFTY_F1M_CAREER_VERSION && career->flow_advance(nullptr, nullptr).code == SWOFTY_F1M_UNAVAILABLE,
           "the career table has flow_advance (version 3), unavailable while career.flow is not armed");
    s = game->post([](void *) {}, nullptr);
    expect(s.code == SWOFTY_F1M_UNAVAILABLE && !std::strcmp(s.reason, "ue.guobjectarray"),
           "post answers the game capability's reason while the engine tick is not hooked");
    expect(game->post(nullptr, nullptr).code == SWOFTY_F1M_REFUSED, "post with no job is refused");
    expect(bridge->emit("x", "{}").code == SWOFTY_F1M_UNAVAILABLE && bridge->emit("", "{}").code == SWOFTY_F1M_REFUSED,
           "emit needs the bridge and a name");
    game->log("hello from a plugin");
    expect(has(check::read(g.env.saved_dir / "Swofty" / "native.log"), "plugin: hello from a plugin"),
           "log writes to the core's log");
    const SwoftyF1mHost *h = host_for("swofty.mp.dll");
    expect(h->size == sizeof(SwoftyF1mHost) && !std::strcmp(h->plugin, "swofty.mp.dll") && h->game == game && h->race == race &&
               h->career == career && h->bridge == bridge,
           "a plugin's host table names it and holds the core's tables");
    core().stop();
    f1m::log().close();
}

static void page_lines()
{
    using f1m::PageLog;
    expect(PageLog::clean(std::string("a\r\nb\tc\x1b[2J\0d", 12), 100) == "a  b c [2J d", "control characters become spaces");
    expect(PageLog::clean("a\xc2\x85z\xe2\x80\xa8y", 100) == "a z y", "so do the line breaks outside ASCII");
    expect(PageLog::clean("ab\xc3\xa9", 3) == "ab", "a cut keeps a character whole");

    std::vector<std::string> out;
    const auto write = [&](const std::string &l) { out.push_back(l); };
    auto now = std::chrono::steady_clock::time_point{};
    const auto send = [&](PageLog &page, const char *source, const std::string &text, const char *level = "info") {
        page.take(level, source, text, now, write);
    };
    {
        PageLog page;
        send(page, "core", std::string(1000, 'x'));
        expect(out.back() == "ui info core: " + std::string(PageLog::MAX_TEXT, 'x'), "a line has a longest length");
        out.clear();
        for (int i = 0; i < PageLog::BURST + 50; ++i)
            send(page, "some.addon", "burst");
        expect(out.size() == PageLog::BURST - 1 - PageLog::KEPT_BURST, "lines that come too fast are left out");
        out.clear();
        send(page, "core", "mine");
        send(page, "some.addon", "bad", "error");
        expect(out.size() == 3 && out[0] == "ui: suppressed 71 lines that came too fast" && out[1] == "ui info core: mine",
               "and counted, while the core's lines and errors still have room");
    }
    PageLog page;
    out.clear();
    const auto flood = [&](const char *source) {
        for (int i = 0; i < 2000; ++i) {
            now += std::chrono::seconds(1);
            send(page, source, std::string(PageLog::MAX_TEXT, 'x'));
        }
    };
    const auto size = [&] {
        size_t n = 0;
        for (const auto &l : out)
            n += l.size() + 14;
        return n;
    };
    flood("some.addon");
    expect(size() <= PageLog::SESSION_BYTES - PageLog::KEPT_BYTES + 200 && has(out.back(), "their share"),
           "an add-on's lines stop at their share, said once");
    const size_t shared = out.size();
    flood("core");
    expect(out.size() > shared + 100 && size() <= PageLog::SESSION_BYTES + 200 && has(out.back(), "used up"),
           "the core's lines go on to the session's end, said once");
}

int main()
{
    f1m::set_clock(check::test_time);
    statuses();
    arm_files();
    twin_builds();
    grants();
    builds();
    build_rows();
    rows();
    table();
    on_demand();
    plugin_files();
    queue();
    websocket();
    conflicts();
    order_events();
    page_lines();
    core_start();
    relay();
    relay_in_a_room_with_the_api();
    abi_tables();
    return check::done("f1m core");
}
