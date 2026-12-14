// Host unit test of the core's side of the running game (native/f1m/core: live, race, career, ue) over a fake
// platform: plain memory for the game's, fake functions for its calls, and a record of the hooks. Covers the shipped
// database's rows and the capability status they give, the hooks each capability puts in and what a failed one turns
// off, the controller mapping, the time-scale filter, the race commands and frame, the career export and import
// steps, the reflection layer over a fake name pool and object array, career.flow's hold and advance_to, and
// career.humans' filter.
#include <cstring>
#include <map>
#include <set>
#include <string>
#include <vector>

#include <swofty/json.hpp>

#include "capabilities.hpp"
#include "career.hpp"
#include "live.hpp"
#include "queue.hpp"
#include "race.hpp"
#include "sites.hpp"
#include "ue.hpp"
#include "ws.hpp"

#include "check.hpp"

using check::expect;
using check::has;

namespace {

using Fn = std::function<uintptr_t(uintptr_t, uintptr_t, uintptr_t)>;

struct Fake final : f1m::Platform {
    std::map<uintptr_t, Fn> fns;
    std::vector<std::pair<f1m::Hook, uintptr_t>> hooks;
    std::set<f1m::Hook> fail;
    bool held_elsewhere = false;
    int locks = 0, unlocks = 0;
    // The memory the fake game has; anything else does not read, as a bad pointer would not under SEH.
    std::vector<std::pair<uintptr_t, size_t>> mem;

    template <class T> void allow(T *p, size_t n) { mem.emplace_back(reinterpret_cast<uintptr_t>(p), n); }
    bool mapped(uintptr_t at, size_t n) const
    {
        for (const auto &[lo, size] : mem)
            if (at >= lo && at - lo <= size && size - (at - lo) >= n)
                return true;
        return false;
    }
    bool read(uintptr_t at, void *out, size_t n) override
    {
        if (!mapped(at, n))
            return false;
        std::memcpy(out, reinterpret_cast<const void *>(at), n);
        return true;
    }
    bool write(uintptr_t at, const void *in, size_t n) override
    {
        if (!mapped(at, n))
            return false;
        std::memcpy(reinterpret_cast<void *>(at), in, n);
        return true;
    }
    bool call(uintptr_t fn, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t *ret) override
    {
        auto it = fns.find(fn);
        if (it == fns.end())
            return false;
        *ret = it->second(a, b, c);
        return true;
    }
    bool try_lock(uintptr_t) override
    {
        if (held_elsewhere)
            return false;
        locks++;
        return true;
    }
    void unlock(uintptr_t) override { unlocks++; }
    std::string hook(f1m::Hook which, uintptr_t at, uintptr_t, bool) override
    {
        if (fail.count(which))
            return "not enough room at the target";
        hooks.emplace_back(which, at);
        return {};
    }
    bool hooked(f1m::Hook h) const
    {
        for (const auto &[w, at] : hooks)
            if (w == h)
                return true;
        return false;
    }
};

// Every row of the shipped database resolved, at a fake address of its own.
std::map<std::string, f1m::RowResult> all_rows()
{
    std::map<std::string, f1m::RowResult> rows;
    for (size_t i = 0; i < f1m::site_row_count(); i++) {
        f1m::RowResult r;
        r.id = SWOFTY_F1M_SITE_ROWS[i].id;
        r.match = r.site = r.address = 0x10000 + i * 0x10;
        rows[r.id] = r;
    }
    return rows;
}

uintptr_t at(const std::map<std::string, f1m::RowResult> &rows, const char *id) { return rows.at(id).address; }

f1m::Arm arm_all()
{
    f1m::Arm a;
    for (const auto &d : f1m::capability_defs())
        a.capabilities.push_back(d.name);
    a.addons.push_back({"swofty.mp", a.capabilities});
    return a;
}

f1m::Arm arm_of(std::vector<std::string> caps)
{
    f1m::Arm a;
    a.capabilities = std::move(caps);
    a.addons.push_back({"swofty.tracks", a.capabilities});
    return a;
}

// The table with every signature row resolved and every pending row missing, for `arm` (every capability by
// default); with `slots`, the loader said track.slots went in.
f1m::CapabilityTable table(const f1m::Arm &arm = arm_all(), bool slots = false)
{
    f1m::TableInputs in;
    in.build = "Steam 1.11.0";
    in.arm = arm;
    if (slots)
        in.loader["track.slots"] = "ok";
    in.row_missing = [](const std::string &row) {
        for (const auto &r : SWOFTY_F1M_SITE_ROWS)
            if (row == r.id)
                return r.pattern ? std::string() : std::string("not found yet");
        return std::string("not in the database");
    };
    f1m::CapabilityTable t;
    t.compute(in);
    return t;
}

struct Events {
    std::vector<std::pair<std::string, std::string>> got;
    f1m::Live::Emit emit()
    {
        return [this](std::string_view e, const std::string &j) { got.emplace_back(std::string(e), j); };
    }
    bool has(std::string_view event, std::string_view part = {}) const
    {
        for (const auto &[e, j] : got)
            if (e == event && j.find(part) != std::string::npos)
                return true;
        return false;
    }
};

struct Answer {
    bool called = false;
    f1m::Status status;
    std::string result;
    f1m::Live::Done done()
    {
        return [this](const f1m::Status &s, std::string r) {
            called = true;
            status = s;
            result = std::move(r);
        };
    }
};

} // namespace

