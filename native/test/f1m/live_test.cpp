// Host unit test of the core's side of the running game (native/f1m/core: live, race, career, ue) over a fake
// platform: plain memory for the game's, fake functions for its calls, and a record of the hooks. Covers the shipped
// database's rows and the capability status they give, the hooks each capability puts in and what a failed one turns
// off, the controller mapping, the time-scale filter, the race commands and frame, the career export and import
// steps, the reflection layer over a fake name pool and object array, career.flow's hold and advance_to, and
// career.humans' filter.
#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <climits>
#include <cstring>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <set>
#include <string>
#include <thread>
#include <vector>

#include <swofty/json.hpp>

#include "capabilities.hpp"
#include "career.hpp"
#include "core.hpp"
#include "live.hpp"
#include "log.hpp"
#include "queue.hpp"
#include "race.hpp"
#include "sites.hpp"
#include "state.hpp"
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
    uint32_t thread = 7;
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
    uintptr_t fourth = 0;
    bool call4(uintptr_t fn, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t d, uintptr_t *ret) override
    {
        fourth = d;
        return call(fn, a, b, c, ret);
    }
    float last_float = 0;
    bool call_float(uintptr_t fn, uintptr_t a, float x, uintptr_t *ret) override
    {
        last_float = x;
        return call(fn, a, 0, 0, ret);
    }
    bool call_float3(uintptr_t fn, uintptr_t a, uintptr_t b, float x, uintptr_t d, uintptr_t *ret) override
    {
        last_float = x;
        fourth = d;
        return call(fn, a, b, 0, ret);
    }
    std::array<uintptr_t, 6> last6{};
    bool call6(uintptr_t fn, const std::array<uintptr_t, 6> &args, uintptr_t *ret) override
    {
        last6 = args;
        return call(fn, args[0], args[1], args[2], ret);
    }
    bool try_lock(uintptr_t) override
    {
        if (held_elsewhere)
            return false;
        locks++;
        return true;
    }
    void unlock(uintptr_t) override { unlocks++; }
    uint32_t thread_id() override { return thread; }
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
// FMemory::Malloc and Free at two of the fake game's addresses.
struct GameHeap {
    std::map<uintptr_t, std::unique_ptr<uint8_t[]>> blocks;
    int bad_frees = 0;