static void database()
{
    using namespace f1m;
    size_t patterns = 0, pending = 0;
    for (size_t i = 0; i < site_row_count(); i++) {
        const auto &r = SWOFTY_F1M_SITE_ROWS[i];
        if (r.pattern)
            patterns++;
        else
            pending++;
    }
    expect(patterns >= 79 && pending >= 1, "the database has the RE lane's rows and the core's pending ones");
    expect(known_build("1198feb7b1f39653fe51f04c9b0acb4d125a67d0e8ba6bda1fa353b3368ab356") != nullptr,
           "the RE lane's build file is the known build");
    expect(capability_defs().size() == 10, "ten capabilities, with career.humans, career.looks, track.slots and track.ai_base");
    auto t = table();
    expect(t.status("game").ok() && t.status("career.live").ok() && t.status("race.read").ok() && t.status("race.control").ok() &&
               t.status("race.puppet").ok() && t.status("career.flow").ok(),
           "with the shipped rows resolved, every capability but career.humans is ok");
    expect(t.status("career.humans").reason == "career.humans.deadlines",
           "career.humans stays off until its hard-deadline checks exist");
    Arm a = arm_all();
    Grant g;
    g.capabilities = {"race.puppet", "career.live"};
    std::string mp = "swofty.mp";
    expect(t.check_call("race.puppet", "apply", a, &mp, &g).reason == "race.read.fields",
           "puppet.apply waits on race.read.fields");
    expect(t.check_call("race.puppet", "incidents", a, &mp, &g).reason == "race.incidents",
           "puppet.incidents waits on race.incidents");
    expect(t.check_call("race.puppet", "begin", a, &mp, &g).ok(), "puppet.begin with the grant may run");
    expect(t.check_call("career.live", "save_slot", a, &mp, &g).reason == "career.slots", "save_slot waits on career.slots");
    expect(t.check_call("game", "state", a, &mp, nullptr).reason == "game.state.fields", "game.state waits on its fields");
    expect(t.check_call("career.flow", "close_blockers", a, &mp, nullptr).reason == "career.flow.blocker_args",
           "close_blockers waits on the blockers' arguments");
    expect(t.check_call("career.flow", "advance_to", a, &mp, nullptr).ok(), "advance_to needs no grant");
    t.set_unavailable("race.read", "hook RaceSimManager::Tick: x");
    expect(t.status("race.read").reason == "hook RaceSimManager::Tick: x" && t.status("race.puppet").ok(),
           "turning one capability off leaves the others");
}

static void resolver()
{
    using namespace f1m;
    std::vector<uint8_t> text(4096, 0xcc), data(256, 0);
    auto base = reinterpret_cast<uintptr_t>(text.data());
    const uint8_t fn[] = {0x40, 0x53, 0x48, 0x83, 0xec, 0x20, 0x8b, 0x81};
    std::memcpy(text.data() + 100, fn, sizeof fn);
    // lea rcx, [rip + disp] at 200, into .data.
    auto lea_end = base + 207;
    int32_t disp = static_cast<int32_t>(reinterpret_cast<intptr_t>(data.data() + 16) - static_cast<intptr_t>(lea_end));
    const uint8_t lea[] = {0x45, 0x33, 0xc0, 0x48, 0x8d, 0x0d};
    std::memcpy(text.data() + 197, lea, sizeof lea);
    std::memcpy(text.data() + 203, &disp, 4);
    // call rel32 at 300 to 100.
    text[296] = 0x48, text[297] = 0x8b, text[298] = 0x4f, text[299] = 0x70, text[300] = 0xe8;
    int32_t rel = 100 - 305;
    std::memcpy(text.data() + 301, &rel, 4);
    // the same shape at 400, but a jmp far outside the image.
    text[396] = 0x48, text[397] = 0x8b, text[398] = 0x4f, text[399] = 0x71, text[400] = 0xe9;
    int32_t far = 0x7ffffff0;
    std::memcpy(text.data() + 401, &far, 4);
    // a "call" whose opcode the pattern leaves open.
    text[496] = 0x11, text[497] = 0x22, text[498] = 0x33, text[499] = 0x44, text[500] = 0x90;
    std::vector<Section> secs = {{".udata", text.data(), text.size()}, {".data", data.data(), data.size()}};
    const SwoftyF1mSiteRow rs[] = {
        {"f.addr", "func_start", ".udata", "40 53 48 83 EC 20 8B 81", SWOFTY_F1M_RESOLVE_ADDR, 0, 0, 0, nullptr, 0},
        {"f.anchor", "mid", ".udata", "40 53 48 83 EC 20 8B 81", SWOFTY_F1M_RESOLVE_ADDR, 0, 0, 6, "8B 81", 0},
        {"g.riprel", "data", ".udata", "45 33 C0 48 8D 0D", SWOFTY_F1M_RESOLVE_RIPREL, 3, 7, 6, nullptr, 0},
        {"f.rel32", "func_start", ".udata", "48 8B 4F 70 E8", SWOFTY_F1M_RESOLVE_REL32, 4, 5, 5, nullptr, 1},
        {"f.outside", "func_start", ".udata", "48 8B 4F 71 E9", SWOFTY_F1M_RESOLVE_REL32, 4, 5, 5, nullptr, 0},
        {"f.notcall", "func_start", ".udata", "11 22 33 44 ??", SWOFTY_F1M_RESOLVE_REL32, 4, 5, 5, nullptr, 0},
        {"f.expect", "mid", ".udata", "40 53 48 83 EC 20 8B 81", SWOFTY_F1M_RESOLVE_ADDR, 0, 0, 0, "48 69", 0},
        {"f.pending", "pending", nullptr, nullptr, 0, 0, 0, 0, nullptr, 0},
        {"f.nosection", "func_start", ".xtext", "40 53", SWOFTY_F1M_RESOLVE_ADDR, 0, 0, 0, nullptr, 0},
    };
    auto out = resolve_rows(rs, sizeof rs / sizeof *rs, secs);
    expect(out[0].why.empty() && out[0].address == base + 100 && out[0].site == base + 100, "an addr row resolves to its match");
    expect(out[1].why.empty() && out[1].address == base + 106, "an addr row adds its anchor, and its expected bytes are there");
    expect(out[2].why.empty() && out[2].site == base + 200 && out[2].address == reinterpret_cast<uintptr_t>(data.data() + 16),
           "a riprel row resolves to its operand's target");
    expect(out[3].why.empty() && out[3].site == base + 300 && out[3].address == base + 100 && out[3].thunk,
           "a rel32 row resolves to its call's target and keeps its thunk mark");
    expect(has(out[4].why, "outside the exe's image") && !out[4].address, "a target outside the image does not resolve");
    expect(has(out[5].why, "not a call or jmp"), "a rel32 row whose site is not a call or jmp does not resolve");
    expect(has(out[6].why, "not the ones it expects"), "a row whose expected bytes differ does not resolve");
    expect(has(out[7].why, "not found yet"), "a pending row is not found yet");
    expect(has(out[8].why, "no .xtext section"), "a row in a section the exe lacks says so");
    text[105] = 0x21;
    out = resolve_rows(rs, 1, secs);
    expect(has(out[0].why, "no match"), "a changed function no longer matches");
    text[105] = 0x20;
    std::memcpy(text.data() + 900, fn, sizeof fn);
    out = resolve_rows(rs, 1, secs);
    expect(has(out[0].why, "2 matches"), "two matches need exactly one");
}

static void hooks()
{
    using namespace f1m;
    auto rows = all_rows();
    {
        Fake p;
        Live l;
        auto t = table();
        std::vector<std::string> lines;
        l.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
        expect(p.hooked(Hook::engine_tick) && p.hooked(Hook::race_tick) && p.hooked(Hook::sim_step) &&
                   p.hooked(Hook::controller_for) && p.hooked(Hook::time_scale_push) && p.hooked(Hook::time_scale_pop) &&
                   p.hooked(Hook::registrar) && p.hooked(Hook::advance_handler) && p.hooked(Hook::day_end) &&
                   p.hooked(Hook::can_advance_day),
               "every ok capability's hooks go in");
        expect(!p.hooked(Hook::ai_team_filter), "career.humans is off, so its filter never goes in");
        expect(p.hooked(Hook::ai_setup), "track.ai_base puts the strategist setup hook in");
        expect(game_queue().available(), "with the engine tick hooked the queue is on");
        size_t hooked = 0;
        for (const auto &[h, a] : p.hooks)
            if (h == Hook::controller_for)
                hooked = a;
        expect(hooked == rows.at("race.control.controller_for").site, "the controller hook goes at the call's site");
    }
    {
        Fake p;
        p.fail = {Hook::sim_step};
        Live l;
        auto t = table();
        l.start(&p, rows, t, nullptr, [](const std::string &) {});
        expect(has(t.status("race.puppet").reason, "hook RaceSimManager::StepSecond") && t.status("race.read").ok() &&
                   t.status("race.control").ok(),
               "a hook that does not go in turns off only the capability that needs it");
    }
    {
        Fake p;
        p.fail = {Hook::race_tick};
        Live l;
        auto t = table();
        l.start(&p, rows, t, nullptr, [](const std::string &) {});
        expect(!t.status("race.read").ok() && !t.status("race.control").ok() && t.status("race.puppet").ok(),
               "the race tick turns off both capabilities that need it");
    }
    {
        Fake p;
        p.fail = {Hook::engine_tick};
        Live l;
        auto t = table();
        l.start(&p, rows, t, nullptr, [](const std::string &) {});
        bool none = true;
        for (const auto &[n, s] : t.all())
            none = none && !s.ok();
        expect(none && !game_queue().available() && t.status("career.humans").reason == "career.humans.deadlines",
               "without the engine tick nothing runs, and a capability that was off keeps its own reason");
    }
    {
        Live l;
        auto t = table();
        l.start(nullptr, rows, t, nullptr, [](const std::string &) {});
        expect(t.status("race.read").reason == "hook UGameEngine::Tick: no game to hook", "with no game, nothing is hooked");
    }
    {
        Fake p;
        Live l;
        auto t = table(arm_of({"track.slots"}), true);
        std::vector<std::string> lines;
        l.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
        expect(p.hooks.empty() && lines.empty(), "an arm of only track.slots puts no hook in the game");
        expect(t.status("track.slots").ok() && t.status("game").reason == NO_GAME_NEEDED,
               "track.slots keeps the loader's ok, and game is off: no capability that needs the game is armed");
        expect(!game_queue().available() && game_queue().post(nullptr).reason == NO_GAME_NEEDED,
               "the queue is off with game's reason");
    }
    {
        Fake p;
        p.fail = {Hook::engine_tick};
        Live l;
        auto t = table(arm_of({"track.slots", "race.read"}), true);
        l.start(&p, rows, t, nullptr, [](const std::string &) {});
        expect(t.status("track.slots").ok() && !t.status("race.read").ok() && !t.status("game").ok(),
               "an engine tick that does not go in leaves track.slots, which the loader applied, as it was");
    }
    {
        Fake p;
        Live l;
        auto t = table(arm_of({"track.slots", "race.read"}), true);
        l.start(&p, rows, t, nullptr, [](const std::string &) {});
        expect(p.hooks.size() == 2 && p.hooked(Hook::engine_tick) && p.hooked(Hook::race_tick),
               "track.slots with race.read puts in the engine tick and the race tick, and nothing else");
        expect(t.status("game").ok() && t.status("race.read").ok() && t.status("track.slots").ok() && game_queue().available(),
               "with race.read armed, game is ok and the queue is on");
    }
}