    GameHeap(Fake &p, uintptr_t malloc_at, uintptr_t free_at)
    {
        p.fns[malloc_at] = [this, &p](uintptr_t n, uintptr_t, uintptr_t) {
            auto block = std::make_unique<uint8_t[]>(n);
            auto ptr = reinterpret_cast<uintptr_t>(block.get());
            p.allow(block.get(), n);
            blocks[ptr] = std::move(block);
            return ptr;
        };
        p.fns[free_at] = [this](uintptr_t ptr, uintptr_t, uintptr_t) {
            bad_frees += ptr && !blocks.erase(ptr);
            return uintptr_t(0);
        };
    }
    bool owns(uintptr_t ptr) const { return blocks.count(ptr) != 0; }
};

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
f1m::CapabilityTable table(const f1m::Arm &arm = arm_all(), bool slots = false, std::string lifted = {})
{
    f1m::TableInputs in;
    in.build = "Steam 1.11.0";
    in.arm = arm;
    if (slots)
        in.loader["track.slots"] = "ok";
    in.row_missing = [lifted](const std::string &row) {
        if (row == lifted)
            return std::string();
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
    expect(capability_defs().size() == 19, "nineteen capabilities, with career.humans, career.looks, career.guard, track.slots, "
                                           "track.ai_base, track.guard, heap.guard, sql.guard, track.entry, track.fallback and "
                                           "career.advance_lock and string.guard");
    auto t = table();
    expect(t.status("game").ok() && t.status("career.live").ok() && t.status("race.read").ok() && t.status("race.control").ok() &&
               t.status("race.puppet").ok() && t.status("career.flow").ok() && t.status("career.humans").ok(),
           "with the shipped rows resolved, every capability is ok");
    expect(t.status("career.humans").ok(), "career.humans is on with the deadline primitives (audit, handback) in");
    Arm a = arm_all();
    Grant g;
    g.capabilities = {"race.puppet", "career.live"};
    std::string mp = "swofty.mp";
    expect(t.check_call("race.puppet", "apply", a, &mp, &g).reason == "race.puppet.writes",
           "puppet.apply waits on race.puppet.writes");
    expect(t.check_call("race.read", "fields", a, &mp, &g).ok(),
           "the frame's fields run now that re's box read-back put the rows at L3");
    expect(t.check_call("race.puppet", "incidents", a, &mp, &g).reason == "race.incidents",
           "puppet.incidents waits on race.incidents");
    expect(t.check_call("race.puppet", "begin", a, &mp, &g).ok(), "puppet.begin with the grant may run");
    expect(t.check_call("career.live", "save_slot", a, &mp, &g).ok(),
           "save_slot has its rows (the career.slots gate is lifted for the box-only run 2 build)");
    expect(t.check_call("game", "state", a, &mp, nullptr).ok(), "game.state has its rows");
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
        expect(p.hooked(Hook::team_data_build) && p.hooked(Hook::team_row_copy),
               "career.guard puts in the team data build and the team row copy");
        size_t build_at = 0, copy_at = 0, n = 0;
        for (const auto &[h, a] : p.hooks) {
            n++;
            if (h == Hook::team_data_build)
                build_at = n;
            if (h == Hook::team_row_copy)
                copy_at = n;
        }
        expect(build_at && copy_at && build_at < copy_at,
               "the build goes in before the copy, so a zeroed row never reaches the game's build");
        expect(p.hooked(Hook::track_guard), "track.guard puts its guarded instruction in");
        expect(game_queue().available(), "with the engine tick hooked the queue is on");
        size_t hooked = 0;
        for (const auto &[h, a] : p.hooks)
            if (h == Hook::controller_for)
                hooked = a;
        expect(hooked == rows.at("race.control.controller_for").site, "the controller hook goes at the call's site");
        uintptr_t da_at = 0, setup_at = 0;
        for (const auto &[h, a] : p.hooks) {
            if (h == Hook::car_da_load)
                da_at = a;
            if (h == Hook::car_setup)
                setup_at = a;
        }
        expect(da_at == rows.at("car.setup.da_call").site && setup_at == rows.at("car.setup.func").address,
               "career.looks puts in the car data asset relay at its call and the car setup hook");
        l.rows_resolved({});
        size_t looks_hooks = 0;
        for (const auto &[h, a] : p.hooks)
            looks_hooks += h == Hook::car_da_load || h == Hook::car_setup;
        expect(looks_hooks == 2, "a later pass over late rows does not put the car setup hooks in a second time");
    }
    {
        Fake p;
        p.fail = {Hook::car_da_load};
        Live l;
        auto t = table();
        std::vector<std::string> lines;
        l.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
        expect(t.status("career.looks").ok() && !p.hooked(Hook::car_setup) &&
                   std::any_of(lines.begin(), lines.end(),
                               [](const std::string &s) {
                                   return s.find("career.looks writes the class defaults for it instead") != std::string::npos;
                               }),
               "a car setup hook that does not go in leaves career.looks on, writing the class defaults: the hooks are optional");
    }
    {
        Fake p;
        p.fail = {Hook::team_data_build};
        Live l;
        auto t = table();
        l.start(&p, rows, t, nullptr, [](const std::string &) {});
        expect(!t.status("career.guard").ok() && !p.hooked(Hook::team_row_copy) && t.status("race.control").ok(),
               "without the build hook the copy hook stays out, and only career.guard goes off");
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
            none = none && (!s.ok() || n == "track.guard" || n == "heap.guard" || n == "sql.guard" || n == "track.entry" ||
                            n == "track.fallback" || n == "career.advance_lock" || n == "string.guard");
        expect(none && t.status("track.guard").ok() && !game_queue().available(),
               "without the engine tick nothing runs but the guard, which needs none");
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
        expect(p.hooks.empty() && std::none_of(lines.begin(), lines.end(),
                                               [](const std::string &s) { return s.find(": in") != std::string::npos; }),
               "an arm of only track.slots puts no hook in the game");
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

static void setup_args()
{
    using namespace f1m;
    std::string why;
    const Command *c = command("setup_update");
    expect(c && c->args == CommandArgs::setup, "setup_update takes the setup args");
    auto ok = command_params(*c, R"({"frontWingAngle": 5.5, "toe": 0.25})", &why);
    expect(ok && ok->setup && ok->setup->values[0] && *ok->setup->values[0] == 5.5f && ok->setup->values[4] &&
               !ok->setup->values[1] && !ok->setup->locked,
           "the keys set the values they name and leave the rest");
    expect(!command_params(*c, R"({"fuel": 3})", &why) && has(why, "not a setup key"), "an unknown key is refused");
    expect(!command_params(*c, R"({"camber": 9})", &why) && has(why, "camber"), "a value outside the UI's range is refused");
    expect(!command_params(*c, R"({"toe": "x"})", &why), "a value that is not a number is refused");
    expect(!command_params(*c, R"({"locked": 1, "toe": 0.5})", &why) && has(why, "locked"), "locked is a boolean");
    expect(!command_params(*c, R"({"locked": true})", &why) && has(why, "at least one"), "a setup needs a key");
    expect(setup::block(0x1000, 0) == 0x1000 + 0xb68 && setup::block(0x1000, 5) == 0x1000 + 0xb68 + 2 * 0x4280 + 0x2120,
           "a car's block: team (car >> 1) and seat (car & 1)");
    std::array<uint8_t, setup::SIZE> cur{};
    float fw = 4, rw = 12, arb = 5, cam = 3, toe = 0.5f, fuel = 80;
    std::memcpy(cur.data() + setup::FUEL, &fuel, 4);
    std::memcpy(cur.data() + setup::FRONT_WING, &fw, 4);
    std::memcpy(cur.data() + setup::REAR_WING, &rw, 4);
    std::memcpy(cur.data() + setup::ANTI_ROLL, &arb, 4);
    std::memcpy(cur.data() + setup::CAMBER, &cam, 4);
    std::memcpy(cur.data() + setup::TOE, &toe, 4);
    SetupArgs front;
    front.values[0] = 6.0f;
    front.locked = true;
    auto applied = apply_setup(cur, front, &why);
    float got = 0;
    if (applied)
        std::memcpy(&got, applied->data() + setup::FRONT_WING, 4);
    expect(applied && got == 6.0f, "a locked car may change its front wing");
    SetupArgs rear;
    rear.values[1] = 13.0f;
    rear.locked = true;
    expect(!apply_setup(cur, rear, &why) && has(why, "parc ferme"), "a locked car may not change its rear wing");
    rear.agree_break = true;
    expect(apply_setup(cur, rear, &why).has_value(), "agreeing to break parc ferme lets the rear wing change");
    SetupArgs same;
    same.values[1] = 12.0f;
    same.locked = true;
    expect(apply_setup(cur, same, &why).has_value(), "a value that stays the same is no change while locked");
    SetupArgs open;
    open.values[3] = 3.25f;
    auto opened = apply_setup(cur, open, &why);
    float cam2 = 0;
    if (opened)
        std::memcpy(&cam2, opened->data() + setup::CAMBER, 4);
    expect(opened && cam2 == 3.25f, "an open car sets the camber");
}

static void stage_gate()
{
    using namespace f1m;
    auto rows = all_rows();
    Fake p;
    Live l;
    auto t = table();
    l.start(&p, rows, t, nullptr, [](const std::string &) {});
    expect(p.hooked(Hook::stage_proceed), "the stage proceed hook goes in (race.gate)");
    std::vector<uint8_t> wk(0x3000, 0);
    p.allow(wk.data(), wk.size());
    auto w = reinterpret_cast<uintptr_t>(wk.data());
    int replays = 0;
    l.set_stage_replay([&](uintptr_t at) {
        if (at == w)
            replays++;
    });
    auto done = [](const Status &, std::string) {};
    wk[stage::INNER_STEP] = stage::PRE_STAGE_UI;
    expect(l.on_stage_proceed(w), "a proceed runs while the gate is not armed");
    wk[stage::INNER_STEP] = 3;
    expect(l.gate_arm(true, done).ok() && l.on_stage_proceed(w), "armed, a proceed outside pre-session runs untouched");
    wk[stage::INNER_STEP] = stage::PRE_STAGE_UI;
    expect(!l.on_stage_proceed(w), "armed, the pre-session proceed is held");
    expect(!l.on_stage_proceed(w) && replays == 0, "a second proceed while held is deferred, not run");
    game_queue().drain();
    expect(l.gate_release(false, "test", [&](const Status &st, std::string) { expect(st.ok(), "release answers"); }).ok(),
           "release is queued");
    game_queue().drain();
    expect(replays == 1, "a release replays the held proceed exactly once");
    expect(l.on_stage_proceed(w) == false, "after release, the next pre-session proceed is held again while armed");
    expect(l.gate_arm(false, done).ok(), "disarm is accepted");
    game_queue().drain();
    expect(replays == 2, "disarming a held gate replays the proceed");
    wk[stage::INNER_STEP] = stage::PRE_STAGE_UI;
    expect(l.on_stage_proceed(w), "disarmed, the pre-session proceed runs");
    expect(replays == 2, "nothing is replayed without a hold");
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
    auto named = parse_layers("[\"pit_options\", \"strategy\", \"notifications\", \"car_modals\", 9]", &why);
    expect(named && *named == std::vector<uint8_t>({8, 7, 19, 3, 17, 18, 9}),
           "the documented names map to the game's pause layers");
    expect(!parse_layers("[\"pit_optionz\"]", &why) && why.find("pit_optionz") != std::string::npos,
           "an unknown name is refused by name");
    f.set(*named);
    expect(!f.push(8, true, 0.0f) && !f.push(19, true, 0.0f) && !f.push(18, true, 0.0f) && f.push(2, true, 0.0f),
           "named layers skip their pause and leave the user's own pause");
}

static void race()
{
    using namespace f1m;
    Fake p;
    Live l;
    Events ev;
    auto rows = all_rows();
    rows.erase("race.cmd.args");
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
               f["cars"][2]["driver_commands"]["pace"].as_int() == 4 && !f["unavailable"].contains("fields"),
           "the frame has the session, each car's team, control and driver commands, and no longer lacks fields");

    std::vector<std::vector<uintptr_t>> calls;
    auto record = [&](const char *row) {
        p.fns[at(rows, row)] = [&calls](uintptr_t a, uintptr_t b, uintptr_t c) {
            calls.push_back({a, b, c});
            return uintptr_t(0);
        };
    };
    for (const char *r : {"race.cmd.pace", "race.cmd.pit_release", "race.sim.retire", "race.cmd.retire", "race.cmd.tyre_select",
                          "race.cmd.setup_submit", "race.cmd.set_playback_rate", "race.cmd.pit_request", "race.cmd.fuel_load",
                          "race.cmd.quali_replace_part"})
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
    expect(l.command(1, "setup_update", "{}", a.done()).reason == "race.cmd.args", "a command with unmapped args is unavailable");
    a = {};
    l.command(2, "tyre_select", "{\"value\": 4}", a.done());
    l.on_engine_tick();
    expect(a.status.ok() && calls.back() == std::vector<uintptr_t>{handlers, 2, 4},
           "tyre_select passes the car and the tyre set, as SelectedTyreChanged(carID, tyreID)");
    expect(l.command(2, "tyre_select", "null", a.done()).code == Code::refused, "tyre_select needs a tyre set");
    a = {};
    l.command(1, "setup_submit", "{\"value\": 9}", a.done());
    l.on_engine_tick();
    expect(a.status.ok() && calls.back() == std::vector<uintptr_t>{handlers, 1, 0},
           "setup_submit passes only the car, as SubmitActiveSessionSetup(carID)");
    a = {};
    l.command(2, "pit_request", "{\"tyre\": 3, \"penalty\": true}", a.done());
    l.on_engine_tick();
    expect(a.status.ok() && p.last6 == std::array<uintptr_t, 6>{handlers, 2, 1, 3, 0, 1},
           "pit_request passes (car, change_tyres, tyre, change_parts, serve_penalty), as PitStopRequested");
    a = {};
    l.command(2, "pit_request", "{\"parts\": true}", a.done());
    l.on_engine_tick();
    expect(a.status.ok() && p.last6 == std::array<uintptr_t, 6>{handlers, 2, 0, 0, 1, 0},
           "a pit stop for parts alone keeps the tyres");
    expect(l.command(2, "pit_request", "{}", a.done()).code == Code::refused &&
               l.command(2, "pit_request", "{\"tyre\": 300}", a.done()).code == Code::refused &&
               l.command(2, "pit_request", "[1]", a.done()).code == Code::refused,
           "a pit stop with nothing to do, a tyre set out of range or args that are not an object is refused");
    a = {};
    l.command(1, "fuel_load", "{\"fuel\": 42.5, \"laps\": 12}", a.done());
    l.on_engine_tick();
    expect(a.status.ok() && calls.back() == std::vector<uintptr_t>{handlers, 1, 0} && p.last_float == 42.5f && p.fourth == 12,
           "fuel_load passes the fuel as a float (xmm2) and the laps (r9), as FuelLoadChange(carID, fuelLoad, laps)");
    expect(l.command(1, "fuel_load", "{\"laps\": 3}", a.done()).code == Code::refused &&
               l.command(1, "fuel_load", "{\"fuel\": 250}", a.done()).code == Code::refused &&
               l.command(1, "fuel_load", "{\"fuel\": 20, \"laps\": -1}", a.done()).code == Code::refused,
           "fuel_load needs 0..200 kg and 0..1000 laps");
    a = {};
    l.command(0, "quali_replace_part", "{\"part\": 5}", a.done());
    l.on_engine_tick();
    expect(a.status.ok() && calls.back() == std::vector<uintptr_t>{handlers, 0, 5} && p.fourth == 1,
           "quali_replace_part passes (car, part, toggled), replacing unless told not to");
    a = {};
    l.command(0, "quali_replace_part", "{\"part\": 5, \"replace\": false}", a.done());
    l.on_engine_tick();
    expect(a.status.ok() && p.fourth == 0, "quali_replace_part with replace false takes the part off the list");
    expect(l.command(0, "quali_replace_part", "{}", a.done()).code == Code::refused, "quali_replace_part needs a part");
    a = {};
    expect(l.command(NO_CAR, "playback_rate", "{\"value\": 4}", a.done()).ok(), "playback_rate with car null is queued");
    l.on_engine_tick();
    expect(a.status.ok() && calls.back() == std::vector<uintptr_t>{handlers, 0, 0} && p.last_float == 4.0f &&
               has(a.result, "\"rate\":4") && has(a.result, "\"puppeted\":false"),
           "playback_rate calls the game's SetPlaybackRate(this, rate) with the rate as a float");
    expect(l.command(1, "playback_rate", "{\"value\": 4}", a.done()).code == Code::refused,
           "playback_rate with a car is refused");
    expect(l.command(NO_CAR, "playback_rate", "{\"value\": 0}", a.done()).code == Code::refused &&
               l.command(NO_CAR, "playback_rate", "{\"value\": 65}", a.done()).code == Code::refused &&
               l.command(NO_CAR, "playback_rate", "\"fast\"", a.done()).code == Code::refused,
           "a rate outside 0 < r <= 64 is refused");
    expect(l.command(NO_CAR, "pace", "{\"value\": 2}", a.done()).code == Code::refused, "a car's order with car null is refused");
    l.puppet(true);
    a = {};
    l.command(NO_CAR, "playback_rate", "0.5", a.done());
    l.on_engine_tick();
    expect(a.status.ok() && p.last_float == 0.5f && has(a.result, "\"puppeted\":true"),
           "while puppeted a member applies the host's rate to its own game, and says it is puppeted");
    l.puppet(false);
    expect(l.command(1, "pace", "null", a.done()).code == Code::refused, "pace needs a value");
    expect(l.command(1, "warp", "null", a.done()).code == Code::refused, "an unknown command is refused");
    expect(l.command(-1, "pace", "3", a.done()).code == Code::refused, "a negative car is refused");

    expect(l.on_sim_step(s), "the sim steps by itself");
    l.puppet(true);
    expect(!l.on_sim_step(s), "while puppeted its step is skipped");
    l.puppet(false);
    expect(l.no_pause_layers("[2]").ok() && !l.on_time_scale_push(2, true, 0.0f) && !l.on_time_scale_pop(2),
           "no_pause_layers filters the shared time-scale setter");
    expect(l.no_pause_layers("[\"pit_options\",\"strategy\",\"notifications\",\"car_modals\"]").ok() &&
               !l.on_time_scale_push(8, true, 0.0f) && !l.on_time_scale_push(3, true, 0.0f) &&
               l.on_time_scale_push(2, true, 0.0f),
           "no_pause_layers takes the documented names");
    expect(l.no_pause_layers("[\"menus\"]").code == Code::refused, "an unknown layer name refuses the call");
    expect(pit_release_refusal(0, 0) == std::nullopt, "no block, no hold: the game releases");
}

static void race_fields()
{
    using namespace f1m;
    Fake p;
    Live l;
    Events ev;
    auto rows = all_rows();
    auto t = table(arm_all(), false, "race.read.fields");
    l.start(&p, rows, t, ev.emit(), [](const std::string &) {});
    std::vector<uint8_t> sim(0xa04600, 0), session(0x5d610, 0), actor(cardata::CAR_DATA + cardata::SIZE, 0);
    auto s = reinterpret_cast<uintptr_t>(sim.data());
    p.allow(sim.data(), sim.size());
    p.allow(session.data(), session.size());
    p.allow(actor.data(), actor.size());
    auto put = [](std::vector<uint8_t> &to, uintptr_t off, auto v) { std::memcpy(to.data() + off, &v, sizeof v); };
    put(sim, sim::SESSION, reinterpret_cast<uintptr_t>(session.data()));
    session[sim::COUNT] = 2;
    put(sim, sim::SECOND, 3.0f);
    for (unsigned i = 0; i < 2; i++)
        put(sim, sim::CARS + i * sim::CAR_STRIDE + sim::CAR_INDEX, uint8_t(i));
    put(sim, cardata::CAR_ACTORS + 8, reinterpret_cast<uintptr_t>(actor.data()));
    actor[cardata::ACTOR_SIM_ID] = 1;
    auto car = [&](uintptr_t off, auto v) { put(actor, cardata::CAR_DATA + off, v); };
    car(cardata::RACE_POS, int32_t(3));
    car(cardata::LAP_COUNT, int32_t(7));
    car(cardata::LAP_PROGRESS, 0.5f);
    car(cardata::COMPLETE, uint8_t(1));
    car(cardata::PIT_STATE, uint8_t(4));
    car(cardata::TYRE_COMPOUND, uint8_t(2));
    car(cardata::TYRE_WEAR, uint8_t(37));
    car(cardata::FUEL, 55.5f);
    car(cardata::GAP_TO_LEADER, 1.5f);
    car(cardata::ENGINE_WEAR, uint8_t(12));
    car(cardata::SECTOR_TIMES + cardata::SECTOR_STRIDE, 31.25f);
    car(cardata::SECTOR_TIMES + cardata::SECTOR_STRIDE + cardata::SECTOR_STATE, uint8_t(2));
    car(cardata::SPEED_KPH, int32_t(250));
    for (int i = 0; i < 3; i++)
        car(cardata::POSITION + i * 8, std::array<double, 3>{100.5, -20.0, 3.0}[i]);
    car(cardata::ORIENTATION + 2 * 8, 0.5);
    car(cardata::ORIENTATION + 3 * 8, 0.75);

    put(sim, sim::CLOCK, 12.5f);
    l.on_race_tick(s);
    size_t poses =
        std::count_if(ev.got.begin(), ev.got.end(), [](const auto &e) { return e.first == SWOFTY_F1M_EVENT_RACE_POSE; });
    l.on_race_tick(s);
    expect(poses == 1 && std::count_if(ev.got.begin(), ev.got.end(),
                                       [](const auto &e) { return e.first == SWOFTY_F1M_EVENT_RACE_POSE; }) == 1,
           "race.pose goes out at most every 33 ms");
    swofty::json::Error perr;
    std::string pose_data;
    for (const auto &e : ev.got)
        if (e.first == SWOFTY_F1M_EVENT_RACE_POSE)
            pose_data = e.second;
    auto pv = swofty::json::parse(pose_data, &perr);
    expect(perr.ok() && pv["poses"].size() == 1 && pv["poses"][0]["car"].as_int() == 1 &&
               pv["poses"][0]["at"].as_int() == 12500 && pv["poses"][0]["position"][0].as_double() == 100.5 &&
               pv["poses"][0]["orientation"][3].as_double() == 0.75 && pv["poses"][0].size() == 4,
           "race.pose is {poses: [{car, at (sim clock ms), position, orientation}]}, the cars that read");
    std::string json;
    expect(l.frame(&json).ok(), "a frame");
    swofty::json::Error err;
    auto f = swofty::json::parse(json, &err);
    const auto &c1 = f["cars"][1];
    expect(err.ok() && c1["position"].as_int() == 3 && c1["lap"].as_int() == 7 && c1["lap_progress"].as_double() == 0.5 &&
               c1["complete"].as_int() == 1 && c1["pit_state"].as_int() == 4 && c1["tyre"]["compound"].as_int() == 2 &&
               c1["tyre"]["wear"].as_int() == 37 && c1["fuel"].as_double() == 55.5 && c1["gap_to_leader"].as_double() == 1.5 &&
               c1["wear"]["engine"].as_int() == 12 && c1["times"]["sectors"][1]["time"].as_double() == 31.25 &&
               c1["times"]["sectors"][1]["state"].as_int() == 2,
           "with the gate lifted each car carries its FCarData standing, tyres, fuel, gaps, wear and times");
    expect(c1["pose"]["position"][0].as_double() == 100.5 && c1["pose"]["position"][1].as_double() == -20.0 &&
               c1["pose"]["orientation"][3].as_double() == 0.75 && c1["pose"]["speed_kph"].as_int() == 250,
           "and its pose: world position (cm), orientation (x, y, z, w) and speed");
    expect(!f["cars"][0].contains("position") && !f["unavailable"].contains("fields"),
           "a car with no actor has no fields, and the frame no longer says fields are missing");
    expect(ev.has(SWOFTY_F1M_EVENT_RACE_TICK, "\"lap_progress\":0.5"), "race.tick carries the fields too");
    actor[cardata::ACTOR_SIM_ID] = 5;
    l.frame(&json);
    expect(!swofty::json::parse(json, &err)["cars"][1].contains("position"),
           "an actor whose SimCarID is another car's is not read");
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
    std::vector<uintptr_t> freed;
    p.fns[0x600] = [&](uintptr_t ptr, uintptr_t, uintptr_t) {
        freed.push_back(ptr);
        return uintptr_t(0);
    };
    CareerSites with_free = s;
    with_free.free = 0x600;
    bytes.clear();
    expect(export_career(p, with_free, h, &bytes).ok() && bytes == image && freed.size() == 2 &&
               freed[0] == reinterpret_cast<uintptr_t>(image.data()) && freed[1] == reinterpret_cast<uintptr_t>(&game_copy),
           "with FMemory::Free the export frees the game's image after the copy, its data and then the array");
    game_copy.num = 0;
    freed.clear();
    expect(export_career(p, with_free, h, &bytes).code == Code::failed && freed.size() == 2, "an image it refuses is freed too");
    game_copy.num = static_cast<int32_t>(image.size());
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
    // The game's allocator, and a LoadImage that keeps the image's data as the database manager's file store does.
    GameHeap heap(p, 0x700, 0x600);
    s.malloc = 0x700;
    s.free = 0x600;
    uintptr_t stored = 0;
    auto keeps = [&](uintptr_t, uintptr_t img, uintptr_t) {
        steps.push_back("load");
        auto *arr = *reinterpret_cast<ByteArray **>(img);
        loaded.assign(reinterpret_cast<char *>(arr->data), static_cast<size_t>(arr->num));
        stored = reinterpret_cast<uintptr_t>(arr->data);
        *arr = {};
        return uintptr_t(1);
    };
    auto reads = p.fns[0x300];
    p.fns[0x300] = keeps;
    expect(import_career(p, s, h, image.data(), image.size()).ok() && loaded == image && heap.owns(stored) &&
               heap.blocks.size() == 1,
           "the image data the game keeps is the game's own memory, still allocated, and the array around it is freed");
    p.fns[0x300] = reads;
    heap.blocks.clear();
    steps.clear();
    expect(import_career(p, s, h, image.data(), image.size()).ok() && loaded == image && heap.blocks.empty() &&
               steps == std::vector<std::string>{"release", "load", "rebuild"} && handler[career::HANDLER_LOADED] == 1,
           "an import runs the game's steps on the image");
    steps.clear();
    accept = false;
    auto st = import_career(p, s, h, image.data(), image.size());
    expect(st.code == Code::failed && steps == std::vector<std::string>{"release", "load", "failed", "rebuild"} &&
               handler[career::HANDLER_LOADED] == 0,
           "a refused image runs the game's failure step and writes its result, as the game's import does");
    expect(heap.blocks.empty() && heap.bad_frees == 0, "a refused image is freed once");
    p.fns[0x700] = [](uintptr_t, uintptr_t, uintptr_t) { return uintptr_t(0); };
    steps.clear();
    expect(import_career(p, s, h, image.data(), image.size()).code == Code::failed && steps.empty() && p.locks == p.unlocks,
           "without memory for the image the career is left alone and the lock is given back");
    expect(import_career(p, s, h, "not a db at all!", 16).code == Code::refused, "bytes that are not SQLite are refused");
    p.held_elsewhere = true;
    expect(import_career(p, s, h, image.data(), image.size()).code == Code::busy, "an import is busy under another's lock");
    p.held_elsewhere = false;

    Live l;
    auto rows = all_rows();
    auto t = table();
    l.start(&p, rows, t, nullptr, [](const std::string &) {});
    Answer a;
    expect(l.career_import(image, SWOFTY_F1M_IMPORT_RELOAD, a.done()).ok(), "a reload import is queued");
    game_queue().drain();
    expect(a.called && a.status.code == Code::busy, "a reload with no save handler found is busy");
    a = {};
    expect(l.career_import(image, 7, a.done()).code == Code::refused, "an unknown import mode is refused");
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

namespace {

// A fake world for game.state: a name pool, classes with their supers, and the objects from GEngine down.
struct World {
    f1m::Platform *p = nullptr;
    std::vector<uint8_t> pool = std::vector<uint8_t>(0x100, 0), block = std::vector<uint8_t>(f1m::ue::BLOCK_BYTES, 0);
    uint32_t cursor = 2;
    std::vector<std::vector<uint8_t>> objs;
    std::vector<uint8_t> arr = std::vector<uint8_t>(0x40, 0);
    uintptr_t gengine = 0;

    uint32_t name(const std::string &s)
    {
        uint16_t header = static_cast<uint16_t>(s.size() << 6);
        uint32_t off = cursor;
        std::memcpy(block.data() + off, &header, 2);
        std::memcpy(block.data() + off + 2, s.data(), s.size());
        cursor += static_cast<uint32_t>((2 + s.size() + 1) & ~size_t(1));
        return off / f1m::ue::ENTRY_STRIDE;
    }
    uintptr_t obj(size_t size, uintptr_t cls, const std::string &n)
    {
        objs.emplace_back(size, 0);
        auto &o = objs.back();
        uint32_t idx = name(n);
        std::memcpy(o.data() + f1m::ue::OBJ_CLASS, &cls, 8);
        std::memcpy(o.data() + f1m::ue::OBJ_NAME, &idx, 4);
        return reinterpret_cast<uintptr_t>(o.data());
    }
    uintptr_t cls(const std::string &n, uintptr_t super = 0)
    {
        uintptr_t c = obj(0x60, 0, n);
        put(c + f1m::state::STRUCT_SUPER, super);
        return c;
    }
    template <class T> void put(uintptr_t at, T v) { std::memcpy(reinterpret_cast<void *>(at), &v, sizeof v); }
    void allow_all(Fake &f)
    {
        auto b = reinterpret_cast<uintptr_t>(block.data());
        std::memcpy(pool.data() + f1m::ue::POOL_BLOCKS, &b, 8);
        std::memcpy(pool.data() + f1m::ue::POOL_CURSOR, &cursor, 4);
        f.allow(pool.data(), pool.size());
        f.allow(block.data(), block.size());
        f.allow(arr.data(), arr.size());
        for (auto &o : objs)
            f.allow(o.data(), o.size());
        f.allow(&gengine, sizeof gengine);
    }
};

} // namespace

static void game_state()
{
    using namespace f1m;
    Fake p;
    World w;
    w.objs.reserve(64);
    uintptr_t c_mode = w.cls("RaceGameGameMode"), c_mgmt = w.cls("RaceManagementGameMode", c_mode),
              c_bp = w.cls("BP_RaceManagementGameMode_C", c_mgmt), c_menu = w.cls("MainMenuGameMode", c_mode),
              c_sim_mode = w.cls("RaceSimGameMode", c_mode), c_cust = w.cls("CustomisationManager"),
              c_handler = w.cls("SaveGameHandler"), c_db = w.cls("DatabaseManager"), c_ai = w.cls("AITeamsManager"),
              c_events = w.cls("GameEventManager"), c_weekend = w.cls("RaceWeekendManager"), c_sim = w.cls("RaceSimManager");
    uintptr_t engine = w.obj(0xa00, 0, "GameEngine_0"), viewport = w.obj(0x100, 0, "GameViewportClient_0"),
              world = w.obj(0x200, 0, "World_0"), mgmt = w.obj(0x400, c_bp, "BP_RaceManagementGameMode_C_0"),
              cust = w.obj(0x200, c_cust, "CustomisationManager_0"), handler = w.obj(0x250, c_handler, "SaveGameHandler_0"),
              db = w.obj(0x450, c_db, "DatabaseManager_0"), cache = w.obj(0x500, 0, "cache"),
              ai = w.obj(0x170, c_ai, "AITeamsManager_0"), events = w.obj(0x2b8, c_events, "GameEventManager_0"),
              stray = w.obj(0x100, c_ai, "AITeamsManager_1");
    w.gengine = engine;
    w.put(engine + state::ENGINE_VIEWPORT, viewport);
    w.put(viewport + state::VIEWPORT_WORLD, world);
    w.put(world + state::WORLD_GAME_MODE, mgmt);
    w.put(mgmt + state::MODE_CUSTOMISATION, cust);
    w.put(cust + state::CUSTOMISATION_SAVE_HANDLER, handler);
    w.put(handler + state::SAVE_HANDLER_DB, db);
    w.put(mgmt + state::MANAGEMENT_AI_TEAMS, ai);
    w.put(ai + state::AI_TEAMS_EVENT_MANAGER, events);
    w.put(db + state::DB_CACHE, cache);
    w.put(cache + state::CACHE_PLAYER + state::PLAYER_TEAM, int64_t{3});
    w.put(db + state::DB_OWNER_THREAD, uint32_t{7});
    w.allow_all(p);
    int day_calls = 0;
    uintptr_t get_day = 0x7000;
    p.fns[get_day] = [&](uintptr_t a, uintptr_t, uintptr_t) -> uintptr_t {
        day_calls++;
        return a == db ? 0xffffffff00000000ull + 45341 : 0;
    };
    StateRows rows{reinterpret_cast<uintptr_t>(w.arr.data()), reinterpret_cast<uintptr_t>(w.pool.data()),
                   reinterpret_cast<uintptr_t>(&w.gengine), get_day};

    GameState s = read_state(p, rows, true);
    expect(s.screen == Screen::career && s.mode == "BP_RaceManagementGameMode_C",
           "a Blueprint subclass of the management mode is the career screen");
    expect(s.career_loaded && s.team_id == 3 && s.advancing == false && s.saving == false, "team, advancing and saving read");
    expect(s.day == 45341 && day_calls == 1, "the day comes from GetDay(db), its 32 bits");
    auto j = state_json(s, "Steam 1.11.0");
    expect(has(j, "\"screen\":\"career\"") && has(j, "\"team_id\":3") && has(j, "\"day\":45341") &&
               has(j, "\"in_session\":false") && has(j, "\"build\":\"Steam 1.11.0\""),
           "state_json carries the fields");

    w.put(events + state::EVENT_MANAGER_DAYS_LEFT, int32_t{4});
    w.put(handler + state::SAVE_LOCK + state::LOCK_OWNER, uintptr_t{0x1234});
    s = read_state(p, rows, false);
    expect(s.advancing == true && s.saving == true && !s.day && day_calls == 1,
           "days left is advancing, an owned lock is saving, no day unless asked");

    w.put(db + state::DB_OWNER_THREAD, uint32_t{9});
    s = read_state(p, rows, true);
    expect(!s.day && day_calls == 1 && s.team_id == 3, "GetDay is never called while another thread owns the db");
    w.put(db + state::DB_OWNER_THREAD, uint32_t{7});

    w.put(mgmt + state::MANAGEMENT_AI_TEAMS, cust);
    s = read_state(p, rows, false);
    expect(!s.advancing && s.career_loaded, "a hop that reaches the wrong class reads as not there");
    w.put(mgmt + state::MANAGEMENT_AI_TEAMS, stray);
    s = read_state(p, rows, false);
    expect(!s.advancing, "an AITeamsManager with no event manager has no advancing");
    w.put(mgmt + state::MANAGEMENT_AI_TEAMS, ai);

    uintptr_t menu = w.obj(0x400, c_menu, "MainMenuGameMode_0");
    p.allow(reinterpret_cast<void *>(menu), 0x400);
    w.put(menu + state::MODE_CUSTOMISATION, cust);
    w.put(world + state::WORLD_GAME_MODE, menu);
    s = read_state(p, rows, true);
    expect(s.screen == Screen::main_menu && !s.career_loaded && !s.team_id && !s.day && day_calls == 1 && s.saving == true,
           "the main menu has no career and asks no day");

    std::vector<uint8_t> simv(state::SIM_SESSION_STATE + 0x40, 0);
    uintptr_t sim_mode = w.obj(0x460, c_sim_mode, "BP_RaceSimGameMode_C_0"),
              weekend = w.obj(0x2eb00, c_weekend, "RaceWeekendManager_0"), stage_list = w.obj(0x40, 0, "stages"),
              stage = w.obj(0x20, 0, "stage");
    auto sim = reinterpret_cast<uintptr_t>(simv.data());
    w.put(sim + ue::OBJ_CLASS, c_sim);
    p.allow(simv.data(), simv.size());
    for (uintptr_t o : {sim_mode, weekend, stage_list, stage})
        p.allow(reinterpret_cast<void *>(o), o == weekend ? 0x2eb00 : o == sim_mode ? 0x460 : 0x40);
    w.put(world + state::WORLD_GAME_MODE, sim_mode);
    w.put(sim_mode + state::MODE_CUSTOMISATION, cust);
    w.put(sim_mode + state::SIM_MODE_WEEKEND, weekend);
    w.put(sim_mode + state::SIM_MODE_SIM, sim);
    w.put(weekend + state::WEEKEND_EVENT_MANAGER, events);
    w.put(weekend + state::WEEKEND_STAGES + state::STAGES_ARRAY, stage_list);
    w.put(weekend + state::WEEKEND_STAGES + state::STAGES_CURRENT, int32_t{2});
    w.put(stage_list + 2 * 8, stage);
    w.put(stage + state::STAGE_VALUE, uint8_t{9});
    w.put(sim + state::SIM_SESSION_STATE, uint8_t{1});
    uintptr_t c_comms = w.cls("RaceSimNotificationsManager"), comms = w.obj(0x40, c_comms, "RaceSimNotificationsManager_0");
    p.allow(reinterpret_cast<void *>(c_comms), 0x60);
    p.allow(reinterpret_cast<void *>(comms), 0x40);
    w.put(reinterpret_cast<uintptr_t>(w.pool.data()) + ue::POOL_CURSOR, w.cursor);
    w.put(sim_mode + state::SIM_MODE_COMMS, comms);
    s = read_state(p, rows, false);
    expect(s.comms == comms, "a race weekend reads its notifications manager, the radio's this");
    expect(s.screen == Screen::race_weekend && s.weekend_stage == 9 && s.session_state == 1 && s.in_session() &&
               s.career_loaded && s.advancing == true,
           "a race weekend reads its stage, the sim's session state and the event manager through the weekend");
    w.put(weekend + state::WEEKEND_STAGES + state::STAGES_CURRENT, int32_t{-1});
    w.put(sim + state::SIM_SESSION_STATE, uint8_t{3});
    s = read_state(p, rows, false);
    expect(!s.weekend_stage && !s.in_session(), "a stage index out of range reads as none; a complete session is not in session");

    w.put(world + state::WORLD_GAME_MODE, mgmt);
    w.put(events + state::EVENT_MANAGER_DAYS_LEFT, int32_t{0});
    w.put(handler + state::SAVE_LOCK + state::LOCK_OWNER, uintptr_t{0});
    auto all = all_rows();
    all["ue.guobjectarray"].address = rows.objects;
    all["ue.name_pool"].address = rows.names;
    all["ue.gengine"].address = rows.gengine;
    all["game.db.get_day"].address = get_day;
    Live l;
    Events ev;
    auto t = table(arm_of({"game"}));
    std::vector<std::string> lines;
    l.start(&p, all, t, ev.emit(), [&](const std::string &x) { lines.push_back(x); }, "Steam 1.11.0");
    expect(p.hooked(Hook::engine_tick) && !p.hooked(Hook::race_tick) && game_queue().available() && p.hooks.size() == 1,
           "game alone puts in the engine tick and nothing else");
    l.on_engine_tick();
    expect(ev.has(SWOFTY_F1M_EVENT_STATE_CHANGED, "\"screen\":\"career\"") && ev.has(SWOFTY_F1M_EVENT_CAREER_LOADED) &&
               std::count_if(lines.begin(), lines.end(),
                             [](const std::string &x) { return has(x, "engine tick: first call, on thread 7"); }) == 1 &&
               std::count_if(lines.begin(), lines.end(), [](const std::string &x) { return has(x, "state (engine tick 1)"); }) ==
                   1,
           "the first engine tick logs, reads the state and sends state_changed and career_loaded");
    size_t events_before = ev.got.size();
    l.on_engine_tick();
    expect(ev.got.size() == events_before, "no change, no event (and the poll waits its interval)");
    Answer a;
    expect(l.game_state(a.done()).ok() && !a.called, "game.state goes through the game queue");
    game_queue().drain();
    expect(a.called && a.status.ok() && has(a.result, "\"day\":45341") && day_calls == 2, "on the game thread it asks the day");
    expect(has(l.last_state(), "\"day\":45341") && has(l.last_state(), "\"team_id\":3"),
           "the last state keeps the day it learned");
    l.on_day_end(45342);
    expect(has(l.last_state(), "\"day\":45342"), "a day end moves it");

    std::vector<uint8_t> heap(0x400, 0);
    p.allow(heap.data(), heap.size());
    size_t used = 0;
    std::vector<uintptr_t> freed;
    p.fns[at(all, "ue.fmemory_malloc")] = [&](uintptr_t n, uintptr_t, uintptr_t) {
        uintptr_t r = reinterpret_cast<uintptr_t>(heap.data()) + used;
        used += (n + 15) & ~size_t(15);
        return r;
    };
    p.fns[at(all, "ue.fmemory_free")] = [&](uintptr_t ptr, uintptr_t, uintptr_t) {
        freed.push_back(ptr);
        return uintptr_t(0);
    };
    auto fstring = [](uintptr_t f) {
        uintptr_t data = 0;
        int32_t n = 0;
        std::memcpy(&data, reinterpret_cast<const void *>(f), 8);
        std::memcpy(&n, reinterpret_cast<const void *>(f + 8), 4);
        std::string out;
        for (int32_t i = 0; i + 1 < n; i++)
            out.push_back(static_cast<char>(reinterpret_cast<const char16_t *>(data)[i]));
        return out;
    };
    std::string slot;
    uint8_t opt_set = 0;
    uintptr_t kind = 99;
    uint8_t starts_at = 2;
    p.fns[at(all, "career.slots.save")] = [&](uintptr_t h, uintptr_t opt, uintptr_t k) {
        slot = fstring(opt);
        opt_set = *reinterpret_cast<const uint8_t *>(opt + career::OPTIONAL_SET);
        kind = k;
        w.put(h + career::HANDLER_SAVE_STATE, starts_at);
        return uintptr_t(0);
    };
    a = {};
    expect(l.save_slot("Bad Name", a.done()).code == Code::refused, "a slot name outside a-z, 0-9, _ and - is refused");
    expect(l.save_slot("mp-base", a.done()).ok() && !a.called, "save_slot goes through the game queue");
    game_queue().drain();
    expect(
        !a.called && slot == "swofty_mp-base" && opt_set == 1 && kind == career::SAVE_KIND_CAREER && p.fourth != 0,
        "SaveSlot gets the handler, the std's slot as a set TOptional<FString> in the game's memory, a career save, a delegate");
    Answer b;
    expect(l.save_slot("other", b.done()).code == Code::busy, "one career call at a time");
    std::this_thread::sleep_for(std::chrono::milliseconds(300));
    l.on_engine_tick();
    expect(!a.called, "the call waits while the game writes the slot");
    w.put(handler + career::HANDLER_SAVE_STATE, uint8_t{0});
    std::this_thread::sleep_for(std::chrono::milliseconds(300));
    l.on_engine_tick();
    expect(a.called && a.status.ok() && a.result == "{\"name\":\"mp-base\",\"slot\":\"swofty_mp-base\"}",
           "once the handler is idle again the save answers its name and slot");
    starts_at = 0;
    a = {};
    l.save_slot("mp-base", a.done());
    game_queue().drain();
    expect(a.called && a.status.code == Code::refused && has(a.status.reason, "did not start"),
           "a save the game does not start is refused");
    w.put(handler + career::HANDLER_SAVE_STATE, uint8_t{1});
    a = {};
    l.save_slot("mp-base", a.done());
    game_queue().drain();
    expect(a.called && a.status.code == Code::busy, "a save while the game writes its autosave is busy");
    w.put(handler + career::HANDLER_SAVE_STATE, uint8_t{0});

    std::string loaded;
    uintptr_t load_world = 0, params_string = reinterpret_cast<uintptr_t>(heap.data()) + 0x300;
    p.fns[at(all, "career.slots.load_params")] = [&](uintptr_t params, uintptr_t name, uintptr_t) {
        loaded = fstring(name);
        w.put(params + career::START_PARAMS_STRINGS[2], params_string);
        return params;
    };
    p.fns[at(all, "career.slots.start_game")] = [&](uintptr_t wld, uintptr_t, uintptr_t) {
        load_world = wld;
        return uintptr_t(0);
    };
    freed.clear();
    a = {};
    expect(l.load_slot("mp-base", a.done()).ok(), "load_slot goes through the game queue");
    game_queue().drain();
    expect(!a.called && loaded == "swofty_mp-base" && load_world == world && freed.size() == 2 && freed[1] == params_string,
           "InitLoad gets the slot, StartGame the world, and the core frees its name and the params' strings");
    std::this_thread::sleep_for(std::chrono::milliseconds(300));
    l.on_engine_tick();
    expect(!a.called, "the load waits for the new world");
    uintptr_t world2 = w.obj(0x200, 0, "World_1");
    p.allow(reinterpret_cast<void *>(world2), 0x200);
    w.put(world2 + state::WORLD_GAME_MODE, mgmt);
    w.put(viewport + state::VIEWPORT_WORLD, world2);
    std::this_thread::sleep_for(std::chrono::milliseconds(300));
    l.on_engine_tick();
    expect(a.called && a.status.ok() && has(a.result, "\"slot\":\"swofty_mp-base\""),
           "a new world in the career answers the load");
    w.put(events + state::EVENT_MANAGER_DAYS_LEFT, int32_t{2});
    a = {};
    l.load_slot("mp-base", a.done());
    game_queue().drain();
    expect(a.called && a.status.code == Code::busy && has(a.status.reason, "advancing"), "never a load while days advance");
    w.put(events + state::EVENT_MANAGER_DAYS_LEFT, int32_t{0});

    std::vector<std::string> order;
    p.fns[at(all, "career.import_step1")] = [&](uintptr_t, uintptr_t, uintptr_t) {
        order.push_back("release");
        return uintptr_t(0);
    };
    p.fns[at(all, "career.import_step2")] = [&](uintptr_t, uintptr_t, uintptr_t) {
        order.push_back("load");
        return uintptr_t(1);
    };
    p.fns[at(all, "career.import_step3")] = [&](uintptr_t, uintptr_t, uintptr_t) {
        order.push_back("rebuild");
        return uintptr_t(0);
    };
    p.fns[at(all, "career.slots.save")] = [&](uintptr_t h, uintptr_t opt, uintptr_t) {
        order.push_back("save " + fstring(opt));
        w.put(h + career::HANDLER_SAVE_STATE, uint8_t{2});
        return uintptr_t(0);
    };
    p.fns[at(all, "career.slots.start_game")] = [&](uintptr_t, uintptr_t, uintptr_t) {
        order.push_back("start");
        return uintptr_t(0);
    };
    std::string db_image = "SQLite format 3";
    db_image.push_back('\0');
    db_image += "rest of the image";
    a = {};
    expect(l.career_import(db_image, SWOFTY_F1M_IMPORT_RELOAD, a.done()).ok(), "a reload import goes through the game queue");
    game_queue().drain();
    game_queue().drain();
    w.put(handler + career::HANDLER_SAVE_STATE, uint8_t{0});
    std::this_thread::sleep_for(std::chrono::milliseconds(300));
    l.on_engine_tick();
    game_queue().drain();
    expect(!a.called && order == std::vector<std::string>{"release", "load", "rebuild", "save swofty_mp-reload", "start"},
           "a reload imports, saves the std slot the image made and then starts its load");
    uintptr_t world3 = w.obj(0x200, 0, "World_2");
    p.allow(reinterpret_cast<void *>(world3), 0x200);
    w.put(world3 + state::WORLD_GAME_MODE, mgmt);
    w.put(viewport + state::VIEWPORT_WORLD, world3);
    std::this_thread::sleep_for(std::chrono::milliseconds(300));
    l.on_engine_tick();
    expect(a.called && a.status.ok() && has(a.result, "\"slot\":\"swofty_mp-reload\""),
           "the reload answers once the career is back");
    Answer adv;
    Status after = l.flow_advance_to(45341, adv.done());
    expect(after.code != Code::refused, "after a load the flow counts days from the loaded career, not the last day that ended");
    game_queue().drain();
    game_queue().set_available(false, "engine.tick");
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
    expect(l.flow_advance_to(100, a.done()).ok(), "advance_to asks the game's day on the game thread");
    l.on_engine_tick();
    expect(a.called && a.status.code == Code::refused && advanced.empty(), "a day that has passed is refused");
    a = {};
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

    a = {};
    advanced.clear();
    expect(l.flow_advance(a.done()).ok(), "advance is queued");
    expect(l.flow_advance(a.done()).code == Code::busy && l.flow_advance_to(200, a.done()).code == Code::busy,
           "one day advance at a time, advance or advance_to");
    l.on_engine_tick();
    expect(advanced.size() == 1 && advanced[0] == std::vector<uintptr_t>{g, INT_MAX, 1},
           "advance runs AdvanceDays with no day limit, as Continue's run to the next stop");
    l.on_day_end(109);
    l.on_day_end(140);
    l.on_engine_tick();
    expect(!a.called, "no day-end guard stops an advance");
    days_left = 0;
    l.on_engine_tick();
    expect(a.called && a.status.ok() && a.result == "{\"day\":140,\"stopped_by\":\"game\"}" &&
               ev.has(SWOFTY_F1M_EVENT_ADVANCED, "\"stopped_by\":\"game\""),
           "the game's own stop answers advanced {day, stopped_by game}, with no target");

    a = {};
    l.flow_advance(a.done());
    l.on_engine_tick();
    l.on_can_advance_day(false);
    l.on_day_end(141);
    days_left = 0;
    l.on_engine_tick();
    expect(a.called && a.status.ok() && has(a.result, "\"stopped_by\":\"blocker\"") && has(a.result, "\"day\":141"),
           "an advance the game cannot go on with reports the blocker");

    a = {};
    advanced.clear();
    ev = {};
    l.flow_hold("room");
    expect(l.on_advance_days(g, 1, 2) && ev.got.empty(), "the race weekend's own day runs while held");
    expect(!l.on_advance_days(g, 1, 3) && ev.has(SWOFTY_F1M_EVENT_CONTINUE_PRESSED, "room") && advanced.empty(),
           "the new-season screen's day is kept while held and reported as Continue");
    l.flow_advance(a.done());
    l.on_engine_tick();
    expect(advanced.size() == 1 && advanced[0] == std::vector<uintptr_t>{g, 1, 3},
           "the room's advance runs the kept season day the way the screen asked for it");
    l.on_day_end(142);
    days_left = 0;
    l.on_engine_tick();
    expect(a.called && a.status.ok() && has(a.result, "\"day\":142"), "the season day is answered as any advance");
    a = {};
    l.flow_advance(a.done());
    l.on_engine_tick();
    expect(advanced.size() == 2 && advanced[1] == std::vector<uintptr_t>{g, INT_MAX, 1}, "a kept season day runs once");
    days_left = 0;
    l.on_engine_tick();
    advanced.clear();
    expect(!l.on_advance_days(g, 40, 4), "the team change's skip is kept while held");
    l.flow_release();
    l.on_engine_tick();
    expect(advanced.size() == 1 && advanced[0] == std::vector<uintptr_t>{g, 40, 4},
           "the release runs a kept season step, so its screen is not left waiting");
    expect(l.on_advance_days(g, 1, 3), "not held, the new-season screen runs its day itself");
}

// CanAdvanceDay as Steam 1.11 has it at the offsets day_blockers reads, calling fakes.
static void blockers()
{
    using namespace f1m;
    Fake p;
    Live l;
    Events ev;
    std::vector<uint8_t> code(0x4000, 0);
    p.allow(code.data(), code.size());
    auto base = reinterpret_cast<uintptr_t>(code.data());
    auto rel = [&](size_t at, std::initializer_list<uint8_t> op, size_t to) {
        std::copy(op.begin(), op.end(), code.begin() + at);
        auto d = static_cast<int32_t>(to - (at + op.size() + 4));
        std::memcpy(code.data() + at + op.size(), &d, 4);
    };
    int mail = 0, popups = 0;
    int64_t season = 2026, race = -1;
    uintptr_t day = 46076;
    bool d15 = false, d16 = false, packages = false, engagement = false, locked = true, plan = false;
    int asked = 0;
    auto fake = [&](size_t at, size_t to, Fn f) {
        rel(at, {0xE8}, to);
        p.fns[base + to] = std::move(f);
    };
    using U = uintptr_t;
    fake(0x1d, 0x1000, [&](U o, U, U) { return *reinterpret_cast<int64_t *>(o) = 5, o; });
    fake(0x2d, 0x1010, [&](U o, U, U) { return *reinterpret_cast<int64_t *>(o) = season, o; });
    fake(0x47, 0x1020, [&](U o, U text, U) {
        return *reinterpret_cast<uint64_t *>(o) = reinterpret_cast<const char *>(text)[3] == 'M' ? 1 : 2, o;
    });
    fake(0x5a, 0x1030, [&](U, U name, U) {
        asked++;
        return U(*reinterpret_cast<uint64_t *>(name) == 1 ? mail : popups);
    });
    fake(0x67, 0x1040, [&](U, U, U) { return day; });
    fake(0x7b, 0x1050, [&](U o, U, U d) { return *reinterpret_cast<int64_t *>(o) = d == day + 2 ? race : -1, o; });
    fake(0xc7, 0x1060, [&](U, U, U) { return U(0); });
    fake(0xcf, 0x1070, [&](U, U, U) { return U(0); });
    fake(0x13d, 0x1080, [&](U, U, U) { return U(0xff00 | locked); });
    fake(0x150, 0x1090, [&](U, U, U) { return U(plan); });
    fake(0x16c, 0x10a0, [&](U, U, U) { return U(packages); });
    fake(0x17a, 0x10b0, [&](U, U type, U) { return U(type == 0x0f ? d15 : d16); });
    fake(0x18d, 0x10c0, [&](U, U, U) { return U(engagement); });
    rel(0x38, {0x48, 0x8D, 0x15}, 0x2000);
    rel(0xfd, {0x48, 0x8D, 0x15}, 0x2040);
    std::strcpy(reinterpret_cast<char *>(code.data() + 0x2000), "GetMailBlockerCount");
    std::strcpy(reinterpret_cast<char *>(code.data() + 0x2040), "GetFanfaresCount");
    const uint8_t first[] = {0x48, 0x81, 0xFB, 0xE8, 0x07, 0x00, 0x00};
    std::copy(std::begin(first), std::end(first), code.begin() + 0x196);

    std::vector<uint8_t> view(0x40, 0), gem(0x2c0, 0), pool(0x100, 0), block(0x40, 0), cls(0x40, 0);
    auto g = reinterpret_cast<uintptr_t>(gem.data());
    auto header = static_cast<uint16_t>(16 << 6);
    std::memcpy(block.data(), &header, 2);
    std::memcpy(block.data() + 2, "GameEventManager", 16);
    auto b = reinterpret_cast<uintptr_t>(block.data()), c = reinterpret_cast<uintptr_t>(cls.data());
    std::memcpy(pool.data() + ue::POOL_BLOCKS, &b, 8);
    std::memcpy(gem.data() + ue::OBJ_CLASS, &c, 8);
    std::memcpy(view.data() + 0x38, &g, 8);
    for (auto *v : {&view, &gem, &pool, &block, &cls})
        p.allow(v->data(), v->size());
    auto rows = all_rows();
    rows["ue.name_pool"].address = reinterpret_cast<uintptr_t>(pool.data());
    rows["career.flow.can_advance_day"].address = base;
    auto t = table();
    std::vector<std::string> lines;
    l.start(&p, rows, t, ev.emit(), [&](const std::string &s) { lines.push_back(s); });
    l.on_advance_pressed(reinterpret_cast<uintptr_t>(view.data()));
    p.fns[at(rows, "career.flow.is_advancing")] = [](U, U, U) { return U(0); };
    p.fns[at(rows, "career.flow.advance_days")] = [&](U, U, U) {
        l.on_can_advance_day(false, 0x7000);
        return U(0);
    };
    auto stop = [&] {
        Answer a;
        l.flow_advance(a.done());
        l.on_engine_tick();
        return a.result;
    };
    popups = 1;
    lines.clear();
    expect(has(stop(), "\"blockers\":[\"popup\"]"), "a pop-up on the host's screen is named");
    expect(std::any_of(lines.begin(), lines.end(), [](const std::string &s) { return has(s, "popup"); }),
           "and the log says which blocker stopped the day");
    popups = 0;
    mail = 2;
    expect(has(stop(), "\"blockers\":[\"mail\"]"), "a mail that waits is named");
    mail = 0;
    d15 = true;
    expect(has(stop(), "\"blockers\":[\"sponsor_packages\"]"), "the sponsor choice is named");
    packages = true;
    d15 = false;
    d16 = true;
    expect(has(stop(), "\"blockers\":[\"sponsor_engagement\"]"), "the engagement choice is named");
    d16 = false;
    locked = false;
    expect(has(stop(), "\"blockers\":[\"pit_crew\"]"), "the pit crew plan is named");
    plan = true;
    race = 3;
    expect(has(stop(), "\"blockers\":[\"race_weekend\"]"), "the race weekend is named");
    race = -1;
    day = 46387;
    expect(has(stop(), "\"blockers\":[\"season_end\"]"), "31 December of the season is named");
    day = 46076;
    std::string none = stop();
    expect(has(none, "\"stopped_by\":\"blocker\"") && !has(none, "blockers"), "no name is made up");
    popups = 1;
    code[0x196] = 0x90;
    asked = 0;
    expect(!has(stop(), "blockers") && asked == 0, "code that is not the known CanAdvanceDay is not called into");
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

static void track_guard()
{
    using namespace f1m;
    auto rows = all_rows();
    expect(capability_def("track.guard") &&
               capability_def("track.guard")->rows == std::vector<std::string>{"track.guard.circuit_info"},
           "track.guard needs its one row and nothing of the running game");
    expect(standalone("track.guard") && standalone("track.slots") && !standalone("race.read"),
           "the guard and the loader's capability need no game");
    {
        Fake p;
        Live l;
        auto t = table(arm_of({"track.guard"}));
        std::vector<std::string> lines;
        l.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
        expect(t.status("track.guard").ok() && !t.status("game").ok(), "armed alone, the guard is on and the game is off");
        expect(p.hooks.size() == 1 && p.hooked(Hook::track_guard) && !p.hooked(Hook::engine_tick),
               "armed alone, only the guard's instruction is hooked: no engine tick, no patch of the game");
        uintptr_t site = 0;
        for (const auto &[h, a] : p.hooks)
            if (h == Hook::track_guard)
                site = a;
        expect(site == rows.at("track.guard.circuit_info").address, "the hook is at the row's address");
        lines.clear();
        for (int i = 0; i < 9; i++)
            l.on_track_guard(site);
        expect(l.track_guard_repairs() == 9, "every catch is counted");
        expect(lines.size() == 4 && has(lines[0], "found no TrackDataMap entry") && has(lines[3], "not logged again"),
               "the first four are logged, the last says so");
    }
    {
        Fake p;
        p.fail = {Hook::track_guard};
        Live l;
        auto t = table(arm_of({"track.guard", "race.read"}));
        l.start(&p, rows, t, nullptr, [](const std::string &) {});
        expect(!t.status("track.guard").ok() && has(t.status("track.guard").reason, "hook") && t.status("race.read").ok(),
               "a guard that does not go in turns off only itself");
    }
}

static void advance_lock()
{
    using namespace f1m;
    auto rows = all_rows();
    expect(standalone("career.advance_lock") && capability_def("career.advance_lock") && !file_guard("career.advance_lock"),
           "career.advance_lock needs rows of the game and nothing of the running game, and is no file guard");
    constexpr uintptr_t DBM = 0x7000;
    int64_t player = 8;
    bool deadline = true, locked = false;
    int writes = 0, checks = 0;
    int64_t written_team = 0;
    bool unlocks_on_write = true;
    Fake p;
    p.fns[at(rows, "career.advance.player_team")] = [&](uintptr_t out, uintptr_t dbm, uintptr_t) {
        *reinterpret_cast<int64_t *>(out) = dbm == DBM ? player : 0;
        return uintptr_t{0};
    };
    p.fns[at(rows, "career.advance.deadline_today")] = [&](uintptr_t, uintptr_t type, uintptr_t) {
        return uintptr_t{type == 0x10 && deadline ? 0xffffff01u : 0xffffff00u};
    };
    p.fns[at(rows, "career.advance.lock_check")] = [&](uintptr_t, uintptr_t, uintptr_t) {
        checks++;
        return uintptr_t{locked ? 0xffffff01u : 0xffffff00u};
    };
    p.fns[at(rows, "career.advance.lock_write")] = [&](uintptr_t, uintptr_t team, uintptr_t) {
        writes++;
        written_team = static_cast<int64_t>(team);
        locked = unlocks_on_write;
        return uintptr_t{0};
    };
    p.fns[at(rows, "game.db.get_day")] = [](uintptr_t, uintptr_t, uintptr_t) { return uintptr_t{44000}; };
    Live l;
    auto t = table(arm_of({"career.advance_lock"}));
    std::vector<std::string> lines;
    l.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
    expect(t.status("career.advance_lock").ok() && p.hooks.size() == 1 && p.hooked(Hook::can_advance_day),
           "armed alone, only CanAdvanceDay is hooked");
    uintptr_t body = at(rows, "career.advance.day_body");
    int again = 0;
    auto recheck = [&] {
        again++;
        return locked;
    };
    expect(!l.on_can_advance_refused(DBM, body + 0x100, recheck) && writes == 0,
           "a refusal that is not the day body's own call is left alone");
    deadline = false;
    expect(!l.on_can_advance_refused(DBM, body, recheck) && writes == 0, "a day with no sponsor period starting is left alone");
    deadline = true;
    locked = true;
    expect(!l.on_can_advance_refused(DBM, body, recheck) && writes == 0, "a player team with its lock row is left alone");
    locked = false;
    lines.clear();
    expect(l.on_can_advance_refused(DBM, body, recheck) && writes == 1 && written_team == 8 && again == 1 &&
               l.advance_lock_inserts() == 1,
           "the lock row is written for the player team through the game's writer, and the check asked again");
    expect(lines.size() == 1 && lines[0] == "can_advance refused: engagement lock missing for player team 8, day 44000: inserted",
           "the refusal is logged once, with the player team and the day");
    locked = false;
    unlocks_on_write = false;
    lines.clear();
    expect(!l.on_can_advance_refused(DBM, body, recheck) && writes == 2 && lines.size() == 1 && has(lines[0], "still refused"),
           "when another term still refuses, the answer stays false and the line says so");
    player = 0;
    expect(!l.on_can_advance_refused(DBM, body, recheck) && writes == 2, "no player team, nothing is written");
    (void)checks;
}

static void track_entry()
{
    using namespace f1m;
    auto rows = all_rows();
    expect(standalone("track.entry") && capability_def("track.entry") &&
               capability_def("track.entry")->rows == std::vector<std::string>{"track.entry.getter"},
           "track.entry needs its getter row and nothing of the running game");
    Fake p;
    Live l;
    auto t = table(arm_of({"track.entry"}));
    std::vector<std::string> lines;
    l.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
    expect(t.status("track.entry").ok() && p.hooks.size() == 1 && p.hooked(Hook::track_entry),
           "armed alone, only the getter is hooked");
    lines.clear();
    for (int i = 0; i < 6; i++)
        l.on_track_entry_miss(29);
    expect(l.track_entry_misses() == 6 && lines.size() == 4 && has(lines[0], "track 29"),
           "every miss is counted, the first four logged");
}

static void string_guard()
{
    using namespace f1m;
    auto rows = all_rows();
    expect(standalone("string.guard") && !file_guard("string.guard") && capability_def("string.guard") &&
               capability_def("string.guard")->rows == std::vector<std::string>{"string.guard.variant_fstring"},
           "string.guard needs its constructor row and nothing of the running game, and is no file guard");
    Fake p;
    Live l;
    auto t = table(arm_of({"string.guard"}));
    std::vector<std::string> lines;
    l.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
    expect(t.status("string.guard").ok() && p.hooks.size() == 1 && p.hooked(Hook::string_guard),
           "armed alone, only the constructor is hooked");
    lines.clear();
    for (int i = 0; i < 6; i++)
        l.on_string_guard(-1313891584);
    expect(l.string_guard_repairs() == 6 && lines.size() == 4 && has(lines[0], "-1313891584") &&
               has(lines[3], "not logged again"),
           "every repair is counted, the first four logged");
}

static void track_fallback()
{
    using namespace f1m;
    auto rows = all_rows();
    expect(standalone("track.fallback") && !file_guard("track.fallback") && capability_def("track.fallback") &&
               capability_def("track.fallback")->rows ==
                   std::vector<std::string>{"track.fallback.trackdata", "track.fallback.autogen"},
           "track.fallback needs its two getter rows and nothing of the running game, and is no fault guard");
    {
        Fake p;
        Live l;
        auto t = table(arm_of({"track.fallback"}));
        l.start(&p, rows, t, nullptr, [](const std::string &) {});
        expect(t.status("track.fallback").ok() && p.hooks.size() == 2 && p.hooked(Hook::track_fallback_data) &&
                   p.hooked(Hook::track_fallback_autogen),
               "armed alone, only the two getters are hooked");
        expect(l.on_track_getter_miss(TrackGetter::data, 0, 8) == 8 && l.track_fallback().misses() == 0,
               "a miss with no sim answers the miss");
    }
    {
        Fake p;
        p.fail = {Hook::track_fallback_autogen};
        Live l;
        auto t = table(arm_of({"track.fallback", "track.guard"}));
        l.start(&p, rows, t, nullptr, [](const std::string &) {});
        expect(!t.status("track.fallback").ok() && has(t.status("track.fallback").reason, "hook") && t.status("track.guard").ok(),
               "a getter that does not go in turns off only the capability");
    }
    {
        Fake p;
        Live l;
        auto t = table(arm_of({"track.guard"}));
        l.start(&p, rows, t, nullptr, [](const std::string &) {});
        expect(!t.status("track.fallback").ok() && !p.hooked(Hook::track_fallback_data), "not armed, not hooked");
    }
}

static void sql_guard()
{
    using namespace f1m;
    auto rows = all_rows();
    expect(capability_def("sql.guard") && capability_def("sql.guard")->rows == std::vector<std::string>{"sql.guard.step_busy"} &&
               standalone("sql.guard"),
           "sql.guard needs its one row and nothing of the running game");
    Fake p;
    Live l;
    auto t = table(arm_of({"sql.guard"}));
    std::vector<std::string> lines;
    l.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
    expect(t.status("sql.guard").ok() && p.hooks.size() == 1 && p.hooked(Hook::sql_guard),
           "armed alone, only the statement load is hooked");
    lines.clear();
    for (int i = 0; i < 9; i++)
        l.on_sql_guard(0x14146b2c0);
    expect(l.sql_guard_repairs() == 9 && lines.size() == 4 && has(lines[3], "not logged again"),
           "every catch is counted and the first four are logged");
}

static void heap_guard()
{
    using namespace f1m;
    auto rows = all_rows();
    expect(capability_def("heap.guard") &&
               capability_def("heap.guard")->rows == std::vector<std::string>{"heap.guard.pop_rax", "heap.guard.pop_rsi",
                                                                              "heap.guard.owner", "heap.guard.pop_rax2",
                                                                              "heap.guard.free_fast", "heap.guard.free_slow"},
           "heap.guard needs its six rows and nothing of the running game");
    expect(standalone("heap.guard"), "the allocator guard needs no game");
    {
        Fake p;
        Live l;
        auto t = table(arm_of({"heap.guard"}));
        std::vector<std::string> lines;
        l.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
        expect(t.status("heap.guard").ok() && !t.status("game").ok(), "armed alone, the guard is on and the game is off");
        expect(p.hooks.size() == 6 && p.hooked(Hook::heap_pop_rax) && p.hooked(Hook::heap_pop_rsi) &&
                   p.hooked(Hook::heap_owner) && !p.hooked(Hook::engine_tick),
               "armed alone, only the six allocator instructions are hooked");
        lines.clear();
        for (int i = 0; i < 9; i++)
            l.on_heap_guard(0x1423cd301, 1);
        expect(l.heap_guard_repairs() == 9, "every catch is counted");
        expect(lines.size() == 4 && has(lines[0], "small value") && has(lines[3], "not logged again"),
               "the first four are logged, the last says so");
    }
    {
        Fake p;
        p.fail = {Hook::heap_owner};
        Live l;
        auto t = table(arm_of({"heap.guard", "race.read"}));
        l.start(&p, rows, t, nullptr, [](const std::string &) {});
        expect(!t.status("heap.guard").ok() && t.status("race.read").ok(), "a guard that does not go in turns off only itself");
    }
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
    expect(l.set_human_teams("[3]", &result).ok() && has(result, "now"),
           "after a list build a change is taken off the live list at the next tick, not at the next load");
    expect(l.human_teams(&json).ok() && json == "[3,7]", "until then the last build's teams stay in effect");
    expect(l.set_human_teams("{\"teams\": [4]}", &result).ok(), "the room engine's {teams: [...]} shape is taken as the list");
    expect(l.set_human_teams("{}", &result).code == Code::refused && l.set_human_teams("[\"x\"]", &result).code == Code::refused,
           "team ids are a list of numbers");
}

static void humans_prune()
{
    using namespace f1m;
    Fake p;
    std::vector<int64_t> teams = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 0, 0};
    std::vector<uint8_t> manager(0x200, 0);
    auto put = [&](size_t off, auto x) { std::memcpy(manager.data() + off, &x, sizeof x); };
    auto count = [&] {
        int32_t n = 0;
        std::memcpy(&n, manager.data() + 0x168, sizeof n);
        return n;
    };
    put(0x160, reinterpret_cast<uintptr_t>(teams.data()));
    put(0x168, int32_t{10});
    put(0x16c, int32_t{12});
    p.allow(manager.data(), manager.size());
    p.allow(teams.data(), teams.size() * sizeof(int64_t));
    uintptr_t mgr = reinterpret_cast<uintptr_t>(manager.data());

    auto r = humans::prune_teams(p, mgr, {});
    expect(r.read && r.removed.empty() && count() == 10, "no human teams leave the list alone");
    r = humans::prune_teams(p, mgr, {3, 7, 99});
    expect(r.read && r.removed == std::vector<int64_t>({3, 7}) && count() == 8,
           "a list built before the humans were known loses exactly their teams");
    expect(std::vector<int64_t>(teams.begin(), teams.begin() + 8) == std::vector<int64_t>({1, 2, 4, 5, 6, 8, 9, 10}),
           "the other AI teams keep their order");
    r = humans::prune_teams(p, mgr, {3, 7});
    expect(r.read && r.removed.empty() && count() == 8, "pruning twice changes nothing more");
    r = humans::prune_teams(p, mgr, {1, 2, 4, 5, 6, 8, 9, 10});
    expect(r.read && r.removed.size() == 8 && count() == 0, "a list of only human teams empties");

    put(0x168, int32_t{3});
    teams = {1, 2, 99999};
    r = humans::prune_teams(p, mgr, {1});
    expect(!r.read && r.removed.empty() && count() == 3 && teams[0] == 1, "a key that is no team id writes nothing");
    put(0x168, int32_t{20});
    r = humans::prune_teams(p, mgr, {1});
    expect(!r.read && count() == 20, "a count past the capacity writes nothing");
    put(0x168, int32_t{3});
    put(0x160, uintptr_t{0});
    expect(!humans::prune_teams(p, mgr, {1}).read && !humans::prune_teams(p, 0, {1}).read,
           "no list and no manager read as not read");
}

static void humans_handback()
{
    using namespace f1m;
    Fake p;
    struct Action {
        std::vector<uint8_t> body = std::vector<uint8_t>(0x100, 0), elements, decision = std::vector<uint8_t>(0x100, 0);
    };
    auto put = [](std::vector<uint8_t> &v, size_t off, auto x) { std::memcpy(v.data() + off, &x, sizeof x); };
    auto make = [&](uint8_t type, std::vector<int64_t> keys) {
        auto a = std::make_unique<Action>();
        a->elements.assign(0x770 * (keys.size() + 1), 0);
        for (size_t i = 0; i < keys.size(); i++)
            put(a->elements, i * 0x770, keys[i]);
        a->decision[0xd0] = type;
        put(a->body, 0x10, reinterpret_cast<uintptr_t>(a->decision.data()));
        put(a->body, 0x30, reinterpret_cast<uintptr_t>(a->elements.data()));
        put(a->body, 0x38, static_cast<int32_t>(keys.size()));
        uint32_t bits = keys.empty() ? 0 : (1u << keys.size()) - 1;
        put(a->body, 0x30 + 0x10, bits);
        put(a->body, 0x30 + 0x28, static_cast<int32_t>(keys.size()));
        for (auto *v : {&a->body, &a->elements, &a->decision})
            p.allow(v->data(), v->size());
        return a;
    };
    auto contract = make(1, {1, 5}), parts = make(7, {1}), vote = make(11, {});
    std::vector<uintptr_t> list = {reinterpret_cast<uintptr_t>(contract->body.data()), 0xc1,
                                   reinterpret_cast<uintptr_t>(parts->body.data()),    0xc2,
                                   reinterpret_cast<uintptr_t>(vote->body.data()),     0xc3};
    std::vector<uint8_t> manager(0x200, 0);
    put(manager, 0x100, reinterpret_cast<uintptr_t>(list.data()));
    put(manager, 0x108, int32_t{3});
    std::vector<uint8_t> heap(0x100, 0);
    for (auto *v : {&manager, &heap})
        p.allow(v->data(), v->size());
    p.allow(list.data(), list.size() * sizeof(uintptr_t));
    uintptr_t mgr = reinterpret_cast<uintptr_t>(manager.data());

    std::vector<int64_t> keys;
    expect(humans::score_keys(p, reinterpret_cast<uintptr_t>(contract->body.data()), &keys) &&
               keys == std::vector<int64_t>({1, 5}),
           "a score map reads its team keys");
    put(contract->elements, 0, int64_t{99999});
    expect(!humans::score_keys(p, reinterpret_cast<uintptr_t>(contract->body.data()), &keys) && keys.empty(),
           "a key that is no team id means the layout is wrong");
    put(contract->elements, 0, int64_t{1});
    auto acts = humans::actions(p, mgr);
    expect(acts.size() == 3 && acts[0].type == 1 && acts[1].type == 7 && acts[2].type == 11 && acts[0].controller == 0xc1,
           "the manager's actions read with their decision types");
    expect(humans::decision_type("contract") == 1 && humans::decision_type("parts") == 7 && humans::decision_type("vote") == 11 &&
               humans::decision_type("x") == 0,
           "decision names map to EAIAction");

    int sets = 0, runs = 0, frees = 0;
    uintptr_t set_team = 0, run_team = 0, run_day = 0, set_mgr = 0, set_first = 0, set_ctl = 0;
    int32_t set_num = 0;
    p.fns[0x1000] = [&](uintptr_t n, uintptr_t, uintptr_t) {
        return n ? reinterpret_cast<uintptr_t>(heap.data()) : uintptr_t{0};
    };
    p.fns[0x2000] = [&](uintptr_t ctx, uintptr_t team, uintptr_t) {
        auto *c = reinterpret_cast<uintptr_t *>(ctx);
        auto *arr = reinterpret_cast<uintptr_t *>(c[1]);
        set_mgr = c[0];
        set_num = *reinterpret_cast<int32_t *>(arr + 1);
        set_first = reinterpret_cast<uintptr_t *>(arr[0])[0];
        set_ctl = reinterpret_cast<uintptr_t *>(arr[0])[1];
        set_team = team;
        sets++;
        return uintptr_t{0};
    };
    p.fns[0x3000] = [&](uintptr_t ctx, uintptr_t team, uintptr_t) {
        auto *c = reinterpret_cast<uintptr_t *>(ctx);
        run_day = c[1];
        run_team = team;
        runs++;
        return uintptr_t{0};
    };
    p.fns[0x4000] = [&](uintptr_t, uintptr_t, uintptr_t) {
        frees++;
        return uintptr_t{0};
    };
    humans::Rows rows{0x2000, 0x3000, 0x1000, 0x4000};
    auto h = humans::handback(p, rows, mgr, 5, 1, 45345);
    expect(h.refused.empty() && h.actions == 1 && sets == 1 && runs == 1 && frees == 1 && set_team == 5 && run_team == 5 &&
               run_day == 45345 && set_mgr == mgr && set_num == 1 &&
               set_first == reinterpret_cast<uintptr_t>(contract->body.data()) && set_ctl == 0xc1,
           "a handback queues the type's actions for the team, processes once and frees its buffer");
    h = humans::handback(p, rows, mgr, 9, 1, 45345);
    expect(!h.refused.empty() && sets == 1 && runs == 1,
           "an action with no score entry for the team refuses before anything is called");
    h = humans::handback(p, rows, mgr, 5, 11, 45345);
    expect(!h.refused.empty() && sets == 1, "an action with an empty score map refuses too");
    h = humans::handback(p, rows, mgr, 5, 3, 45345);
    expect(!h.refused.empty() && sets == 1, "a type the game has no action for refuses");
    std::string audit = humans::audit_json(p, mgr, {1, 5});
    expect(has(audit, "\"actions\":3") && has(audit, "\"1\":{") &&
               (has(audit, "\"scored\":2,\"of\":3") || has(audit, "\"of\":3,\"scored\":2")),
           "the audit counts score entries per human team");
    expect(has(audit, "\"keys\":[1,5]"), "the audit shows the first action's team keys");
}

static void base64_round_trip()
{
    std::string raw = std::string("SQLite format 3\0\x01\xff", 18), back;
    auto text = f1m::ws::base64(reinterpret_cast<const uint8_t *>(raw.data()), raw.size());
    expect(f1m::ws::unbase64(text, &back) && back == raw, "career bytes round-trip through base64");
    expect(!f1m::ws::unbase64("a$b=", &back) && !f1m::ws::unbase64("ab=c", &back), "text that is not base64 is refused");
}

static void radio()
{
    using namespace f1m;
    Fake p;
    World w;
    w.objs.reserve(16);
    uintptr_t c_mode = w.cls("RaceGameGameMode"), c_sim_mode = w.cls("RaceSimGameMode", c_mode),
              c_comms = w.cls("RaceSimNotificationsManager");
    uintptr_t engine = w.obj(0xa00, 0, "GameEngine_0"), viewport = w.obj(0x100, 0, "GameViewportClient_0"),
              world = w.obj(0x200, 0, "World_0"), mode = w.obj(0x460, c_sim_mode, "BP_RaceSimGameMode_C_0"),
              comms = w.obj(0x100, c_comms, "RaceSimNotificationsManager_0"), other = w.obj(0x100, c_mode, "Other_0");
    w.gengine = engine;
    w.put(engine + state::ENGINE_VIEWPORT, viewport);
    w.put(viewport + state::VIEWPORT_WORLD, world);
    w.put(world + state::WORLD_GAME_MODE, mode);
    w.put(mode + state::SIM_MODE_COMMS, comms);
    w.allow_all(p);
    auto rows = all_rows();
    rows["ue.guobjectarray"].address = reinterpret_cast<uintptr_t>(w.arr.data());
    rows["ue.name_pool"].address = reinterpret_cast<uintptr_t>(w.pool.data());
    rows["ue.gengine"].address = reinterpret_cast<uintptr_t>(&w.gengine);
    std::vector<uint8_t> sim(0xa04600, 0), session(0x5d610, 0);
    p.allow(sim.data(), sim.size());
    p.allow(session.data(), session.size());
    auto s = reinterpret_cast<uintptr_t>(sim.data()), sess = reinterpret_cast<uintptr_t>(session.data());
    std::memcpy(sim.data() + sim::SESSION, &sess, 8);
    session[sim::COUNT] = 3;
    std::vector<std::vector<uintptr_t>> calls;
    p.fns[at(rows, "race.cmd.comms_response")] = [&calls](uintptr_t a, uintptr_t b, uintptr_t c) {
        calls.push_back({a, b, c});
        return uintptr_t(0);
    };
    Live l;
    Events ev;
    auto t = table(arm_all());
    l.start(&p, rows, t, ev.emit(), [](const std::string &) {});
    l.on_race_tick(s);

    Answer a;
    expect(l.command(1, "radio", "{\"accept\": true, \"dilemma\": 1}", a.done()).ok(), "a radio answer is queued");
    l.on_engine_tick();
    expect(a.status.ok() && has(a.result, "\"via\":\"comms\"") && calls.size() == 1 &&
               calls.back() == std::vector<uintptr_t>{comms, 1, 1} && p.fourth == 1,
           "radio calls CommsResponse(notifications manager, carID, accept, dilemma), as the team comms panel sends it");
    a = {};
    l.command(2, "radio", "{\"accept\": false, \"dilemma\": 7}", a.done());
    l.on_engine_tick();
    expect(a.status.ok() && calls.back() == std::vector<uintptr_t>{comms, 2, 0} && p.fourth == 7,
           "a refusal passes accept false");
    expect(l.command(1, "radio", "{}", a.done()).code == Code::refused &&
               l.command(1, "radio", "{\"accept\": true, \"dilemma\": 0}", a.done()).code == Code::refused &&
               l.command(1, "radio", "{\"accept\": true, \"dilemma\": 8}", a.done()).code == Code::refused &&
               l.command(1, "radio", "{\"accept\": 1, \"dilemma\": 2}", a.done()).code == Code::refused,
           "radio needs accept true or false and an ECommsDilemma 1..7");
    w.put(mode + state::SIM_MODE_COMMS, other);
    a = {};
    l.command(1, "radio", "{\"accept\": true, \"dilemma\": 3}", a.done());
    l.on_engine_tick();
    expect(a.status.code == Code::refused && has(a.status.reason, "notifications manager") && calls.size() == 2,
           "without a notifications manager of its class, radio is refused and nothing is called");
}

static void race_incidents()
{
    using namespace f1m;
    using namespace f1m::incidents;
    Fake p;
    World w;
    w.objs.reserve(16);
    uintptr_t c_control = w.cls("RaceSimRaceControlDataAsset"), c_table = w.cls("DataTable"), c_other = w.cls("DataAsset");
    uintptr_t control = w.obj(0x100, c_control, "RaceControl_0"), scaled = w.obj(0x80, c_table, "Scaled_0"),
              full = w.obj(0x80, c_table, "Full_0"), wrong = w.obj(0x100, c_other, "Other_0");
    w.allow_all(p);
    std::vector<uint8_t> sim(0xa04600, 0), session(SESSION_DATA + 8, 0), data(DATA_RACE_CONTROL + 8, 0),
        small(3 * MAP_ELEMENT, 0), big(40 * MAP_ELEMENT, 0), bits(8, 0), row_bytes(40 * 16, 0);
    for (auto *v : {&sim, &session, &data, &small, &big, &bits, &row_bytes})
        p.allow(v->data(), v->size());
    auto addr = [](std::vector<uint8_t> &v, size_t off = 0) { return reinterpret_cast<uintptr_t>(v.data()) + off; };
    auto row = [&](size_t i) { return addr(row_bytes, i * 16); };
    for (size_t i = 0; i < 40; i++)
        for (size_t k = 0; k < RESPONSE_COUNT; k++)
            row_bytes[i * 16 + ROW_RESPONSES + k] = static_cast<uint8_t>(k == 0 ? 1 : k == 1 ? 5 : 6);
    auto s = addr(sim);
    w.put(s + sim::SESSION, addr(session));
    w.put(addr(session, SESSION_DATA), addr(data));
    w.put(addr(data, DATA_RACE_CONTROL), control);
    w.put(control + RESPONSES[0], scaled);
    w.put(control + RESPONSES[1], full);
    uintptr_t sm = scaled + TABLE_ROW_MAP, fm = full + TABLE_ROW_MAP;
    w.put(sm + MAP_DATA, addr(small));
    w.put(sm + MAP_NUM, int32_t{3});
    w.put(sm + MAP_NUM_BITS, int32_t{3});
    w.put(sm + MAP_INLINE_BITS, uint32_t{0b101});
    for (size_t i = 0; i < 3; i++)
        w.put(addr(small, i * MAP_ELEMENT + MAP_VALUE), row(i));
    w.put(fm + MAP_DATA, addr(big));
    w.put(fm + MAP_NUM, int32_t{40});
    w.put(fm + MAP_NUM_BITS, int32_t{40});
    w.put(fm + MAP_SECONDARY_BITS, addr(bits));
    w.put(addr(bits), uint32_t{1});
    w.put(addr(bits, 4), uint32_t{1} << 7);
    w.put(addr(big, 0 * MAP_ELEMENT + MAP_VALUE), row(0));
    w.put(addr(big, 39 * MAP_ELEMENT + MAP_VALUE), row(39));
    StateRows sr{reinterpret_cast<uintptr_t>(w.arr.data()), reinterpret_cast<uintptr_t>(w.pool.data()), 0, 0};
    IsA is_a_fn = [&](uintptr_t o, std::string_view c) { return is_a(p, sr, o, c); };
    auto found = incident_rows(p, s, is_a_fn);
    expect(found == std::vector<uintptr_t>{row(0), row(2), row(39)},
           "incident rows: the allocated elements of both tables (inline and secondary bits), each row once");
    w.put(fm + MAP_SECONDARY_BITS, uintptr_t{0});
    w.put(fm + MAP_NUM, int32_t{200});
    w.put(fm + MAP_NUM_BITS, int32_t{200});
    expect(incident_rows(p, s, is_a_fn).size() == 2, "a table of more than 128 rows with no secondary bits is skipped");
    w.put(fm + MAP_SECONDARY_BITS, addr(bits));
    w.put(fm + MAP_NUM, int32_t{40});
    w.put(fm + MAP_NUM_BITS, int32_t{40});
    w.put(addr(data, DATA_RACE_CONTROL), wrong);
    expect(incident_rows(p, s, is_a_fn).empty(), "a race control of another class reads no rows");
    w.put(addr(data, DATA_RACE_CONTROL), control);

    auto rows = all_rows();
    rows["ue.guobjectarray"].address = sr.objects;
    rows["ue.name_pool"].address = sr.names;
    Live l;
    Events ev;
    auto t = table(arm_all());
    l.start(&p, rows, t, ev.emit(), [](const std::string &) {});
    l.on_race_tick(s);
    auto responses = [&](size_t i) {
        return std::vector<uint8_t>(row_bytes.begin() + i * 16 + ROW_RESPONSES, row_bytes.begin() + i * 16 + ROW_RESPONSES + 3);
    };
    Answer a;
    expect(l.incidents(false, a.done()).ok() && !a.called, "incidents go through the game queue");
    l.on_engine_tick();
    expect(a.status.ok() && a.result == "{\"rows\":3}" && responses(0) == std::vector<uint8_t>{0, 0, 0} &&
               responses(39) == std::vector<uint8_t>{0, 0, 0} && responses(1) == std::vector<uint8_t>{1, 5, 6},
           "incidents off sets every response of each row to None and leaves the free slots alone");
    a = {};
    l.incidents(false, a.done());
    l.on_engine_tick();
    a = {};
    l.incidents(true, a.done());
    l.on_engine_tick();
    expect(a.status.ok() && a.result == "{\"rows\":3}" && responses(0) == std::vector<uint8_t>{1, 5, 6} &&
               responses(2) == std::vector<uint8_t>{1, 5, 6},
           "incidents on puts back what was there before the first off, not the Nones of a second");
    l.puppet(true);
    l.incidents(false, a.done());
    l.on_engine_tick();
    l.puppet(false);
    l.on_engine_tick();
    expect(responses(39) == std::vector<uint8_t>{1, 5, 6}, "the puppet's end puts the responses back");
    l.incidents(false, a.done());
    l.on_engine_tick();
    w.put(fm + MAP_NUM, int32_t{0});
    a = {};
    l.incidents(true, a.done());
    l.on_engine_tick();
    expect(a.result == "{\"rows\":2}" && responses(39) == std::vector<uint8_t>{0, 0, 0},
           "only rows that still read are put back");
    w.put(addr(data, DATA_RACE_CONTROL), wrong);
    a = {};
    l.incidents(false, a.done());
    l.on_engine_tick();
    expect(a.status.code == Code::refused, "with no incident table to read, incidents off is refused");
}

static std::string puppet_car(int index, int position, int lap)
{
    return "{\"index\":" + std::to_string(index) +
           ",\"team\":1,\"controller\":1,\"control\":\"player\",\"position\":" + std::to_string(position) +
           ",\"lap\":" + std::to_string(lap) +
           ",\"lap_progress\":0.5,\"complete\":1,\"disqualified\":false,\"pit_state\":4,\"gap_to_leader\":1.5,"
           "\"laps_lapped\":0,\"fuel\":55.5,\"damage\":2,"
           "\"tyre\":{\"type\":2,\"compound\":1,\"set\":3,\"wear\":37,\"lowest_wear\":30,\"temperature\":90},"
           "\"ers\":{\"percent\":80,\"charge\":1.5,\"deploy\":0.25,\"state\":2},"
           "\"wear\":{\"engine\":12,\"gearbox\":5,\"ers\":3},"
           "\"times\":{\"best_lap\":80.5,\"last_lap\":81.0,\"current_lap\":12.0,\"sectors\":[{\"time\":25.0,\"state\":1},"
           "{\"time\":31.25,\"state\":2},{\"time\":0.0,\"state\":0}]},"
           "\"penalty\":{\"seconds\":5.0,\"grid\":0},"
           "\"pose\":{\"position\":[100.5,-20.0,3.0],\"orientation\":[0.0,0.0,0.5,0.75],\"velocity_kph\":[1.0,2.0,3.0],"
           "\"speed_kph\":250}}";
}

static void puppet_apply()
{
    using namespace f1m;
    Fake p;
    Live l;
    Events ev;
    auto rows = all_rows();
    auto t = table(arm_all(), false, "race.puppet.writes");
    l.start(&p, rows, t, ev.emit(), [](const std::string &) {});
    std::vector<uint8_t> sim(0xa04600, 0), session(0x5d610, 0), actor0(cardata::CAR_DATA + cardata::SIZE, 0),
        actor1(cardata::CAR_DATA + cardata::SIZE, 0);
    auto s = reinterpret_cast<uintptr_t>(sim.data());
    p.allow(sim.data(), sim.size());
    p.allow(session.data(), session.size());
    p.allow(actor0.data(), actor0.size());
    p.allow(actor1.data(), actor1.size());
    auto put = [](std::vector<uint8_t> &to, uintptr_t off, auto v) { std::memcpy(to.data() + off, &v, sizeof v); };
    put(sim, sim::SESSION, reinterpret_cast<uintptr_t>(session.data()));
    session[sim::COUNT] = 2;
    put(sim, cardata::CAR_ACTORS, reinterpret_cast<uintptr_t>(actor0.data()));
    put(sim, cardata::CAR_ACTORS + 8, reinterpret_cast<uintptr_t>(actor1.data()));
    actor0[cardata::ACTOR_SIM_ID] = 0;
    actor1[cardata::ACTOR_SIM_ID] = 1;
    auto frame = "{\"sim_second\":42.0,\"car_count\":2,\"cars\":[" + puppet_car(0, 1, 7) + "," + puppet_car(1, 2, 7) + "]}";
    auto poses = std::string("{\"poses\":[{\"car\":0,\"at\":42000,\"position\":[1.0,2.0,3.0],\"orientation\":[0,0,0,1]}]}");
    Answer a;
    expect(l.apply(frame, poses, a.done()).code == Code::refused, "apply is refused until puppet begin");
    l.on_sim_step(s);
    l.puppet(true);
    expect(!l.on_car_update(0), "while puppeted the game's CarActor_UpdateCarData is skipped");
    a = {};
    expect(l.apply(frame, poses, a.done()).ok(), "apply is queued while puppeted");
    l.on_engine_tick();
    expect(a.status.ok() && has(a.result, "\"cars\":2") && has(a.result, "\"reverted\":0"),
           "apply writes both cars and reads back what it wrote");
    int32_t pos0 = 0, lap1 = 0;
    float fuel1 = 0;
    std::memcpy(&pos0, actor0.data() + cardata::CAR_DATA + cardata::RACE_POS, 4);
    std::memcpy(&lap1, actor1.data() + cardata::CAR_DATA + cardata::LAP_COUNT, 4);
    std::memcpy(&fuel1, actor1.data() + cardata::CAR_DATA + cardata::FUEL, 4);
    expect(pos0 == 1 && lap1 == 7 && fuel1 == 55.5f, "race position, lap and fuel land on the car's FCarData");
    double px = 0;
    std::memcpy(&px, actor0.data() + cardata::CAR_DATA + cardata::POSITION, 8);
    expect(px == 1.0, "a pose in the poses list overrides the frame's position for its car");
    double py = 0;
    std::memcpy(&py, actor1.data() + cardata::CAR_DATA + cardata::POSITION + 8, 8);
    expect(py == -20.0, "a car without a pose entry takes the frame's own pose");
    float sec = 0;
    std::memcpy(&sec, sim.data() + sim::SECOND, 4);
    expect(sec == 42.0f, "the session second is written from the frame");
    uint8_t pit0 = 0;
    std::memcpy(&pit0, actor0.data() + cardata::CAR_DATA + cardata::PIT_STATE, 1);
    expect(pit0 == 4, "the pit state of each frame lands on the car's FCarData");
    a = {};
    expect(l.apply(std::string("{\"car_count\":3,\"cars\":[]}"), poses, a.done()).ok(), "a bad frame is queued and then refused");
    l.on_engine_tick();
    expect(a.status.code == Code::refused, "a frame with another car count is refused");
    a = {};
    std::string bad = frame;
    bad.replace(bad.find("\"lap\":7"), 7, "\"lap\":\"x\"");
    l.apply(bad, poses, a.done());
    l.on_engine_tick();
    expect(a.status.code == Code::refused, "a frame with a bad field is refused whole");
    a = {};
    l.apply("{\"finished\":true," + frame.substr(1), poses, a.done());
    l.on_engine_tick();
    expect(a.status.ok() && has(a.result, "\"released\":true"), "a finished frame applies and releases the puppet");
    expect(l.on_car_update(0), "after a finished frame the game refreshes its cars again");
    l.puppet(false);
    expect(l.on_car_update(0), "after the puppet the game refreshes its cars again");
}

static std::string arm_file(const std::string &caps)
{
    return "{\"schema\": 1, \"exe_sha256\": \"1198feb7b1f39653fe51f04c9b0acb4d125a67d0e8ba6bda1fa353b3368ab356\", "
           "\"capabilities\": " +
           caps + ", \"addons\": {\"swofty.a\": " + caps + "}}";
}

static void table_recheck()
{
    using namespace f1m;
    bool tick_there = false;
    TableInputs in;
    in.build = "Steam 1.11.0";
    in.arm = arm_of({"career.looks", "career.guard", "track.guard"});
    in.row_missing = [&](const std::string &row) {
        if (row == "ue.game_engine_tick")
            return tick_there ? std::string() : std::string(ROW_NO_MATCH);
        for (const auto &r : SWOFTY_F1M_SITE_ROWS)
            if (row == r.id)
                return r.pattern ? std::string() : std::string("not found yet");
        return std::string("not in the database");
    };
    CapabilityTable t;
    t.compute(in);
    expect(t.status("career.looks").reason == "ue.game_engine_tick" && t.status("career.guard").reason == "ue.game_engine_tick" &&
               t.status("track.guard").ok(),
           "a row that does not match turns off the capabilities that list it");
    t.set_unavailable("track.guard", "hook the circuit info builder's TrackDataMap load: x");
    expect(t.recheck(in).empty() && !t.status("career.looks").ok(), "while the row is still missing nothing is looked at again");
    tick_there = true;
    auto looked = t.recheck(in);
    expect(t.status("career.looks").ok() && t.status("career.guard").ok() && t.status("game").ok() && looked.size() >= 3,
           "once the row resolves the capabilities that waited on it come on");
    expect(!t.status("track.guard").ok() && has(t.status("track.guard").reason, "hook "),
           "a capability a failed hook turned off stays off");
}

namespace {

struct Run {
    check::TempDir dir{"retry"};
    f1m::Env env;
    std::atomic<int> scans{0};
    std::vector<std::set<std::string>> asked;
    std::mutex m;
    int appears_on = 3;
    Run(const std::string &caps, f1m::Platform *p)
    {
        env.exe = dir.path / "F1Manager24" / "Binaries" / "Win64" / "F1Manager24.exe";
        env.native_dir = env.exe.parent_path() / "swofty" / "native";
        env.paks_dir = dir.path / "Paks";
        env.saved_dir = dir.path / "Saved";
        env.exe_sha256 = "1198feb7b1f39653fe51f04c9b0acb4d125a67d0e8ba6bda1fa353b3368ab356";
        env.now = 1'800'000'000;
        env.port_answers = [](uint16_t) { return false; };
        env.bridge = false;
        env.platform = p;
        env.retry_interval_ms = 20;
        env.retry_limit_ms = 3000;
        std::filesystem::create_directories(env.paks_dir);
        check::write(env.native_dir / "arm.json", arm_file(caps));
        env.scan = [this](const std::set<std::string> *only) {
            int n = ++scans;
            {
                std::lock_guard<std::mutex> lock(m);
                asked.push_back(only ? *only : std::set<std::string>());
            }
            std::vector<f1m::RowResult> out;
            for (auto &[id, r] : all_rows()) {
                if (id == "ue.game_engine_tick" && n < appears_on) {
                    r = {};
                    r.id = id;
                    r.why = f1m::ROW_NO_MATCH;
                }
                if (!only || only->count(id) || n == 1)
                    out.push_back(r);
            }
            return out;
        };
    }
    bool wait_for(const std::function<bool()> &ok, int ms = 5000)
    {
        for (int i = 0; i < ms / 10 && !ok(); i++)
            std::this_thread::sleep_for(std::chrono::milliseconds(10));
        return ok();
    }
};

} // namespace

static void row_retry()
{
    using namespace f1m;
    table_recheck();
    {
        Fake p;
        Run run("[\"career.looks\", \"career.guard\", \"track.guard\"]", &p);
        Core c;
        c.start(run.env);
        expect(!p.hooked(Hook::engine_tick) && !c.status("career.looks").ok() &&
                   c.status("career.looks").reason == "ue.game_engine_tick" && c.status("track.guard").ok() &&
                   p.hooked(Hook::track_guard),
               "the first scan misses the tick: career.looks is off, the guard that needs no tick is in");
        expect(run.wait_for([&] { return p.hooked(Hook::engine_tick); }), "the tick hook goes in once the row appears");
        expect(run.wait_for([&] { return c.status("career.guard").ok() && game_queue().available(); }),
               "career.looks and career.guard come on and the game queue with them");
        expect(c.status("career.looks").ok() && p.hooked(Hook::team_data_build) && p.hooked(Hook::team_row_copy),
               "the hooks career.guard needs go in late too");
        c.stop();
        std::string lines = check::read(run.env.saved_dir / "Swofty" / "native.log");
        expect(has(lines, "row ue.game_engine_tick resolved after 3 retries") &&
                   has(lines, "hook UGameEngine::Tick: in (after its row resolved late)"),
               "the log says the row resolved after its retries, and the hook went in");
        expect(run.scans.load() == 4, "the row is scanned until it has matched twice at one address, then no more");
        bool only_it = true;
        for (size_t i = 1; i < run.asked.size(); i++)
            only_it = only_it && run.asked[i] == std::set<std::string>{"ue.game_engine_tick"};
        expect(run.asked[0].empty() && only_it, "after the first scan only the row that missed is scanned");
        size_t ticks = 0;
        for (const auto &[h, a] : p.hooks)
            ticks += h == Hook::engine_tick;
        expect(ticks == 1, "the tick is hooked once");
        log().close();
    }
    {
        Fake p;
        Run run("[\"career.looks\"]", &p);
        run.appears_on = 1000000;
        run.env.retry_limit_ms = 200;
        Core c;
        c.start(run.env);
        std::string lines;
        expect(run.wait_for([&] {
            lines = check::read(run.env.saved_dir / "Swofty" / "native.log");
            return has(lines, "row ue.game_engine_tick still unresolved after 0.2 s");
        }),
               "a row that never appears is given up on, and the log says so");
        c.stop();
        expect(!p.hooked(Hook::engine_tick) && !c.status("career.looks").ok(), "its capabilities stay unavailable");
        log().close();
    }
}

int main()
{
    row_retry();
    database();
    resolver();
    hooks();
    controllers();
    stage_gate();
    setup_args();
    time_scale();
    race();
    race_fields();
    puppet_apply();
    career();
    reflection();
    game_state();
    radio();
    race_incidents();
    flow();
    blockers();
    ai_base();
    track_guard();
    heap_guard();
    sql_guard();
    track_entry();
    string_guard();
    advance_lock();
    track_fallback();
    humans();
    humans_prune();
    humans_handback();
    base64_round_trip();
    return check::done("f1m live");
}