static void controllers()
{
    using namespace f1m;
    expect(controller_value(Controller::player, 0) == 1 && controller_value(Controller::player, 1) == 2 &&
               controller_value(Controller::remote, 4) == 1 && controller_value(Controller::remote, 5) == 2 &&
               controller_value(Controller::ai, 6) == 3 && controller_value(Controller::ai, 7) == 4,
           "player and remote are 1/2, ai is 3/4, by the car's seat");
    std::string why;
    auto m = parse_controllers("{\"0\": \"player\", \"3\": \"remote\", \"5\": \"ai\"}", &why);
    expect(m && m->size() == 3 && m->at(3) == Controller::remote, "a controller map parses");
    expect(!parse_controllers("{\"x\": \"ai\"}", &why) && has(why, "not a car index"), "a car index must be a number");
    expect(!parse_controllers("{\"40\": \"ai\"}", &why), "a car index must be in range");
    expect(!parse_controllers("{\"1\": \"bot\"}", &why) && has(why, "not player, ai or remote"), "a mode must be known");
    expect(!parse_controllers("[]", &why), "the map is an object");

    Fake p;
    Live l;
    auto rows = all_rows();
    auto t = table();
    l.start(&p, rows, t, nullptr, [](const std::string &) {});
    std::string result;
    expect(l.set_controllers("{\"0\": \"remote\", \"3\": \"ai\"}", &result).ok() && has(result, "\"applies\":\"session_load\""),
           "outside a session the controllers apply at the session load");
    expect(l.on_controller_for(0, true, 1) == 1 && l.on_controller_for(1, true, 2) == 2 && l.on_controller_for(3, true, 2) == 4,
           "the sim's car setup gets the core's choice, and the game's for the rest");
    std::vector<uint8_t> sim(0xa04600, 0);
    l.on_race_tick(reinterpret_cast<uintptr_t>(sim.data()));
    expect(l.set_controllers("{}", &result).ok() && has(result, "\"applies\":\"next_session\""),
           "during a session they apply from the next one");
}

static void time_scale()
{
    using namespace f1m;
    TimeScaleFilter f;
    expect(f.push(3, true, 0.0f) && f.pop(3), "with no layers listed every pause goes through");
    f.set({3, 7});
    expect(!f.push(3, true, 0.0f), "a listed layer's pause is skipped");
    expect(f.push(3, true, 2.0f) && f.push(4, true, 0.0f), "a rate change and an unlisted layer go through");
    expect(!f.pop(3) && f.pop(3), "the clear of a skipped pause is skipped once");
    f.set({});
    expect(f.push(7, true, 0.0f), "an emptied list skips nothing");
    std::string why;
    auto layers = parse_layers("[1, 2, 255]", &why);
    expect(layers && layers->size() == 3, "layers parse");
    expect(!parse_layers("[256]", &why) && !parse_layers("[1.5]", &why) && !parse_layers("{}", &why), "a layer is 0..255");
}

static void race()
{
    using namespace f1m;
    Fake p;
    Live l;
    Events ev;
    auto rows = all_rows();
    auto t = table();
    l.start(&p, rows, t, ev.emit(), [](const std::string &) {});
    std::vector<uint8_t> sim(0xa04600, 0), session(0x5d610, 0);
    auto s = reinterpret_cast<uintptr_t>(sim.data());
    p.allow(sim.data(), sim.size());
    p.allow(session.data(), session.size());
    auto put = [&](uintptr_t off, auto v) { std::memcpy(sim.data() + off, &v, sizeof v); };
    put(sim::SESSION, reinterpret_cast<uintptr_t>(session.data()));
    session[sim::COUNT] = 4;
    put(sim::SECOND, 12.0f);
    put(sim::PLAYER_TEAM, uint8_t(1));
    for (unsigned i = 0; i < 4; i++) {
        put(sim::CARS + i * sim::CAR_STRIDE + sim::CAR_INDEX, uint8_t(i));
        put(sim::CARS + i * sim::CAR_STRIDE + sim::CAR_TEAM, uint8_t(i >> 1));
        put(sim::CARS + i * sim::CAR_STRIDE + sim::CAR_CONTROLLER, uint8_t(i >> 1 == 1 ? (i & 1) + 1 : (i & 1) + 3));
    }
    put(sim::DRIVER_COMMANDS + 2 * sim::COMMAND_STRIDE + 3, uint8_t(4));

    std::string json;
    expect(l.frame(&json).code == Code::refused, "no frame before the game has a race sim");
    l.on_race_tick(s);
    expect(ev.has(SWOFTY_F1M_EVENT_RACE_TICK, "\"sim_second\":12"), "a new sim second sends race.tick");
    size_t ticks = ev.got.size();
    l.on_race_tick(s);
    expect(ev.got.size() == ticks, "the same second sends nothing");
    expect(l.frame(&json).ok(), "a frame once the sim ticked");
    swofty::json::Error err;
    auto f = swofty::json::parse(json, &err);
    expect(err.ok() && f["car_count"].as_int() == 4 && f["player_team"].as_int() == 1 && f["cars"][2]["team"].as_int() == 1 &&
               f["cars"][2]["control"].as_string() == "player" && f["cars"][0]["control"].as_string() == "ai" &&
               f["cars"][2]["driver_commands"]["pace"].as_int() == 4 &&
               f["unavailable"]["fields"].as_string() == "race.read.fields",
           "the frame has the session, each car's team, control and driver commands, and says what it lacks");

    std::vector<std::vector<uintptr_t>> calls;
    auto record = [&](const char *row) {
        p.fns[at(rows, row)] = [&calls](uintptr_t a, uintptr_t b, uintptr_t c) {
            calls.push_back({a, b, c});
            return uintptr_t(0);
        };
    };
    for (const char *r : {"race.cmd.pace", "race.cmd.pit_release", "race.sim.retire", "race.cmd.retire"})
        record(r);
    Answer a;
    expect(l.command(1, "pace", "{\"value\": 2}", a.done()).ok() && !a.called, "a command is queued");
    l.on_engine_tick();
    expect(a.called && a.status.code == Code::unavailable && has(a.status.reason, "not captured"),
           "pace has no sim method, so it waits for the handlers");
    a = {};
    l.command(2, "retire", "null", a.done());
    l.on_engine_tick();
    expect(a.status.ok() && has(a.result, "\"via\":\"sim\"") && calls.back() == std::vector<uintptr_t>{s, 2, 1},
           "retire goes to the sim's own method with the value its handler passes");
    uintptr_t handlers = 0x5000;
    l.on_registrar(handlers);
    a = {};
    l.command(3, "pace", "{\"value\": 2}", a.done());
    l.on_engine_tick();
    expect(a.status.ok() && calls.back() == std::vector<uintptr_t>{handlers, 3, 2},
           "with the handlers captured, the handler runs");
    a = {};
    l.command(9, "pace", "{\"value\": 2}", a.done());
    l.on_engine_tick();
    expect(a.status.code == Code::refused && has(a.status.reason, "4 cars"), "a car beyond the session's count is refused");
    put(sim::FLAGS, uint32_t(sim::RELEASE_BLOCKED));
    a = {};
    l.command(1, "pit_release", "null", a.done());
    l.on_engine_tick();
    expect(a.status.code == Code::refused && has(a.status.reason, "release block"),
           "pit release under the session's block is refused");
    put(sim::FLAGS, uint32_t(0));
    sim[sim::CARS + 1 * sim::CAR_STRIDE + sim::CAR_RELEASE_HOLD] = 1;
    a = {};
    l.command(1, "pit_release", "null", a.done());
    l.on_engine_tick();
    expect(a.status.code == Code::refused && has(a.status.reason, "release hold"), "pit release under the car's hold is refused");
    sim[sim::CARS + 1 * sim::CAR_STRIDE + sim::CAR_RELEASE_HOLD] = 0;
    a = {};
    l.command(1, "pit_release", "null", a.done());
    l.on_engine_tick();
    expect(a.status.ok(), "pit release runs when neither is on");
    expect(l.command(1, "tyre_select", "{}", a.done()).reason == "race.cmd.args", "a command with unmapped args is unavailable");
    expect(l.command(1, "radio", "{}", a.done()).reason == "race.cmd.radio_args", "the radio answer waits on its args");
    expect(l.command(1, "pace", "null", a.done()).code == Code::refused, "pace needs a value");
    expect(l.command(1, "warp", "null", a.done()).code == Code::refused, "an unknown command is refused");
    expect(l.command(-1, "pace", "3", a.done()).code == Code::refused, "a negative car is refused");

    expect(l.on_sim_step(s), "the sim steps by itself");
    l.puppet(true);
    expect(!l.on_sim_step(s), "while puppeted its step is skipped");
    l.puppet(false);
    expect(l.no_pause_layers("[2]").ok() && !l.on_time_scale_push(2, true, 0.0f) && !l.on_time_scale_pop(2),
           "no_pause_layers filters the shared time-scale setter");
    expect(pit_release_refusal(0, 0) == std::nullopt, "no block, no hold: the game releases");
}

static void career()
{
    using namespace f1m;
    Fake p;
    std::vector<uint8_t> handler(0x250, 0);
    auto h = reinterpret_cast<uintptr_t>(handler.data());
    uintptr_t dbm = 0x7000;
    std::memcpy(handler.data() + career::HANDLER_DBM, &dbm, 8);
    handler[career::HANDLER_LOADED] = 1;
    CareerSites s{0x100, 0x200, 0x300, 0x400, 0x500};
    std::string image = std::string("SQLite format 3\0", 16) + "pages";
    struct ByteArray {
        uint8_t *data;
        int32_t num, max;
    } game_copy{reinterpret_cast<uint8_t *>(image.data()), static_cast<int32_t>(image.size()),
                static_cast<int32_t>(image.size())};
    p.allow(handler.data(), handler.size());
    p.allow(&game_copy, sizeof game_copy);
    p.allow(image.data(), image.size());
    p.fns[0x100] = [&](uintptr_t d, uintptr_t out, uintptr_t) {
        expect(d == dbm, "the export gets the database manager");
        auto *arr = &game_copy;
        std::memcpy(reinterpret_cast<void *>(out), &arr, 8);
        return out;
    };
    std::string bytes;
    expect(export_career(p, s, h, &bytes).ok() && bytes == image && p.locks == 1 && p.unlocks == 1,
           "the export copies the game's image under the save handler's lock");
    p.held_elsewhere = true;
    expect(export_career(p, s, h, &bytes).code == Code::busy, "busy while another thread holds the lock");
    p.held_elsewhere = false;
    expect(export_career(p, s, 0, &bytes).code == Code::busy, "busy with no save handler");

    std::vector<std::string> steps;
    std::string loaded;
    bool accept = true;
    p.fns[0x200] = [&](uintptr_t, uintptr_t, uintptr_t) {
        steps.push_back("release");
        return uintptr_t(0);
    };
    p.fns[0x300] = [&](uintptr_t, uintptr_t img, uintptr_t) {
        steps.push_back("load");
        auto *arr = *reinterpret_cast<ByteArray **>(img);
        loaded.assign(reinterpret_cast<char *>(arr->data), static_cast<size_t>(arr->num));
        return uintptr_t(accept ? 1 : 0);
    };
    p.fns[0x400] = [&](uintptr_t, uintptr_t, uintptr_t) {
        steps.push_back("failed");
        return uintptr_t(0);
    };
    p.fns[0x500] = [&](uintptr_t, uintptr_t, uintptr_t) {
        steps.push_back("rebuild");
        return uintptr_t(0);
    };
    std::string note;
    expect(import_career(p, s, h, image.data(), image.size(), &note).ok() && loaded == image &&
               steps == std::vector<std::string>{"release", "load", "rebuild"} && handler[career::HANDLER_LOADED] == 1,
           "an import runs the game's steps on the image");
    steps.clear();
    accept = false;
    auto st = import_career(p, s, h, image.data(), image.size(), &note);
    expect(st.code == Code::failed && steps == std::vector<std::string>{"release", "load", "failed", "rebuild"} &&
               handler[career::HANDLER_LOADED] == 0,
           "a refused image runs the game's failure step and writes its result, as the game's import does");
    expect(import_career(p, s, h, "not a db at all!", 16, &note).code == Code::refused, "bytes that are not SQLite are refused");
    p.held_elsewhere = true;
    expect(import_career(p, s, h, image.data(), image.size(), &note).code == Code::busy,
           "an import is busy under another's lock");
    p.held_elsewhere = false;

    Live l;
    auto rows = all_rows();
    auto t = table();
    l.start(&p, rows, t, nullptr, [](const std::string &) {});
    Answer a;
    expect(l.career_import(image, SWOFTY_F1M_IMPORT_RELOAD, a.done()).reason == "career.slots", "reload waits on career.slots");
    expect(l.career_export(a.done()).ok(), "an export is queued");
    expect(l.career_export(a.done()).code == Code::busy, "a second career call while one waits is busy");
    l.on_engine_tick();
    expect(a.called && a.status.code == Code::busy, "with no save handler found the export is busy");
}

static void reflection()
{
    using namespace f1m;
    Fake p;
    std::vector<uint8_t> pool(0x100, 0), block(ue::BLOCK_BYTES, 0);
    auto put_name = [&](uint32_t off, const std::string &s) {
        uint16_t header = static_cast<uint16_t>(s.size() << 6);
        std::memcpy(block.data() + off, &header, 2);
        std::memcpy(block.data() + off + 2, s.data(), s.size());
        return off / ue::ENTRY_STRIDE;
    };
    uint32_t n_none = put_name(0, "None");
    uint32_t n_class = put_name(6, "SaveGameHandler");
    uint32_t n_obj = put_name(24, "SaveGameHandler_0");
    uint32_t n_cdo = put_name(44, "Default__SaveGameHandler");
    uint32_t cursor = 70;
    auto b = reinterpret_cast<uintptr_t>(block.data());
    std::memcpy(pool.data() + ue::POOL_BLOCKS, &b, 8);
    std::memcpy(pool.data() + ue::POOL_CURSOR, &cursor, 4);
    std::vector<uint8_t> cls(0x40, 0), cdo(0x40, 0), obj(0x40, 0), arr(0x40, 0), chunk(3 * ue::ITEM_SIZE, 0);
    auto set_obj = [](std::vector<uint8_t> &o, uintptr_t c, uint32_t name) {
        std::memcpy(o.data() + ue::OBJ_CLASS, &c, 8);
        std::memcpy(o.data() + ue::OBJ_NAME, &name, 4);
    };
    auto c = reinterpret_cast<uintptr_t>(cls.data());
    set_obj(cls, 0, n_class);
    set_obj(cdo, c, n_cdo);
    set_obj(obj, c, n_obj);
    uintptr_t items[3] = {reinterpret_cast<uintptr_t>(cdo.data()), 0, reinterpret_cast<uintptr_t>(obj.data())};
    for (int i = 0; i < 3; i++)
        std::memcpy(chunk.data() + i * ue::ITEM_SIZE, &items[i], 8);
    uintptr_t chunks[1] = {reinterpret_cast<uintptr_t>(chunk.data())};
    auto ch = reinterpret_cast<uintptr_t>(chunks);
    std::memcpy(arr.data() + ue::ARRAY_OBJECTS, &ch, 8);
    int32_t count = 3;
    std::memcpy(arr.data() + ue::ARRAY_COUNT, &count, 4);
    p.allow(pool.data(), pool.size());
    p.allow(block.data(), block.size());
    p.allow(cls.data(), cls.size());
    p.allow(cdo.data(), cdo.size());
    p.allow(obj.data(), obj.size());
    p.allow(arr.data(), arr.size());
    p.allow(chunk.data(), chunk.size());
    p.allow(chunks, sizeof chunks);
    Reflection r(p, reinterpret_cast<uintptr_t>(arr.data()), reinterpret_cast<uintptr_t>(pool.data()));
    expect(r.name(n_none) == "None" && r.name(n_class, 3) == "SaveGameHandler_2", "names decode, with their number");
    expect(r.count() == 3 && r.object(1) == 0 && r.class_name(items[2]) == "SaveGameHandler",
           "objects and their class names read");
    expect(r.find_by_class("SaveGameHandler") == items[2], "a class's live object is found, past its default object");
    expect(r.find_by_class("RaceSimManager") == 0, "a class with no object finds nothing");
    expect(r.find_name("SaveGameHandler") == n_class && !r.find_name("Nope"), "a name in the pool gives its index");
    expect(r.name(5u << 16) == "", "a block that is not there reads as nothing");
}

static void flow()
{
    using namespace f1m;
    Fake p;
    Live l;
    Events ev;
    std::vector<uint8_t> view(0x40, 0), gem(0x2c0, 0), pool(0x100, 0), block(0x40, 0), cls(0x40, 0);
    auto g = reinterpret_cast<uintptr_t>(gem.data());
    auto header = static_cast<uint16_t>(16 << 6);
    std::memcpy(block.data(), &header, 2);
    std::memcpy(block.data() + 2, "GameEventManager", 16);
    auto b = reinterpret_cast<uintptr_t>(block.data()), c = reinterpret_cast<uintptr_t>(cls.data());
    std::memcpy(pool.data() + ue::POOL_BLOCKS, &b, 8);
    std::memcpy(gem.data() + ue::OBJ_CLASS, &c, 8);
    for (auto *v : {&view, &gem, &pool, &block, &cls})
        p.allow(v->data(), v->size());
    auto rows = all_rows();
    rows["ue.name_pool"].address = reinterpret_cast<uintptr_t>(pool.data());
    auto t = table();
    l.start(&p, rows, t, ev.emit(), [](const std::string &) {});
    std::memcpy(view.data() + 0x38, &g, 8);
    expect(l.on_advance_pressed(reinterpret_cast<uintptr_t>(view.data())), "Continue advances while not held");
    l.flow_hold("waiting for the host");
    expect(!l.on_advance_pressed(reinterpret_cast<uintptr_t>(view.data())) &&
               ev.has(SWOFTY_F1M_EVENT_CONTINUE_PRESSED, "waiting for the host"),
           "while held, Continue is kept and reported with the reason");
    l.flow_release();

    int days_left = 0;
    std::vector<std::vector<uintptr_t>> advanced;
    p.fns[at(rows, "career.flow.is_advancing")] = [&](uintptr_t, uintptr_t, uintptr_t) { return uintptr_t(days_left > 0); };
    p.fns[at(rows, "career.flow.advance_days")] = [&](uintptr_t a, uintptr_t b, uintptr_t c) {
        advanced.push_back({a, b, c});
        days_left = 1;
        return uintptr_t(0);
    };
    p.fns[at(rows, "career.flow.request_stop")] = [&](uintptr_t, uintptr_t, uintptr_t) {
        days_left = 0;
        return uintptr_t(0);
    };
    l.on_day_end(100);
    expect(ev.has(SWOFTY_F1M_EVENT_DAY_ADVANCED, "\"day\":100"), "each day end is reported");
    Answer a;
    expect(l.flow_advance_to(100, a.done()).code == Code::refused, "a day that has passed is refused");
    expect(l.flow_advance_to(103, a.done()).ok(), "advance_to is queued");
    expect(l.flow_advance_to(104, a.done()).code == Code::busy, "one advance_to at a time");
    l.on_engine_tick();
    expect(advanced.size() == 1 && advanced[0] == std::vector<uintptr_t>{g, 3, 1},
           "AdvanceDays runs on the event manager for the day count");
    Answer busy;
    expect(l.career_import(std::string("SQLite format 3\0", 16), SWOFTY_F1M_IMPORT_LIVE, busy.done()).ok(),
           "a career import queues while days advance");
    l.on_engine_tick();
    expect(busy.called && busy.status.code == Code::busy && has(busy.status.reason, "advancing"),
           "career.live is busy while days advance");
    l.on_day_end(101);
    l.on_day_end(102);
    l.on_engine_tick();
    expect(!a.called, "the run goes on until the guard stops it");
    l.on_day_end(103);
    l.on_engine_tick();
    expect(a.called && a.status.ok() && has(a.result, "\"stopped_by\":\"day\"") &&
               ev.has(SWOFTY_F1M_EVENT_ADVANCED, "\"day\":103"),
           "the day-end guard stops the run on the day, and the day reached matches");

    a = {};
    l.flow_advance_to(110, a.done());
    l.on_engine_tick();
    l.on_can_advance_day(false);
    days_left = 0;
    l.on_day_end(105);
    l.on_engine_tick();
    expect(a.called && a.status.ok() && has(a.result, "\"stopped_by\":\"blocker\"") && has(a.result, "\"day\":105"),
           "a run the game stops reports the blocker and where it stopped");

    a = {};
    l.flow_advance_to(107, a.done());
    l.on_engine_tick();
    p.fns[at(rows, "career.flow.request_stop")] = [&](uintptr_t, uintptr_t, uintptr_t) { return uintptr_t(0); };
    l.on_day_end(107);
    l.on_day_end(108);
    days_left = 0;
    l.on_engine_tick();
    expect(a.called && a.status.code == Code::failed && has(a.status.reason, "stopped at day 108, not day 107"),
           "a run that does not stop on the day fails clearly");
}

static void ai_base()
{
    using namespace f1m;
    Fake p;
    Live l;
    auto t = table();
    std::vector<std::string> lines;
    l.start(&p, all_rows(), t, nullptr, [&](const std::string &s) { lines.push_back(s); });
    lines.clear();
    l.set_track_bases({{30, 16}, {32, 5}});
    expect(l.on_ai_setup_track(30) == 16 && l.on_ai_setup_track(32) == 5, "a slot with a base reads its base's tables");
    expect(l.on_ai_setup_track(31) == 0, "a slot without a base is left as it is");
    expect(l.on_ai_setup_track(0) == 0 && l.on_ai_setup_track(16) == 0 && l.on_ai_setup_track(26) == 0,
           "ids in the AI tables are never changed");
    expect(lines.size() == 3 && has(lines[0], "track 16's tables for track 30") && has(lines[2], "track 31 has no base"),
           "each id is logged once");
    l.on_ai_setup_track(30);
    expect(lines.size() == 3, "a second sight of an id logs nothing");
}

static void humans()
{
    using namespace f1m;
    Live l;
    std::string result, json;
    expect(l.set_human_teams("[3, 7]", &result).ok() && has(result, "career_load"), "human teams before a career loads");
    expect(l.on_ai_team_filter(1) && !l.on_ai_team_filter(3) && !l.on_ai_team_filter(7),
           "the filter keeps human teams off the AI list");
    expect(l.human_teams(&json).ok() && json == "[3,7]", "human_teams answers what the last list build applied");
    expect(l.set_human_teams("[3]", &result).ok() && has(result, "next_load"),
           "after a list build a change applies at the next load");
    expect(l.human_teams(&json).ok() && json == "[3,7]", "until then the last build's teams stay in effect");
    expect(l.set_human_teams("{}", &result).code == Code::refused && l.set_human_teams("[\"x\"]", &result).code == Code::refused,
           "team ids are a list of numbers");
}

static void base64_round_trip()
{
    std::string raw = std::string("SQLite format 3\0\x01\xff", 18), back;
    auto text = f1m::ws::base64(reinterpret_cast<const uint8_t *>(raw.data()), raw.size());
    expect(f1m::ws::unbase64(text, &back) && back == raw, "career bytes round-trip through base64");
    expect(!f1m::ws::unbase64("a$b=", &back) && !f1m::ws::unbase64("ab=c", &back), "text that is not base64 is refused");
}

int main()
{
    database();
    resolver();
    hooks();
    controllers();
    time_scale();
    race();
    career();
    reflection();
    flow();
    ai_base();
    humans();
    base64_round_trip();
    return check::done("f1m live");
}
