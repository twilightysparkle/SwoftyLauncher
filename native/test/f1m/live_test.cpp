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
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <functional>
#include <limits>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <set>
#include <span>
#include <string>
#include <thread>
#include <vector>

#include <swofty/json.hpp>

#include "capabilities.hpp"
#include "season_rollover.h"
#include "car_setup.hpp"
#include "career.hpp"
#include "clock.hpp"
#include "core.hpp"
#include "knowledge.hpp"
#include "laps.hpp"
#include "live.hpp"
#include "log.hpp"
#include "queue.hpp"
#include "race.hpp"
#include "recording.hpp"
#include "sites.hpp"
#include "state.hpp"
#include "stints.hpp"
#include "ue.hpp"
#include "weather.hpp"
#include "ws.hpp"

#include "check.hpp"
#include "practice_second.hpp"

using check::expect;
using check::has;

namespace f1m {
// A call as it reaches a capability once its checks passed, which the test's core, without a game, never lets it.
struct CoreCalls {
    static void run(Core &c, const Call &call, Reply reply) { c.run(call, std::move(reply)); }
};
} // namespace f1m

namespace {

using Fn = std::function<uintptr_t(uintptr_t, uintptr_t, uintptr_t)>;

// How a build lays out its sim: the playback rate, which race.puppet.rate's operand names, and the object's size.
struct Layout {
    const char *build;
    uint32_t rate;
    size_t size;
};
constexpr Layout STEAM{"Steam 1.11.0", 0xa129f8, 0xa132f0}, EPIC{"Epic 1.11.0", 0xa129f0, 0xa132e0};
// The one a fake game has unless a test gives it another.
Layout game = STEAM;
uint32_t rate_operand = STEAM.rate;

struct Fake final : f1m::Platform {
    Layout layout = game;
    uint32_t operand = layout.rate;
    std::map<uintptr_t, Fn> fns;
    std::vector<std::pair<f1m::Hook, uintptr_t>> hooks;
    std::set<f1m::Hook> fail;
    bool held_elsewhere = false;
    int locks = 0, unlocks = 0;
    uint32_t thread = 7;
    uint64_t memory = 0;
    size_t writes = 0, written = 0;
    uint64_t committed() override { return memory; }
    // The memory the fake game has; anything else does not read, as a bad pointer would not under SEH.
    std::vector<std::pair<uintptr_t, size_t>> mem{{reinterpret_cast<uintptr_t>(&rate_operand), sizeof rate_operand},
                                                  {reinterpret_cast<uintptr_t>(&operand), sizeof operand}};

    Fake() = default;
    explicit Fake(const Layout &l) : layout(l) {}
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
        writes++;
        written += n;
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
    // A TArray<uint8> of `bytes` on the heap.
    uintptr_t array(Fake &p, uintptr_t malloc_at, const std::string &bytes)
    {
        uintptr_t data = p.fns[malloc_at](bytes.size(), 0, 0), arr = p.fns[malloc_at](16, 0, 0);
        int32_t n = static_cast<int32_t>(bytes.size());
        std::memcpy(reinterpret_cast<void *>(data), bytes.data(), bytes.size());
        std::memcpy(reinterpret_cast<void *>(arr), &data, 8);
        std::memcpy(reinterpret_cast<void *>(arr + 8), &n, 4);
        std::memcpy(reinterpret_cast<void *>(arr + 12), &n, 4);
        return arr;
    }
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
    rows["race.puppet.rate"].address = reinterpret_cast<uintptr_t>(&rate_operand);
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
    // A race weekend with no session yet; show() names the sim its game mode has.
    uintptr_t race_mode = 0, race_sim = 0;
    void race(Fake &f, std::map<std::string, f1m::RowResult> &rows)
    {
        using namespace f1m;
        gengine = obj(0xa00, 0, "GameEngine_0");
        uintptr_t viewport = obj(0x100, 0, "GameViewportClient_0"), world = obj(0x200, 0, "World_0");
        race_mode = obj(0x460, cls("RaceSimGameMode"), "BP_RaceSimGameMode_C_0");
        race_sim = cls("RaceSimManager");
        put(gengine + state::ENGINE_VIEWPORT, viewport);
        put(viewport + state::VIEWPORT_WORLD, world);
        put(world + state::WORLD_GAME_MODE, race_mode);
        allow_all(f);
        rows["ue.guobjectarray"].address = reinterpret_cast<uintptr_t>(arr.data());
        rows["ue.name_pool"].address = reinterpret_cast<uintptr_t>(pool.data());
        rows["ue.gengine"].address = reinterpret_cast<uintptr_t>(&gengine);
    }
    void show(uintptr_t sim)
    {
        if (sim)
            put(sim + f1m::ue::OBJ_CLASS, race_sim);
        put(race_mode + f1m::state::SIM_MODE_SIM, sim);
    }
};

// A career of one table, Player_State, with its day: two pages of 512 bytes, as SQLite writes them.
std::string day_image(uint8_t day)
{
    std::string image(1024, '\0');
    image.replace(0, 18, std::string("SQLite format 3\0\2\0", 18));
    image[59] = 1;
    const std::string name = "Player_State", sql = "CREATE TABLE Player_State(Day)";
    std::string row{6,
                    23,
                    static_cast<char>(13 + name.size() * 2),
                    static_cast<char>(13 + name.size() * 2),
                    1,
                    static_cast<char>(13 + sql.size() * 2)};
    row += "table" + name + name + '\2' + sql;
    auto leaf = [&](size_t page, size_t head, const std::string &body) {
        const std::string cell = std::string{static_cast<char>(body.size()), 1} + body;
        const size_t at = 512 - cell.size();
        image[page + head] = 13;
        image[page + head + 4] = 1;
        image[page + head + 5] = image[page + head + 8] = static_cast<char>(at >> 8);
        image[page + head + 6] = image[page + head + 9] = static_cast<char>(at & 0xff);
        image.replace(page + at, cell.size(), cell);
    };
    leaf(0, 100, row);
    leaf(512, 0, {2, 1, static_cast<char>(day)});
    return image;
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
    expect(capability_defs().size() == 43,
           "forty-three capabilities, with race.control.release_cards, race.rules.ers_limit, career.import_file, "
           "career.import_in_place, race.control.no_pause, "
           "race.control.practice_drivers, race.control.line_up, race.control.session_setup, "
           "race.control.start_tyres, race.control.practice_setups, race.puppet.writes, "
           "race.puppet.knowledge, race.puppet.feedback, race.puppet.events, race.puppet.replays, race.puppet.laps, "
           "race.puppet.start, "
           "race.puppet.weather, race.puppet.tyres, race.puppet.stints, race.puppet.restart_camera, "
           "career.humans, "
           "career.looks, career.guard, track.slots, "
           "track.ai_base, track.guard, heap.guard, sql.guard, track.entry, track.fallback, "
           "career.advance_lock, career.flow.after_save, string.guard, career.season_rollover and "
           "career.board_objectives");
    auto t = table();
    expect(t.status("game").ok() && t.status("career.live").ok() && t.status("race.read").ok() && t.status("race.control").ok() &&
               t.status("race.puppet").ok() && t.status("career.flow").ok() && t.status("career.humans").ok(),
           "with the shipped rows resolved, every capability is ok");
    expect(t.status("career.humans").ok(), "career.humans is on with the deadline primitives (audit, handback) in");
    Arm a = arm_all();
    Grant g;
    g.capabilities = {"race.puppet", "career.live"};
    std::string mp = "swofty.mp";
    expect(t.status("race.puppet.writes").ok() && t.check_call("race.puppet", "apply", a, &mp, &g).ok(),
           "with its sites resolved race.puppet.writes is ok and puppet.apply may run");
    expect(table(arm_of({"race.puppet"})).status("race.puppet.writes").ok() &&
               table(arm_of({"race.read"})).status("race.puppet.writes").reason == "not armed (no addon on asks for it)",
           "race.puppet.writes is armed with race.puppet, and only with it");
    expect(t.status("race.control.no_pause").ok() && table(arm_of({"race.control"})).status("race.control.no_pause").ok() &&
               !table(arm_of({"race.puppet"})).status("race.control.no_pause").ok(),
           "race.control.no_pause is told with race.control, and only with it");
    expect(t.status("race.control.line_up").ok() && !table(arm_of({"race.puppet"})).status("race.control.line_up").ok(),
           "race.control.line_up is told with race.control, and only with it");
    expect(t.status("race.control.practice_drivers").ok() &&
               !table(arm_of({"race.puppet"})).status("race.control.practice_drivers").ok(),
           "race.control.practice_drivers is told with race.control, and only with it");
    expect(t.status("race.puppet.knowledge").ok() && table(arm_of({"race.puppet"})).status("race.puppet.knowledge").ok() &&
               !table(arm_of({"race.control"})).status("race.puppet.knowledge").ok(),
           "race.puppet.knowledge is told with race.puppet, and only with it");
    expect(t.status("race.puppet.feedback").ok() && table(arm_of({"race.puppet"})).status("race.puppet.feedback").ok() &&
               !table(arm_of({"race.control"})).status("race.puppet.feedback").ok(),
           "and so is race.puppet.feedback");
    expect(t.status("race.puppet.events").ok() && table(arm_of({"race.puppet"})).status("race.puppet.events").ok() &&
               !table(arm_of({"race.control"})).status("race.puppet.events").ok(),
           "race.puppet.events is told with race.puppet, and only with it");
    expect(t.status("race.puppet.replays").ok() && table(arm_of({"race.puppet"})).status("race.puppet.replays").ok() &&
               !table(arm_of({"race.control"})).status("race.puppet.replays").ok(),
           "race.puppet.replays is told with race.puppet, and only with it");
    expect(t.status("race.puppet.start").ok() && table(arm_of({"race.puppet"})).status("race.puppet.start").ok() &&
               !table(arm_of({"race.control"})).status("race.puppet.start").ok(),
           "race.puppet.start is told with race.puppet, and only with it");
    expect(t.status("race.puppet.weather").ok() && table(arm_of({"race.puppet"})).status("race.puppet.weather").ok() &&
               !table(arm_of({"race.control"})).status("race.puppet.weather").ok(),
           "race.puppet.weather is told with race.puppet, and only with it");
    expect(t.status("race.puppet.tyres").ok() && table(arm_of({"race.puppet"})).status("race.puppet.tyres").ok() &&
               !table(arm_of({"race.control"})).status("race.puppet.tyres").ok(),
           "race.puppet.tyres is told with race.puppet, and only with it");
    expect(t.status("race.puppet.stints").ok() && table(arm_of({"race.puppet"})).status("race.puppet.stints").ok() &&
               !table(arm_of({"race.control"})).status("race.puppet.stints").ok(),
           "race.puppet.stints is told with race.puppet, and only with it");
    expect(t.status("race.puppet.restart_camera").ok() &&
               table(arm_of({"race.puppet"})).status("race.puppet.restart_camera").ok() &&
               !table(arm_of({"race.control"})).status("race.puppet.restart_camera").ok(),
           "race.puppet.restart_camera is told with race.puppet, and only with it");
    expect(t.status("race.control.session_setup").ok() &&
               !table(arm_of({"race.puppet"})).status("race.control.session_setup").ok(),
           "race.control.session_setup is told with race.control, and only with it");
    expect(t.status("race.control.start_tyres").ok() && !table(arm_of({"race.puppet"})).status("race.control.start_tyres").ok(),
           "race.control.start_tyres is told with race.control, and only with it");
    expect(t.status("race.control.practice_setups").ok() &&
               !table(arm_of({"race.puppet"})).status("race.control.practice_setups").ok(),
           "and so is race.control.practice_setups");
    expect(t.status("race.control.release_cards").ok() &&
               !table(arm_of({"race.puppet"})).status("race.control.release_cards").ok(),
           "and race.control.release_cards");
    expect(t.status("race.rules.ers_limit").ok() && table(arm_of({"race.rules"})).status("race.rules.ers_limit").ok() &&
               !table(arm_of({"race.control"})).status("race.rules.ers_limit").ok(),
           "race.rules.ers_limit is told with race.rules, and only with it");
    expect(t.status("race.puppet.laps").ok() && table(arm_of({"race.puppet"})).status("race.puppet.laps").ok() &&
               !table(arm_of({"race.control"})).status("race.puppet.laps").ok(),
           "and so is race.puppet.laps");
    for (const auto &d : capability_defs())
        if (d.name == "race.puppet.writes")
            for (const auto &row : d.rows)
                if (row.rfind("race.puppet.", 0) == 0) {
                    TableInputs in;
                    in.build = "Steam 1.11.0";
                    in.arm = arm_of({"race.puppet"});
                    in.row_missing = [&](const std::string &r) { return std::string(r == row ? "no match" : ""); };
                    CapabilityTable one;
                    one.compute(in);
                    expect(one.status("race.puppet.writes").reason == row && one.status("race.puppet").ok() &&
                               one.check_call("race.puppet", "apply", in.arm, nullptr, &g).reason == row,
                           "race.puppet.writes and apply are off while " + row + " does not resolve");
                }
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
    // One block, as in an image: a rip operand reaches 2 GB at most, and a sanitizer's heap is wider than that.
    std::vector<uint8_t> image(4096 + 256, 0xcc);
    const std::span<uint8_t> text(image.data(), 4096), data(image.data() + 4096, 256);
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

// The game's grid penalty check asks for the season's limit of a part each time it runs.
static void ers_limit()
{
    using namespace f1m;
    Fake p;
    auto rows = all_rows();
    std::vector<std::string> lines;
    Live l;
    auto t = table(arm_of({"race.rules"}));
    l.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
    size_t site = 0;
    for (const auto &[h, a] : p.hooks)
        if (h == Hook::ers_limit)
            site = a;
    expect(site == rows.at("race.rules.ers_limit_call").site, "race.rules puts the hook at the call for the ERS limit");
    const auto fails_rule = [&](unsigned used, uint8_t limit) { return used >= l.on_ers_limit(limit); };
    size_t warning = 0;
    for (const auto &[h, a] : p.hooks)
        if (h == Hook::warned_limit)
            warning = a;
    expect(warning == rows.at("race.rules.part_limit_warning").site, "and one at the call of the warning before a session");
    const auto warns = [&](uint8_t change, int count, int limit) { return count > l.on_warned_limit(change, limit); };
    const auto told = [&] {
        return std::count_if(lines.begin(), lines.end(), [](const std::string &s) { return has(s, "count towards no limit"); });
    };
    const auto rules = [&](const char *json) {
        bool ok = false;
        const Status posted = l.rules_set(json, [&](const Status &st, std::string) { ok = st.ok(); });
        game_queue().drain();
        return posted.ok() && ok;
    };
    expect(fails_rule(2, 2) && !fails_rule(1, 2) && !told(), "without rules the game's limit counts");
    expect(rules("{\"drs\":false}") && fails_rule(2, 2) && !told(), "a season with ERS keeps its penalty");
    expect(warns(4, 3, 2), "and the warning of it");
    expect(rules("{\"drs\":false,\"ers\":false}"), "a season without ERS");
    for (uint8_t limit : {2, 3, 6})
        for (unsigned used : {0, 2, 6, 254})
            expect(!fails_rule(used, limit), "no count of its ERS units is over the limit");
    expect(!warns(4, 3, 2) && !warns(4, 7, 6), "nor does the game warn of them");
    expect(warns(3, 5, 4) && warns(5, 6, 5) && !warns(3, 4, 4), "engines and gearboxes keep their warning");
    expect(told() == 1, "the log says so once");
    expect(rules("{\"ers\":false}") && !fails_rule(2, 2) && told() == 2, "and once more for the next career");
    expect(rules("{}") && fails_rule(2, 2), "a career with ERS gets the game's limit back");
    expect(rules("{\"ers\":false}") && !fails_rule(2, 2), "off again");
    l.rules_restore([](const Status &, std::string) {});
    game_queue().drain();
    expect(fails_rule(2, 2) && warns(4, 3, 2), "and the menu gives it back too");

    Fake q;
    auto missing = all_rows();
    missing["race.rules.ers_limit_call"].why = "no match in .udata";
    Live m;
    auto u = table(arm_of({"race.rules"}));
    m.start(&q, missing, u, nullptr, [](const std::string &) {});
    expect(u.status("race.rules").ok() && !u.status("race.rules.ers_limit").ok() && !q.hooked(Hook::ers_limit),
           "on a build without the call the rules still work");
}

static void release_card_call()
{
    using namespace f1m;
    const auto start = [](Fake &p, Live &l, CapabilityTable &t, const std::map<std::string, RowResult> &rows) {
        l.start(&p, rows, t, nullptr, [](const std::string &) {});
    };
    auto rows = all_rows();
    rows["race.control.release_card"].site = 0x4242;
    {
        Fake p;
        Live l;
        auto t = table(arm_of({"race.control"}));
        start(p, l, t, rows);
        expect(std::count(p.hooks.begin(), p.hooks.end(), std::pair{Hook::release_card, uintptr_t(0x4242)}) == 1,
               "race.control puts the hook at the call for the pit card");
        expect(l.shows_release(2), "without a session the game notes every car");
    }
    for (const char *off : {"no match in .udata", "SWOFTY_F1M_RELEASE_CARDS turns it off"}) {
        Fake p;
        Live l;
        auto t = table(arm_of({"race.control"}));
        t.set_unavailable("race.control.release_cards", off);
        start(p, l, t, rows);
        expect(t.status("race.control").ok() && !p.hooked(Hook::release_card),
               "without it the rest of race.control works and the call stays");
    }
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
                   p.hooked(Hook::controller_for) && p.hooked(Hook::start_tyre) && p.hooked(Hook::practice_setup) &&
                   p.hooked(Hook::release_card) && p.hooked(Hook::ers_limit) && p.hooked(Hook::warned_limit) &&
                   p.hooked(Hook::time_scale_push) && p.hooked(Hook::registrar) && p.hooked(Hook::advance_handler) &&
                   p.hooked(Hook::day_end) && p.hooked(Hook::can_advance_day),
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
        p.fail = {Hook::time_scale_push};
        Live l;
        auto t = table();
        l.start(&p, rows, t, nullptr, [](const std::string &) {});
        expect(!t.status("race.control").ok() && t.status("race.control.no_pause").code == Code::unavailable &&
                   t.status("race.puppet").ok(),
               "without the pause hook the core does not say that it can keep a screen from pausing");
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
                            n == "track.fallback" || n == "career.advance_lock" || n == "string.guard" ||
                            n == "career.season_rollover" || n == "career.board_objectives");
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
    auto ok = command_params(*c, R"({"frontWingAngle": 0.55, "toe": 0.25})", &why);
    expect(ok && ok->setup && ok->setup->values[0] && *ok->setup->values[0] == 0.55f && ok->setup->values[4] &&
               !ok->setup->values[1] && !ok->setup->locked,
           "the keys set the values they name and leave the rest");
    expect(!command_params(*c, R"({"fuel": 3})", &why) && has(why, "not a setup key"), "an unknown key is refused");
    expect(!command_params(*c, R"({"camber": 3.1})", &why) && has(why, "camber"), "degrees are not a slider's place");
    expect(!command_params(*c, R"({"toe": "x"})", &why), "a value that is not a number is refused");
    expect(!command_params(*c, R"({"locked": 1, "toe": 0.5})", &why) && has(why, "locked"), "locked is a boolean");
    expect(!command_params(*c, R"({"locked": true})", &why) && has(why, "at least one"), "a setup needs a key");
    expect(setup::block(0x1000, 0) == 0x1000 + 0xb68 + 0x1d3c &&
               setup::block(0x1000, 5) == 0x1000 + 0xb68 + 2 * 0x4280 + 0x2120 + 0x1d3c,
           "a car's block: team (car >> 1) and seat (car & 1), rva 0x22e3be0, then +0x1d3c, rva 0x225a0f0");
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
    expect(m && m->cars.size() == 3 && m->cars.at(3) == Controller::remote && m->teams.empty(), "a controller map parses");
    m = parse_controllers("{\"teams\": {\"4\": \"remote\", \"32\": \"ai\"}}", &why);
    expect(m && m->cars.empty() && m->teams.size() == 2 && m->teams.at(32) == Controller::ai, "so does one by career team");
    expect(!parse_controllers("{\"teams\": {\"0\": \"ai\"}}", &why) && has(why, "career team id") &&
               !parse_controllers("{\"teams\": {\"4\": \"ai\"}, \"1\": \"ai\"}", &why),
           "a team has an id, and cars and teams do not mix");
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
    expect(l.set_controllers("{\"teams\": {\"4\": \"remote\"}}", &result).ok() && l.on_controller_for(0, false, 3) == 3 &&
               l.on_controller_for(2, false, 3) == 3,
           "a map by team leaves every car's controller to the game");
    std::vector<uint8_t> sim(0xa04600, 0);
    l.on_race_tick(reinterpret_cast<uintptr_t>(sim.data()));
    expect(l.set_controllers("{\"teams\": {\"4\": \"remote\"}}", &result).ok() && has(result, "\"applies\":\"now\""),
           "and holds in a session that runs");
    expect(l.set_controllers("{}", &result).ok() && has(result, "\"applies\":\"next_session\""),
           "during a session they apply from the next one");
}

// The game's pause layers: one scale a layer, the highest layer that holds one sets the rate, and a clear takes off
// whatever the layer holds. Clears are not hooked.
struct PauseLayers {
    f1m::TimeScaleFilter &filter;
    std::map<uint8_t, float> held;

    void push(uint8_t layer, float scale, bool on = true)
    {
        if (filter.push(layer, on, scale))
            held[layer] = scale;
    }
    void clear(uint8_t layer) { held.erase(layer); }
    float rate() const { return held.empty() ? 1.0f : held.rbegin()->second; }
};

static void time_scale_clears()
{
    f1m::TimeScaleFilter f;
    PauseLayers g{f, {}};
    g.push(0, 4.0f);
    f.set({3});
    g.push(3, 0.0f);
    g.push(3, 1.0f);
    expect(g.rate() == 1.0f, "a speed change after a skipped pause holds");
    g.clear(3);
    expect(g.rate() == 4.0f, "and its clear gives the player's speed back");
    g.push(3, 1.0f);
    g.push(3, 0.0f);
    expect(g.rate() == 1.0f, "a skipped pause leaves the speed change before it");
    g.clear(3);
    expect(g.rate() == 4.0f, "and the clear takes that off too");
    g.push(3, 0.0f);
    g.clear(3);
    g.push(3, 1.0f);
    expect(g.rate() == 1.0f, "a speed change after the clear holds");
    g.clear(3);
    expect(g.rate() == 4.0f, "until its own clear");
    f.set({});
    g.push(3, 0.0f);
    f.set({3});
    g.push(3, 0.0f);
    expect(g.rate() == 0.0f, "a pause from before the list stays");
    g.clear(3);
    expect(g.rate() == 4.0f, "and ends with its clear, also when a later one was skipped");
    f.set({8});
    g.push(8, 0.0f, false);
    g.push(8, 0.0f);
    expect(g.rate() == 0.0f, "the red flag's own pause for a car's pit options stays, though the screen's is skipped");
    g.clear(8);
    expect(g.rate() == 4.0f, "and the race goes on when that screen closes");
}

static void time_scale()
{
    using namespace f1m;
    TimeScaleFilter f;
    expect(f.push(3, true, 0.0f), "with no layers listed every pause goes through");
    f.set({3, 7});
    expect(!f.push(3, true, 0.0f), "a listed layer's pause is skipped");
    expect(f.push(3, true, 2.0f) && f.push(4, true, 0.0f), "a rate change and an unlisted layer go through");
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
    World w;
    w.race(p, rows);
    l.start(&p, rows, t, ev.emit(), [](const std::string &) {});
    std::vector<uint8_t> sim(p.layout.size, 0), session(0x5d610, 0);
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
    w.show(s);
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
    for (const char *r : {"race.cmd.pit_release", "race.cmd.setup_submit", "race.cmd.set_playback_rate", "race.cmd.sim_pause",
                          "race.cmd.fuel_load", "race.cmd.quali_replace_part"})
        record(r);
    // These write the car's pending order, as the game's own do.
    auto writes = [&](const char *row, uintptr_t value_at, int fixed = -1) {
        p.fns[at(rows, row)] = [&calls, &put, value_at, fixed](uintptr_t a, uintptr_t b, uintptr_t c) {
            calls.push_back({a, b, c});
            put(sim::DRIVER_COMMANDS + b * sim::COMMAND_STRIDE + value_at - 1, uint8_t(1));
            put(sim::DRIVER_COMMANDS + b * sim::COMMAND_STRIDE + value_at, uint8_t(fixed < 0 ? c : unsigned(fixed)));
            return uintptr_t(0);
        };
    };
    writes("race.cmd.pace", 0x3);
    writes("race.sim.retire", 0x11);
    writes("race.cmd.retire", 0x11, 1);
    writes("race.cmd.tyre_select", 0x35);
    writes("race.cmd.pit_request", 0x49, 1);
    put(sim::SESSION_TYPE, uint8_t(1));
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
    put(sim::DRIVER_COMMANDS + 2 * sim::COMMAND_STRIDE + 0x10, uint16_t(0));
    std::vector<uint8_t> screen(0x100, 0);
    p.allow(screen.data(), screen.size());
    auto handlers = reinterpret_cast<uintptr_t>(screen.data());
    std::memcpy(screen.data() + sim::HANDLER_SIM, &s, sizeof s);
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
    l.command(2, "setup_submit", "{\"value\": 9}", a.done());
    l.on_engine_tick();
    expect(a.status.ok() && calls.back() == std::vector<uintptr_t>{handlers, 2, 0},
           "setup_submit passes only the car, as SubmitActiveSessionSetup(carID)");
    const size_t submitted = calls.size();
    a = {};
    l.command(1, "setup_submit", "null", a.done());
    l.on_engine_tick();
    expect(a.status.code == Code::refused && calls.size() == submitted, "and only for the player's own cars");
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
    l.command(3, "fuel_load", "{\"fuel\": 42.5, \"laps\": 12}", a.done());
    l.on_engine_tick();
    expect(a.status.ok() && calls.back() == std::vector<uintptr_t>{handlers, 3, 0} && p.last_float == 42.5f && p.fourth == 12,
           "fuel_load passes the fuel as a float (xmm2) and the laps (r9), as FuelLoadChange(carID, fuelLoad, laps)");
    expect(l.command(3, "fuel_load", "{\"laps\": 3}", a.done()).code == Code::refused &&
               l.command(3, "fuel_load", "{\"fuel\": 250}", a.done()).code == Code::refused &&
               l.command(3, "fuel_load", "{\"fuel\": 20, \"laps\": -1}", a.done()).code == Code::refused,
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
    // The game's time-scale map, holding the player's pause or nothing, and its SimPauseChange, which both the pause
    // button and an order end in.
    struct {
        uint8_t layer = USER_PAUSE;
        float scale = 0;
        uint32_t on = 1;
        int32_t next = -1, bucket = 0;
    } layer;
    static_assert(sizeof layer == 0x14);
    p.allow(&layer, sizeof layer);
    const uintptr_t layers = p.layout.rate - LAYERS_BEFORE_RATE;
    put(layers, reinterpret_cast<uintptr_t>(&layer));
    put(layers + 0x48, int32_t(1));
    auto paused = [&] { return layer_pauses(p, s + layers, USER_PAUSE) == true; };
    auto press_pause = [&](bool on) {
        if (!on || l.on_time_scale_push(USER_PAUSE, true, 0))
            put(layers + 0x8, int32_t(on));
    };
    p.fns[at(rows, "race.cmd.sim_pause")] = [&](uintptr_t h, uintptr_t on, uintptr_t which) {
        calls.push_back({h, on, which});
        press_pause(on != 0);
        return uintptr_t(0);
    };
    a = {};
    expect(l.command(NO_CAR, "pause", "{\"value\": true}", a.done()).ok(), "pause with car null is queued");
    l.on_engine_tick();
    expect(a.status.ok() && calls.back() == std::vector<uintptr_t>{handlers, 1, 2} && has(a.result, "\"paused\":true"),
           "pause sets the pause of the player's own button, so the player can end it");
    a = {};
    l.command(NO_CAR, "pause", "{\"value\": false}", a.done());
    l.on_engine_tick();
    expect(a.status.ok() && calls.back() == std::vector<uintptr_t>{handlers, 0, 2} && has(a.result, "\"paused\":false"),
           "pause with false ends it");
    auto order_pause = [&](bool on, uint64_t conn) {
        a = {};
        l.command(NO_CAR, "pause", on ? "{\"value\": true}" : "{\"value\": false}", a.done(), conn);
        l.on_engine_tick();
    };
    auto close = [&](uint64_t conn) {
        l.closed(conn);
        l.on_engine_tick();
    };
    order_pause(true, 7);
    expect(paused() && has(a.result, "\"own\":true"), "a connection's pause is its own");
    close(8);
    expect(paused(), "another connection that closes leaves it on");
    close(7);
    expect(!paused(), "the pause ends with the connection that ordered it");
    order_pause(true, 7);
    press_pause(false);
    press_pause(true);
    close(7);
    expect(paused(), "a pause the player set after ending the ordered one outlives the connection");

    order_pause(false, 7);
    expect(a.status.ok() && paused() && has(a.result, "\"own\":false") && has(a.result, "\"paused\":true"),
           "an order does not end the player's own pause, and says the session is still paused");
    order_pause(true, 7);
    expect(paused() && has(a.result, "\"own\":false"), "a pause ordered over the player's stays the player's");
    order_pause(false, 7);
    expect(paused(), "so the order that takes it back leaves it on");
    press_pause(false);
    order_pause(true, 7);
    press_pause(false);
    press_pause(true);
    order_pause(false, 7);
    expect(paused(), "nor does it end one the player set after ending the ordered one");
    press_pause(false);
    order_pause(true, 7);
    order_pause(false, 8);
    expect(paused(), "nor another connection's");
    order_pause(false, 7);
    expect(!paused() && has(a.result, "\"paused\":false"), "its own it ends");
    put(layers + 0x8, int32_t(-1));
    order_pause(true, 7);
    expect(a.status.code == Code::failed, "a session whose pauses do not read is not paused");
    put(layers + 0x8, int32_t(0));
    expect(l.command(1, "pause", "{\"value\": true}", a.done()).code == Code::refused, "pause with a car is refused");
    expect(l.command(NO_CAR, "pause", "{}", a.done()).code == Code::refused &&
               l.command(NO_CAR, "pause", "{\"value\": 1}", a.done()).code == Code::refused,
           "pause takes true or false only");
    l.puppet(true);
    a = {};
    auto before_pause = calls.size();
    l.command(NO_CAR, "pause", "{\"value\": true}", a.done());
    l.on_engine_tick();
    expect(a.status.code == Code::refused && calls.size() == before_pause, "a game that shows the host's session is not paused");
    l.puppet(false);
    expect(l.command(1, "pace", "null", a.done()).code == Code::refused, "pace needs a value");
    expect(l.command(1, "warp", "null", a.done()).code == Code::refused, "an unknown command is refused");
    expect(l.command(-1, "pace", "3", a.done()).code == Code::refused, "a negative car is refused");

    expect(l.on_sim_step(s), "the sim steps by itself");
    l.puppet(true);
    expect(l.on_sim_step(s), "a puppet with nothing from the host leaves the sim running");
    l.puppet(false);
    l.on_engine_tick();
    expect(l.no_pause_layers("[2]").ok() && !l.on_time_scale_push(2, true, 0.0f),
           "no_pause_layers filters the shared time-scale setter");
    expect(l.no_pause_layers("[\"pit_options\",\"strategy\",\"notifications\",\"car_modals\"]").ok() &&
               !l.on_time_scale_push(8, true, 0.0f) && !l.on_time_scale_push(3, true, 0.0f) &&
               l.on_time_scale_push(2, true, 0.0f),
           "no_pause_layers takes the documented names");
    expect(l.no_pause_layers("[\"menus\"]").code == Code::refused, "an unknown layer name refuses the call");
    // The Steam overlay's layer.
    constexpr uint8_t OVERLAY = 15;
    l.puppet(true, 4);
    expect(l.no_pause_layers("[15]", 4).ok() && !l.on_time_scale_push(OVERLAY, true, 0.0f),
           "a member that shows the host's race can stop a layer from pausing");
    expect(l.on_time_scale_push(2, true, 0.0f), "and the others pause as they did");
    l.closed(3);
    expect(!l.on_time_scale_push(OVERLAY, true, 0.0f), "another connection's end leaves the list");
    l.closed(4);
    expect(l.on_time_scale_push(OVERLAY, true, 0.0f),
           "the list ends with the connection that gave it, and the next pause goes through");
    expect(l.no_pause_layers("[15]", 5).ok() && l.no_pause_layers("[15]", 6).ok(), "a later connection takes the list over");
    l.closed(5);
    expect(!l.on_time_scale_push(OVERLAY, true, 0.0f), "so the one before it ends nothing");
    expect(l.no_pause_layers("[]", 6).ok() && l.on_time_scale_push(OVERLAY, true, 0.0f),
           "an empty list lets every layer pause again");
    l.puppet(false);
    l.on_engine_tick();
    expect(l.frame_limit(false).ok(), "a frame limit nobody asked for can be let go");
    expect(pit_release_refusal(0, 0) == std::nullopt, "no block, no hold: the game releases");
}

// The two teams' cars of a session, the drivers it knows, and the two functions the player's own pick calls.
static void line_up()
{
    using namespace f1m;
    Fake p;
    auto t = table();
    auto rows = all_rows();
    std::vector<uint8_t> sim(sim::OBJECT_SIZE), state(0x5e000), handlers(0x100), career(0x10), more(practice::DRIVER_ROW * 2);
    const auto at = [](auto &v) { return reinterpret_cast<uintptr_t>(v.data()); };
    const auto put = [](std::vector<uint8_t> &v, size_t where, auto value) {
        std::memcpy(v.data() + where, &value, sizeof value);
    };
    for (auto *v : {&sim, &state, &handlers, &career, &more})
        p.allow(v->data(), v->size());
    const uintptr_t s = at(sim), db = at(career);
    const auto car_at = [](unsigned i, uintptr_t field) { return sim::CARS + i * sim::CAR_STRIDE + field; };
    put(sim, sim::SESSION, at(state));
    put(state, sim::COUNT, uint8_t{4});
    put(state, sim::TEAM_COUNT, uint8_t{2});
    put(state, sim::PLAYER_TEAM_ID, int64_t{4});
    put(sim, sim::PLAYER_TEAM, uint8_t{1});
    put(state, sim::TEAMS, int64_t{1});
    put(state, sim::TEAMS + sim::TEAM_STRIDE, int64_t{4});
    const std::array<int64_t, 6> ids{11, 22, 33, 44, 55, 66};
    put(state, practice::STATE_DRIVER_COUNT, static_cast<int32_t>(ids.size()));
    for (size_t i = 0; i < ids.size(); i++)
        put(state, practice::STATE_DRIVERS + i * practice::DRIVER_ROW, ids[i]);
    for (unsigned i = 0; i < 4; i++) {
        put(sim, car_at(i, sim::CAR_INDEX), static_cast<uint8_t>(i));
        put(sim, car_at(i, sim::CAR_TEAM), static_cast<uint8_t>(i / 2));
        put(sim, car_at(i, practice::CAR_DRIVER), static_cast<uint8_t>(i));
    }
    put(handlers, sim::HANDLER_SIM, s);
    put(handlers, practice::HANDLER_DB, db);

    std::string why;
    for (const char *bad : {"null", "{}", "{\"cars\":[]}", "{\"cars\":[[0]]}", "{\"cars\":[[0,11],[0,22]]}",
                            "{\"cars\":[[0,11],[1,11]]}", "{\"cars\":[[32,11]]}", "{\"cars\":[[0,0]]}", "{\"cars\":[[0,\"a\"]]}"})
        expect(!practice::parse_line_up(bad, &why), "line_up needs cars with a driver each, none twice");
    expect(!practice::parse_driver("{\"driver\":0}", &why) && practice::parse_driver("{\"driver\":55}", &why) == 55,
           "car_driver needs a driver's id");
    expect(practice::seated(p, s, 1) == 22 && practice::seated(p, s, 4) == -1, "who sits in a car");
    expect(practice::known(p, s, 66) && !practice::known(p, s, 77), "whom the session knows");
    expect(practice::own_seat(p, s, 1) == 2u && practice::own_seat(p, s, 2) == 3u && !practice::own_seat(p, s, 3) &&
               !practice::own_seat(p, s, 0),
           "the seats of the game's own player are its team's two cars");

    std::vector<std::array<uintptr_t, 5>> calls;
    const practice::Calls fns{0x1000, 0x2000};
    p.fns[fns.assign] = [&](uintptr_t a, uintptr_t b, uintptr_t c) {
        calls.push_back({1, a, b, c, p.fourth});
        return uintptr_t(0);
    };
    p.fns[fns.seat] = [&](uintptr_t a, uintptr_t b, uintptr_t c) {
        calls.push_back({2, a, b, c, p.fourth});
        const auto slot = b == 1 ? 0u : 1u;
        const auto row = std::find(ids.begin(), ids.end(), static_cast<int64_t>(c)) - ids.begin();
        put(sim, car_at(slot * 2 + static_cast<unsigned>(p.fourth) - 1, practice::CAR_DRIVER), static_cast<uint8_t>(row));
        return uintptr_t(0);
    };
    const uintptr_t h = at(handlers);
    using Calls = std::vector<std::array<uintptr_t, 5>>;
    expect(!practice::put(p, s, h, fns, {{0, 11}, {1, 55}, {2, 33}, {3, 44}}) &&
               calls == Calls{{1, db, 55, 1, 2}, {2, s, 1, 55, 2}},
           "only the car with another driver changes, in the career and then in the sim, also of another team");
    calls.clear();
    expect(!practice::put(p, s, h, fns, {{2, 44}, {3, 33}}) && calls.size() == 4 && practice::seated(p, s, 2) == 44 &&
               practice::seated(p, s, 3) == 33,
           "two drivers change cars");
    calls.clear();
    auto refusal = practice::put(p, s, h, fns, {{0, 22}, {1, 77}});
    expect(refusal && has(*refusal, "77") && calls.empty(), "a driver the session does not know changes no car at all");
    expect(practice::put(p, s, 0, fns, {{0, 22}}).has_value() && calls.empty(), "nor does it without the handlers");
    p.fns[fns.seat] = [](uintptr_t, uintptr_t, uintptr_t) { return uintptr_t(0); };
    expect(practice::put(p, s, h, fns, {{0, 22}}).has_value(), "a pick the game did not take is said");

    expect(practice::open(p, s), "before the first practice");
    put(sim, sim::SESSION_TYPE, uint8_t{1});
    expect(!practice::open(p, s), "not once it runs");
    put(sim, sim::SESSION_TYPE, uint8_t{5});
    expect(!practice::open(p, s), "nor once it is over");
    put(sim, sim::SESSION_TYPE, uint8_t{0});
    put(state, car_setup::STAGE, uint8_t{1});
    expect(!practice::open(p, s), "nor before a later session");

    put(state, practice::STATE_DRIVER_COUNT, static_cast<int32_t>(practice::FIRST_ROWS));
    put(state, practice::STATE_MORE_DRIVERS, at(more));
    put(state, practice::STATE_MORE_COUNT, int32_t{2});
    put(more, practice::DRIVER_ROW, int64_t{88});
    put(sim, car_at(0, practice::CAR_DRIVER), static_cast<uint8_t>(practice::FIRST_ROWS + 1));
    expect(practice::seated(p, s, 0) == 88 && practice::known(p, s, 88), "a driver past the first rows");

    Live l;
    l.start(&p, rows, t, nullptr, [](const std::string &) {});
    Answer a;
    expect(l.line_up("{\"cars\":[]}", a.done()).code == Code::refused && l.car_driver(0, "{}", a.done()).code == Code::refused &&
               l.car_driver(NO_CAR, "{\"driver\":11}", a.done()).code == Code::refused && !a.called,
           "what names no car or driver is refused at once");
    expect(l.line_up("{\"cars\":[[0,11]]}", a.done()).ok(), "line_up is queued for the game's thread");
    l.on_engine_tick();
    expect(a.called && a.status.code == Code::refused, "and refused there without a session");
}

// The starting grid of a race (grid.hpp): logged in every game, mended only in one that a host's sessions were shown in.
static void starting_grid()
{
    using namespace f1m;
    constexpr size_t N = 20;
    using Places = std::vector<int32_t>;
    Fake p;
    auto t = table();
    auto rows = all_rows();
    std::vector<uint8_t> sim(sim::OBJECT_SIZE), state(0x5e000), entries(N * grid::ENTRY_STRIDE);
    for (auto *v : {&sim, &state, &entries})
        p.allow(v->data(), v->size());
    const auto at = [](auto &v) { return reinterpret_cast<uintptr_t>(v.data()); };
    const auto put = [](std::vector<uint8_t> &v, size_t where, auto value) {
        std::memcpy(v.data() + where, &value, sizeof value);
    };
    put(sim, sim::SESSION, at(state));
    put(sim, grid::ENTRIES, at(entries));
    put(state, sim::COUNT, static_cast<uint8_t>(N));
    const auto lay = [&](const Places &places, uint8_t stage = car_setup::RACE) {
        put(state, car_setup::STAGE, stage);
        for (size_t i = 0; i < N; i++) {
            put(entries, i * grid::ENTRY_STRIDE + grid::ENTRY_CAR, static_cast<int32_t>(i));
            put(entries, i * grid::ENTRY_STRIDE + grid::ENTRY_PLACE, places[i]);
            put(sim, grid::PLACES + i * grid::PLACES_STRIDE, static_cast<uint8_t>(places[i]));
            put(sim, grid::PLACES + i * grid::PLACES_STRIDE + 1, uint8_t{0xff});
        }
    };
    const auto laid = [&] {
        Places out(N);
        for (size_t i = 0; i < N; i++) {
            std::memcpy(&out[i], entries.data() + i * grid::ENTRY_STRIDE + grid::ENTRY_PLACE, sizeof out[i]);
            expect(sim[grid::PLACES + i * grid::PLACES_STRIDE] == out[i] &&
                       sim[grid::PLACES + i * grid::PLACES_STRIDE + 1] == 0xff,
                   "the sim's own places are the entries', and the pit lane is left alone");
        }
        return out;
    };
    // The host's third qualifying of case 10773, by car, from 1. Car 3 was 8th; in the guest's game place 8 was free.
    const Places q3{1, 3, 7, 8, 19, 2, 9, 4, 12, 16, 14, 20, 15, 17, 10, 11, 13, 18, 6, 5};
    Places good(N), broken;
    std::string result = "{\"stage\":7,\"cars\":[";
    for (size_t i = 0; i < N; i++) {
        good[i] = q3[i] - 1;
        result += (i ? "," : "") + ("{\"car\":" + std::to_string(i)) + ",\"place\":" + std::to_string(q3[i]) + ",\"best_lap\":0}";
    }
    result += "]}";
    broken = good;
    broken[3] = 3;

    Live l;
    std::vector<std::string> log;
    l.start(&p, rows, t, nullptr, [&](const std::string &line) { log.push_back(line); });
    expect(p.hooked(Hook::grid_place), "the grid's hook goes in with race.puppet.writes");
    const auto start = [&] {
        log.clear();
        for (size_t i = 0; i < N; i++)
            l.on_grid_place(at(sim), at(entries) + i * grid::ENTRY_STRIDE);
        size_t lines = 0;
        for (const auto &line : log)
            lines += has(line, "race.grid");
        return lines;
    };

    lay(broken);
    expect(start() == 1 && laid() == broken && has(log[0], "1 3 7 4 19 2 9 4 12") && has(log[0], "not one for each car"),
           "a game no host was shown in only logs a broken grid, once");
    l.puppet(true, 5);
    Answer a;
    l.puppet_finish(result, a.done());
    l.puppet(false, 5);
    game_queue().drain();
    expect(start() == 2 && laid() == good,
           "a guest's gets the car without a place of its own to the free one: the host's result");
    lay(good);
    expect(start() == 1 && laid() == good, "a whole grid is logged and left as it is");
    Places penalty = good;
    std::swap(penalty[0], penalty[4]);
    lay(penalty);
    expect(start() == 1 && laid() == penalty, "also one that is not the host's result, as after a grid penalty");
    lay(broken, 5);
    expect(start() == 1 && laid() == broken, "only a race's is mended");

    // Cars 0 and 18 (1st and 6th) have no place of their own; the others keep theirs.
    Places two = good;
    two[0] = 200;
    two[18] = 6;
    lay(two);
    expect(start() == 2 && laid() == good, "a place outside the grid and one taken twice: two free places in the host's order");
    two = good;
    two[18] = two[5] = 200;
    lay(two);
    start();
    expect(laid() == good, "the car further up in the host's result gets the free place further up");

    l.closed(5);
    game_queue().drain();
    lay(broken);
    expect(start() == 1 && laid() == broken, "once the room is gone it only logs again");
    l.puppet(true, 6);
    game_queue().drain();
    put(entries, 7 * grid::ENTRY_STRIDE + grid::ENTRY_CAR, int32_t{9});
    expect(start() == 1 && has(log[0], "does not read"), "a grid that is not as the game leaves it is said once");
    lay(broken);
    expect(start() == 0 && laid() == broken, "and it is off from then on");

    expect(grid::mended({0, 0, 0}, {}) == Places{0, 1, 2} && grid::mended({1, 1, 5}, {2, 1, 0}) == Places{2, 1, 0} &&
               grid::mended({-1, 0, 2}, {}) == Places{1, 0, 2},
           "with no result the first car keeps the place and the free ones go by car");
    Live other;
    p.hooks.clear();
    p.fail = {Hook::grid_place};
    log.clear();
    other.start(&p, rows, t, nullptr, [&](const std::string &line) { log.push_back(line); });
    expect(
        t.status("race.puppet.writes").ok() &&
            std::any_of(log.begin(), log.end(), [](const std::string &line) { return has(line, "place on the grid: not in"); }),
        "without the hook the rest of race.puppet works on, and the log says so");
}

static void practice_drivers()
{
    using namespace f1m;
    constexpr size_t STATE_SIZE = 0x5e000;
    Fake p;
    auto t = table();
    auto rows = all_rows();
    Live l;
    l.start(&p, rows, t, nullptr, [](const std::string &) {});
    std::vector<uint8_t> manager(0x200), state(STATE_SIZE), car(0x10d8);
    std::array<uint32_t, 2> dice{11, 22};
    for (auto *v : {&manager, &state, &car})
        p.allow(v->data(), v->size());
    p.allow(dice.data(), sizeof dice);
    const auto at = [](auto &v) { return reinterpret_cast<uintptr_t>(v.data()); };
    const auto put = [](std::vector<uint8_t> &v, size_t where, auto value) {
        std::memcpy(v.data() + where, &value, sizeof value);
    };
    put(manager, practice::MANAGER_STATE, at(state));
    put(manager, practice::MANAGER_DICE, at(dice));
    put(manager, practice::MANAGER_OWN_TEAM, uint8_t{0});
    put(state, sim::TEAM_COUNT, uint8_t{3});
    put(state, recording::SESSION_TRACK_ID, uint8_t{7});
    for (int64_t i = 0; i < 3; i++)
        put(state, sim::TEAMS + i * sim::TEAM_STRIDE, i + 1);
    put(state, practice::STATE_DRIVER_COUNT, int32_t{2});
    put(state, practice::STATE_DRIVERS + practice::DRIVER_ROW, int64_t{398});
    put(car, practice::CAR_DRIVER, uint8_t{1});
    const auto own = [&] { return manager[practice::MANAGER_OWN_TEAM]; };
    const uintptr_t m = at(manager);

    expect(l.practice_begin(m, 1).team == -1 && dice[1] == 22 && own() == 0, "without a room the game picks as it does alone");
    for (const char *bad : {"[1]", "{\"teams\":[1]}", "{\"teams\":[1],\"seed\":\"\"}", "{\"teams\":[\"a\"],\"seed\":\"x\"}"})
        expect(l.practice_drivers(bad).code == Code::refused, "practice_drivers needs team ids and a seed");
    expect(l.practice_drivers("{\"teams\":[1,3],\"seed\":\"career 2026 5\"}", 4).ok(), "the room gives its teams and seed");

    auto held = l.practice_begin(m, 2);
    expect(held.team == 3 && held.kept && own() == 2 && dice[1] == 22,
           "another player's team is one the game leaves alone, and rolls nothing");
    l.practice_end(held, m, at(car), at(car));
    expect(own() == 0, "and the game's own player's team is back after it");

    held = l.practice_begin(m, 1);
    const uint32_t rolled = dice[1];
    expect(held.team == 2 && !held.kept && rolled != 22 && dice[0] == 11 && own() == 0, "an AI team rolls the room's dice");
    dice[1] = 99;
    l.practice_end(held, m, at(car), at(car));
    expect(dice[1] == 22, "and the game's dice go on as if nothing was rolled");
    dice[1] = 5;
    held = l.practice_begin(m, 1);
    expect(dice[1] == rolled, "a game whose dice stand elsewhere rolls the same for the team");
    l.practice_end(held, m, at(car), at(car));
    expect(practice::driver(p, m, at(car)) == 398, "the driver of a car is read for the log");
    expect(practice::dice("a", 7, 2) != practice::dice("b", 7, 2) && practice::dice("a", 7, 2) != practice::dice("a", 8, 2) &&
               practice::dice("a", 7, 2) != practice::dice("a", 7, 3),
           "another career or race, track or team has its own dice");

    put(state, car_setup::STAGE, uint8_t{1});
    expect(l.practice_begin(m, 1).team == -1 && l.practice_begin(m, 2).team == -1, "only the first practice is the room's");
    put(state, car_setup::STAGE, uint8_t{0});
    expect(l.practice_begin(m, 3).team == -1 && l.practice_begin(0, 1).team == -1,
           "a team or manager that doesn't read is the game's");
    l.closed(3);
    expect(l.practice_begin(m, 2).kept, "another connection's end leaves the room's say");
    put(manager, practice::MANAGER_OWN_TEAM, uint8_t{0});
    l.closed(4);
    expect(l.practice_begin(m, 2).team == -1, "it ends with the connection that gave it");
    expect(l.practice_drivers("{\"teams\":[],\"seed\":\"x\"}", 5).ok() && l.practice_drivers("null", 5).ok() &&
               l.practice_begin(m, 1).team == -1,
           "null gives the pick back to the game");
    // What the closed connections left in the queue would run in the next test, without this Live.
    l.on_engine_tick();
}

static void race_fields()
{
    using namespace f1m;
    Fake p;
    Live l;
    Events ev;
    auto rows = all_rows();
    auto t = table(arm_all(), false, "race.read.fields");
    World w;
    w.race(p, rows);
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

    w.show(s);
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
    expect(err.ok() && c1["position"].as_int() == 4 && c1["lap"].as_int() == 7 && c1["lap_progress"].as_double() == 0.5 &&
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
    CareerSites s{0x100, 0x200, 0x300, 0x400, 0x500, 0, 0, 0, 0, 0};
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
    p.fns[0x701] = p.fns[0x700];
    p.fns[0x100] = [&](uintptr_t, uintptr_t out, uintptr_t) {
        uintptr_t arr = heap.array(p, 0x701, image);
        std::memcpy(reinterpret_cast<void *>(out), &arr, 8);
        return out;
    };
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
    expect(st.code == Code::failed &&
               steps == std::vector<std::string>{"release", "load", "rebuild", "release", "load", "rebuild", "release", "failed",
                                                 "rebuild"} &&
               handler[career::HANDLER_LOADED] == 0,
           "when neither the image nor the career from before loads, the game's failure step runs");
    expect(heap.blocks.empty() && heap.bad_frees == 0, "a refused image is freed once");
    handler[career::HANDLER_LOADED] = 1;
    steps.clear();
    std::string bad = std::string("SQLite format 3\0", 16) + "truncated";
    auto always = p.fns[0x300];
    p.fns[0x300] = [&](uintptr_t d, uintptr_t img, uintptr_t c) {
        accept = false;
        always(d, img, c);
        return uintptr_t(loaded != bad);
    };
    st = import_career(p, s, h, bad.data(), bad.size());
    expect(st.code == Code::failed && has(st.reason, "as it was") && loaded == image && handler[career::HANDLER_LOADED] == 1 &&
               steps == std::vector<std::string>{"release", "load", "rebuild", "release", "load", "rebuild"},
           "a refused image puts the career from before back, not the game's new-game database");
    expect(heap.blocks.empty() && heap.bad_frees == 0, "and both images are freed once");
    p.fns[0x300] = always;
    for (uint8_t state : {1, 2, 3, 4}) {
        handler[career::HANDLER_SAVE_STATE] = state;
        steps.clear();
        st = import_career(p, s, h, image.data(), image.size());
        expect(st.code == Code::busy && steps.empty() && p.locks == p.unlocks, "an import is busy while the game saves or loads");
        expect(export_career(p, s, h, &bytes).code == Code::busy, "and so is an export");
    }
    handler[career::HANDLER_SAVE_STATE] = 0;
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
    l.set_saved_dir("unused");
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

// The game's side of a career file: a database manager whose LoadImage keeps every image in its file store as the game's
// does, a career save object, and the delegate SaveSlot runs before it exports.
struct CareerGame {
    static constexpr uintptr_t EXPORT = 0x100, RELEASE = 0x200, LOAD = 0x300, FAILED = 0x400, REBUILD = 0x500, FREE = 0x600,
                               MALLOC = 0x700, TAKE = 0x800, REFRESH = 0x900, TO_MEMORY = 0xa00, STEP = 0xb00;
    struct File {
        uintptr_t key, key_size, bytes, holder, next;
    };
    Fake p;
    GameHeap heap{p, MALLOC, FREE};
    std::vector<uint8_t> handler = std::vector<uint8_t>(0x250, 0), dbm = std::vector<uint8_t>(0x200, 0),
                         save = std::vector<uint8_t>(0x290, 0), name = std::vector<uint8_t>(0x50, 0),
                         store = std::vector<uint8_t>(0x60, 0);
    std::vector<File> files = std::vector<File>(8);
    std::vector<std::u16string> names;
    std::array<uintptr_t, 11> vtable{};
    uintptr_t step = 0;
    std::string db, seen, weekend = "mine", bad;
    std::u16string career_id = std::u16string(u"0123ABCD") + u'\0';
    std::vector<std::u16string> ids;
    uintptr_t named = 0;
    // The running career's id, and what is on the heap besides its string.
    std::u16string running()
    {
        return reinterpret_cast<const char16_t *>(*reinterpret_cast<uintptr_t *>(name.data() + f1m::career::NAME_STRING));
    }
    size_t left() const { return heap.blocks.size() - 1; }
    std::vector<int32_t> backups;
    int saves = 0;
    f1m::CareerSites sites{EXPORT, RELEASE, LOAD, FAILED, REBUILD, MALLOC, FREE, TAKE, REFRESH, TO_MEMORY};

    static std::string image(const std::string &what) { return std::string("SQLite format 3\0", 16) + what; }
    template <class T> static uintptr_t addr(T &v) { return reinterpret_cast<uintptr_t>(v.data()); }
    uintptr_t h() { return addr(handler); }
    template <class T> void put(std::vector<uint8_t> &at, uintptr_t off, T v) { std::memcpy(at.data() + off, &v, sizeof v); }
    size_t stored() const
    {
        size_t n = 0;
        for (const auto &f : files)
            n += f.bytes != 0;
        return n;
    }

    CareerGame()
    {
        using namespace f1m;
        names.reserve(files.size());
        for (auto *v : {&handler, &dbm, &save, &name, &store})
            p.allow(v->data(), v->size());
        p.allow(files.data(), files.size() * sizeof(File));
        p.allow(vtable.data(), sizeof vtable);
        p.allow(&step, 8);
        put(handler, career::HANDLER_DBM, addr(dbm));
        put(handler, career::HANDLER_SAVE, addr(save));
        put(handler, career::HANDLER_NAME, addr(name));
        named = p.fns[MALLOC](career_id.size() * 2, 0, 0);
        std::memcpy(reinterpret_cast<void *>(named), career_id.data(), career_id.size() * 2);
        put(name, career::NAME_STRING, named);
        put(name, career::NAME_STRING + 8, static_cast<int32_t>(career_id.size()));
        put(handler, career::HANDLER_AUTOSAVE, uint8_t{1});
        put(save, career::SAVE_BACKUPS[0], int32_t{7});
        put(save, career::SAVE_BACKUPS[1], int32_t{9});
        put(dbm, career::DBM_STORE, addr(store));
        put(store, career::STORE_FILES, addr(files));
        db = image("mine");
        step = reinterpret_cast<uintptr_t>(vtable.data());
        vtable[career::DELEGATE_EXECUTE / 8] = STEP;
        p.fns[EXPORT] = [this](uintptr_t, uintptr_t out, uintptr_t) {
            uintptr_t arr = heap.array(p, MALLOC, db);
            std::memcpy(reinterpret_cast<void *>(out), &arr, 8);
            return out;
        };
        p.fns[RELEASE] = p.fns[REBUILD] = [](uintptr_t, uintptr_t, uintptr_t) { return uintptr_t(0); };
        p.fns[FAILED] = [this](uintptr_t, uintptr_t, uintptr_t) {
            db = "stock";
            return uintptr_t(0);
        };
        p.fns[LOAD] = [this](uintptr_t, uintptr_t img, uintptr_t) {
            uintptr_t arr = *reinterpret_cast<uintptr_t *>(img), data = *reinterpret_cast<uintptr_t *>(arr);
            std::string got(reinterpret_cast<char *>(data), static_cast<size_t>(*reinterpret_cast<int32_t *>(arr + 8)));
            size_t at = names.size();
            names.push_back(u"C:/Temp/" + std::u16string(1, static_cast<char16_t>(u'A' + at)) + u".tmp");
            names.back().push_back(0);
            p.allow(names.back().data(), names.back().size() * 2);
            uintptr_t held = p.fns[MALLOC](16, 0, 0);
            std::memcpy(reinterpret_cast<void *>(held), reinterpret_cast<void *>(arr), 16);
            std::memset(reinterpret_cast<void *>(arr), 0, 16);
            files[at] = {reinterpret_cast<uintptr_t>(names.back().data()), names.back().size(), held, 0, 0};
            put(store, career::STORE_FILES + career::MAP_NUM, static_cast<int32_t>(names.size()));
            uint32_t bits = 0;
            for (size_t i = 0; i < files.size(); i++)
                bits |= uint32_t(files[i].bytes != 0) << i;
            put(store, career::STORE_FILES + career::MAP_BITS, bits);
            if (got == bad)
                return uintptr_t(0);
            db = got;
            return uintptr_t(1);
        };
        p.fns[TAKE] = [this](uintptr_t, uintptr_t out, uintptr_t key) {
            const auto *want = *reinterpret_cast<const char16_t *const *>(key);
            for (size_t i = 0; i < names.size(); i++)
                if (files[i].bytes && names[i].c_str() == std::u16string(want)) {
                    std::memcpy(reinterpret_cast<void *>(out), &files[i].bytes, 8);
                    files[i] = {};
                }
            return out;
        };
        p.fns[REFRESH] = [this](uintptr_t, uintptr_t, uintptr_t n) {
            uintptr_t data = *reinterpret_cast<uintptr_t *>(n);
            expect(heap.owns(data) && data != named, "the save's description gets a copy of a career id, which the game frees");
            ids.emplace_back(reinterpret_cast<const char16_t *>(data));
            p.fns[FREE](data, 0, 0);
            seen = db;
            return uintptr_t(0);
        };
        p.fns[TO_MEMORY] = [this](uintptr_t, uintptr_t out, uintptr_t) {
            saves++;
            for (auto off : career::SAVE_BACKUPS)
                backups.push_back(*reinterpret_cast<int32_t *>(save.data() + off));
            uintptr_t arr = heap.array(p, MALLOC, "GVAS" + seen);
            std::memcpy(reinterpret_cast<void *>(out), reinterpret_cast<void *>(arr), 16);
            p.fns[FREE](arr, 0, 0);
            return uintptr_t(1);
        };
        p.fns[STEP] = [this](uintptr_t self, uintptr_t, uintptr_t) {
            expect(self == reinterpret_cast<uintptr_t>(&step), "the delegate gets its own instance");
            db += "+weekend " + weekend;
            return uintptr_t(0);
        };
    }
    void bind_step()
    {
        put(handler, f1m::career::HANDLER_SAVE_STEP, reinterpret_cast<uintptr_t>(&step));
        put(handler, f1m::career::HANDLER_SAVE_STEP + 8, int32_t{3});
    }
};

// A career save as the game writes one: the description's CareerID and Day, then the sizes and the stream.
static std::string career_save(const std::string &career, int64_t day, const std::string &stream)
{
    auto raw = [](auto v) { return std::string(reinterpret_cast<const char *>(&v), sizeof v); };
    auto str = [&](const std::string &s) { return raw(static_cast<int32_t>(s.size() + 1)) + s + '\0'; };
    auto prop = [&](const char *name, const char *type, const std::string &value) {
        return str(name) + str(type) + raw(static_cast<int32_t>(value.size())) + raw(int32_t{0}) + '\0' + value;
    };
    return "GVAS" + prop("Day", "Int64Property", raw(day)) + prop("CareerID", "StrProperty", str(career)) + str("None") +
           str("None") + raw(int32_t{0}) + raw(static_cast<int32_t>(stream.size())) + raw(std::array<int32_t, 3>{}) + stream;
}

static void put_file(const std::filesystem::path &to, const std::string &text)
{
    std::filesystem::create_directories(to.parent_path());
    std::ofstream(to, std::ios::binary | std::ios::trunc) << text;
}

// Each AutosaveCopy is a new one, as after the game was killed: what it knows is on disk.
static void autosave_copy()
{
    using namespace f1m;
    namespace fs = std::filesystem;
    const std::string own = career_save("OWN", 30, "own"), room = career_save("ROOM", 90, "room"),
                      room2 = career_save("ROOM2", 91, "room two"), solo = career_save("SOLO", 2, "a new solo career");
    auto id = read_save_id(room);
    expect(id && id->career == "ROOM" && id->day == 90, "a save file says which career and day it holds");
    expect(!read_save_id(room.substr(0, room.size() - 1)) && !read_save_id("SQLite") && !read_save_id(""),
           "one the game had not finished writing says nothing");

    struct Disk {
        check::TempDir dir{"f1m-keep"};
        fs::path saves = dir.path / "SaveGames", ours = dir.path / "Swofty", autosave = saves / "autosave.sav",
                 copy = ours / "autosave.keep", note = ours / "autosave.room";
        fs::file_time_type time = fs::file_time_type::clock::now() - std::chrono::hours(5);
        bool changed = false;
        explicit Disk(const std::string &first)
        {
            fs::create_directories(saves);
            if (!first.empty())
                put(first, 0);
        }
        void put(const std::string &text, int hours)
        {
            put_file(autosave, text);
            fs::last_write_time(autosave, time + std::chrono::hours(hours));
        }
        Status take(const std::string &received) { return AutosaveCopy(saves, ours).take(received); }
        bool back(bool over = true) { return AutosaveCopy(saves, ours).put_back(over, &changed).ok(); }
        bool has(const std::string &text) { return fs::exists(autosave) && check::read(autosave) == text; }
        bool clean() { return !fs::exists(copy) && !fs::exists(note); }
    };
    {
        Disk d(own);
        expect(d.take(room).ok() && check::read(d.copy) == own && fs::last_write_time(d.copy) == d.time && fs::exists(d.note) &&
                   !fs::exists(d.ours / "autosave.keep.tmp") && !fs::exists(d.ours / "autosave.room.tmp"),
               "the copy is whole, under its own name and with its time before a load");
        for (const std::string &left : {room, room.substr(0, room.size() / 2), std::string()}) {
            expect(d.take(room).ok(), "a copy is made");
            d.put(left, 1);
            expect(d.back() && d.changed && d.has(own) && fs::last_write_time(d.autosave) == d.time && d.clean(),
                   "a game killed during the load, or its write, has the player's autosave at the next start");
        }
        expect(d.take(room).ok(), "a copy is made");
        fs::remove(d.autosave);
        expect(d.back() && d.has(own) && d.clean(), "also when the autosave is gone");
        expect(d.take(room).ok() && d.back() && !d.changed && d.has(own) && d.clean(), "or was never written over");
        expect(d.back() && !d.changed && d.has(own), "a start with nothing kept does nothing");
    }
    {
        Disk d(own);
        fs::create_directories(d.ours / "autosave.keep.tmp" / "in the way");
        Status st = d.take(room);
        expect(st.code == Code::failed && has(st.reason, "autosave was not copied") && d.has(own) && !fs::exists(d.note),
               "a copy that cannot be written fails with the reason");
        expect(d.take("GVAS and no career").code == Code::failed, "and so does a save that names no career");
        put_file(d.copy, own);
        expect(d.back() && d.has(own) && d.clean(), "a copy from a load that never started goes");
    }
    {
        Disk d(own);
        expect(d.take(room).ok(), "a copy is made");
        d.put(room, 1);
        expect(d.take(room2).ok() && check::read(d.copy) == own && d.has(own),
               "a second import puts the player's autosave back first and copies that, not the first room's career");
        fs::remove(d.autosave);
        fs::create_directories(d.autosave / "in the way");
        expect(!d.take(room).ok() && check::read(d.copy) == own && fs::exists(d.note),
               "when it cannot go back the copy stays and the import fails");
    }
    {
        Disk d(own);
        expect(d.take(room).ok(), "a copy is made");
        d.put(solo, 2);
        expect(d.back() && !d.changed && d.has(solo) && d.clean(), "a solo autosave newer than the copy stays");
        expect(d.take(career_save("SOLO", 2, "the room's")).ok(), "a copy is made");
        d.put(career_save("SOLO", 3, "a day later"), 3);
        expect(d.back() && d.has(career_save("SOLO", 3, "a day later")) && d.clean(),
               "also when the room played the player's own career");
        d.put(solo, 0);
        expect(d.take(room).ok(), "a copy is made");
        d.put(own, -1);
        expect(d.back() && d.has(solo) && d.clean(), "an older one, as the launcher's own copy can be, does not win");
    }
    {
        Disk d("");
        expect(d.take(room).ok() && !fs::exists(d.copy) && d.back() && !d.changed && d.clean(), "no autosave, no copy");
        expect(d.take(room).ok(), "a note is made");
        d.put(room, 1);
        expect(d.back() && d.changed && !fs::exists(d.autosave) && check::read(d.ours / "autosave.received") == room && d.clean(),
               "the room's career is not what Continue opens for a player who had no autosave, and is not lost");
        expect(d.take(room).ok(), "a note is made");
        d.put(solo, 1);
        expect(d.back() && d.has(solo) && d.clean(), "their first solo autosave stays");
    }
    {
        auto career = [](int n) { return std::string(31, '0') + "0123456789ABCDEF"[n]; };
        auto old = [](const Disk &d, const std::string &c) { return d.ours / ("autosave-before-room-" + c + ".sav"); };
        const std::string x5 = career_save(career(1), 5, "five"), x6 = career_save(career(1), 6, "six"), mine = career(0);
        Disk d(x5);
        AutosaveCopy keep(d.saves, d.ours);
        expect(keep.keep_old(career(1)).ok() && !fs::exists(d.ours), "an owned career's own autosave needs no copy");
        expect(keep.keep_old(mine).ok() && check::read(old(d, career(1))) == x5 &&
                   fs::last_write_time(old(d, career(1))) == d.time && d.has(x5),
               "an autosave of another career is kept before an owned one goes in");
        d.put(career_save(mine, 9, "the room's"), 1);
        expect(keep.keep_old(mine).ok() && check::read(old(d, career(1))) == x5 && !fs::exists(old(d, mine)),
               "the room's career never replaces it");
        d.put(x6, 2);
        expect(keep.keep_old(mine).ok() && check::read(old(d, career(1))) == x6, "a later save of that career does");
        d.put(x5, 1);
        expect(keep.keep_old(mine).ok() && check::read(old(d, career(1))) == x6, "an earlier one does not");
        for (int n = 2; n < 12; n++) {
            d.put(career_save(career(n), 1, "another"), n + 1);
            expect(keep.keep_old(mine).ok(), "each other career has its own copy");
        }
        size_t files = 0;
        for (const auto &e : fs::directory_iterator(d.ours))
            files += e.path().extension() == ".sav";
        expect(files == AutosaveCopy::MAX_OLD && !fs::exists(old(d, career(1))) && fs::exists(old(d, career(11))),
               "eight at most: the oldest go");
        d.put(career_save("../../x", 1, "odd"), 20);
        expect(keep.keep_old(mine).ok() && fs::exists(old(d, "unknown")), "an id that is not one is not part of a file name");
    }
    {
        Disk d(own);
        expect(d.take(room).ok(), "a copy is made");
        d.put(room, 1);
        const std::string mine(32, 'A');
        expect(AutosaveCopy(d.saves, d.ours).keep_old(mine).ok() && d.has(own) && d.clean() &&
                   check::read(d.ours / "autosave-before-room-unknown.sav") == own,
               "a copy from an earlier kill goes back first, and that is what is kept");
        fs::remove_all(d.ours);
        fs::create_directories(d.ours / "autosave-before-room-unknown.sav.tmp" / "in the way");
        expect(AutosaveCopy(d.saves, d.ours).keep_old(mine).code == Code::failed && d.has(own),
               "no copy, no import of an owned career");
    }
    {
        Disk d(own);
        expect(d.take(room).ok(), "a copy is made");
        d.put(room, 1);
        expect(d.back(false) && d.has(own) && check::read(d.copy) == own && fs::exists(d.note),
               "after a load that ran out of time the autosave is back and the copy stays");
        d.put(room, 2);
        expect(d.back() && d.has(own) && d.clean(), "for the load that finishes late");
    }
}

// What the game's flag is over the ticks, with a new career's save object and the flag set by the game, as its load does.
static void career_backups()
{
    using namespace f1m;
    namespace fs = std::filesystem;
    check::TempDir dir("f1m-career-backups");
    uint64_t space = uint64_t{1} << 40;
    CareerBackups b;
    auto begin = [&] { b.set(dir.path / "career-backups", [&](const fs::path &) { return space; }); };
    auto count = [&](const char *part) {
        size_t n = 0;
        for (const auto &e : fs::directory_iterator(dir.path / "career-backups"))
            n += has(e.path().filename().string(), part);
        return n;
    };
    int64_t now = 1798368330; // 27 December 2026, 10:45:30 UTC
    std::string name;
    auto keep = [&](const std::string &career, const std::string &addon = "a.b") {
        return b.keep("save of " + career, career, addon, now++, &name);
    };
    expect(b.keep("x", "A", "a.b", now, &name).code == Code::unavailable, "no folder, no backup");
    begin();
    expect(keep("A").ok() && name == "20261227-104530-before-addon-first-a.b.sav" &&
               check::read(dir.path / "career-backups" / name) == "save of A",
           "a copy is named by the time in UTC, its kind and the addon");
    expect(keep("A", "../Bad Id").ok() && name == "20261227-104531-before-addon-again-..__ad__d.sav",
           "nothing of an addon's id leads out of the folder");
    now--;
    expect(keep("A", "../Bad Id").ok() && name.starts_with("20261227-104532-"), "two copies of one second get two names");
    now++;
    expect(keep("B").ok() && has(name, "-before-addon-career-a.b.sav"), "another career of the same start is kept as one");
    space = 100;
    expect(keep("C").code == Code::failed && count("") == 4, "a full disk is said and leaves no part file");
    space = uint64_t{1} << 40;

    const fs::path mine = dir.path / "career-backups" / "20200101-000000-manual.sav",
                   odd = dir.path / "career-backups" / "my-before-addon-again-x.sav";
    put_file(mine, "the player's");
    put_file(odd, "the player's too");
    for (int i = 0; i < 20; i++) {
        keep("A");
        keep("career " + std::to_string(i));
    }
    expect(count("-before-addon-first-") == 1 && count("-before-addon-career-") == CareerBackups::CAREERS &&
               count("-before-addon-again-") == CareerBackups::AGAINS + 1,
           "a start keeps its first copy, the newest of each further career and the newest of the rest");
    expect(fs::exists(mine) && fs::exists(odd), "files of other names are never removed");
    for (int i = 0; i < 15; i++) {
        begin();
        keep("A");
    }
    expect(count("-before-addon-first-") == CareerBackups::STARTS && fs::exists(dir.path / "career-backups" / name),
           "the first copies of the last ten starts stay");

    expect(slot_for("base", "hub.addon") != slot_for("base", "hub_addon") && slot_for("base", "a") != slot_for("base", "b") &&
               slot_for("base", "hub.addon").starts_with("swofty_hub_addon-") && slot_for("base", "hub.addon").ends_with("-base"),
           "every addon has slots of its own");
    expect(slot_for("mp-reload", "a").empty() && slot_for("../x", "a").empty() && slot_for("", "a").empty(),
           "a room's name and one that is no name give no slot");
}

static void autosave_hold()
{
    using namespace f1m;
    struct Game {
        Fake p;
        std::vector<uint8_t> handler = std::vector<uint8_t>(0x250, 0);
        AutosaveHold hold;
        Game()
        {
            p.allow(handler.data(), handler.size());
            loads(1);
        }
        uintptr_t h() { return reinterpret_cast<uintptr_t>(handler.data()); }
        void loads(uintptr_t save)
        {
            std::memcpy(handler.data() + career::HANDLER_SAVE, &save, sizeof save);
            handler[career::HANDLER_AUTOSAVE] = 1;
        }
        bool on() const { return handler[career::HANDLER_AUTOSAVE] != 0; }
        bool tick(bool loading = false)
        {
            hold.tick(p, h(), loading);
            return on();
        }
    };
    {
        Game g;
        expect(g.hold.live(g.p, g.h()) && !g.on() && !g.tick(), "a session that shows the host's holds autosaves");
        g.hold.received(g.p, g.h(), true);
        bool seen = g.on() || g.tick(true);
        g.loads(2);
        seen = g.tick(true) || seen;
        for (int i = 0; i < 3; i++)
            seen = g.tick() || seen;
        expect(!seen, "the host's career loaded over it: not one tick has them on when the session's reason ends");
        g.loads(3);
        expect(g.tick() && g.tick(), "the player's own next career has them");
    }
    {
        Game g;
        std::vector<uint8_t> next = g.handler;
        g.p.allow(next.data(), next.size());
        g.hold.live(g.p, g.h());
        auto h = reinterpret_cast<uintptr_t>(next.data());
        uintptr_t save = 2;
        std::memcpy(next.data() + career::HANDLER_SAVE, &save, sizeof save);
        auto on = [&] { return next[career::HANDLER_AUTOSAVE] != 0; };
        g.handler[career::HANDLER_AUTOSAVE] = 1;
        expect(!g.hold.tick(g.p, 0, false) && g.on(), "with no save handler nothing is written");
        expect(!g.hold.tick(g.p, h, false) && !on() && g.on(),
               "a new save handler takes over the session's hold, and the old one is not written");
        g.hold.received(g.p, h, true);
        g.hold.tick(g.p, g.h(), true);
        expect(!g.on(), "one that comes in the load of a received career is held");
        g.hold.owned(g.p, 0);
        g.hold.tick(g.p, h, false);
        expect(on(), "and the player's own career has autosaves once there is a handler again");
    }
    {
        Game g;
        g.hold.received(g.p, g.h(), false);
        expect(!g.hold.live(g.p, 0) && !g.tick(), "no save handler to read leaves the received career's hold");
        expect(!g.on() && g.hold.live(g.p, g.h()) && !g.tick(), "a received career's session shows the host's");
        g.hold.owned(g.p, g.h());
        expect(!g.on() && !g.tick(), "the end of one reason leaves the other's hold");
        g.loads(2);
        expect(g.tick(), "and the last one gives autosaves back");
    }
    {
        Game g;
        g.hold.received(g.p, g.h(), true);
        g.hold.load_failed(g.p, g.h());
        expect(g.on(), "a first load that fails gives them back to the player's own career");
        g.hold.received(g.p, g.h(), false);
        g.hold.received(g.p, g.h(), true);
        g.hold.load_failed(g.p, g.h());
        expect(!g.on() && !g.tick(), "but not to a career that was received before it");
        g.hold.owned(g.p, g.h());
        expect(g.on() && g.tick() && !g.hold.confirm(g.p, g.h()), "a career the player owns has them");
        g.handler[career::HANDLER_AUTOSAVE] = 0;
        expect(!g.tick(), "with no hold the flag is the game's own");
        g.hold.received(g.p, g.h(), false);
        g.loads(2);
        g.handler[career::HANDLER_AUTOSAVE] = 0;
        expect(!g.tick(), "a career the game keeps from autosaving is left so");
        expect(!g.hold.confirm(g.p, g.h()) && !g.on(), "also when it is looked at once more");
    }
    {
        Game g;
        g.hold.received(g.p, g.h(), false);
        g.loads(2);
        g.handler[career::HANDLER_AUTOSAVE] = 0;
        expect(g.tick(), "the player's own next career has autosaves though the game does not turn them on for it");
        g.handler[career::HANDLER_AUTOSAVE] = 0;
        expect(!g.tick() && g.hold.active(), "a game that turns them off later in that load");
        expect(g.hold.confirm(g.p, g.h()) && g.on(), "gets them back once the career stands still");
        g.handler[career::HANDLER_AUTOSAVE] = 0;
        expect(!g.hold.confirm(g.p, g.h()) && !g.on() && !g.hold.active(), "and then the flag is the game's own");
    }
    for (bool shows : {false, true}) {
        Game g;
        shows ? void(g.hold.live(g.p, g.h())) : g.hold.received(g.p, g.h(), false);
        expect(!g.on() && !g.hold.confirm(g.p, g.h()) && !g.on(), "nothing is put on during a hold");
        g.hold.tick(g.p, g.h(), false, true);
        g.loads(1);
        g.handler[career::HANDLER_AUTOSAVE] = 0;
        g.hold.confirm(g.p, g.h());
        expect(g.on() && g.tick(), "a hold ends in the main menu, also when the next career's save has the old one's address");
    }
    {
        Game g;
        g.hold.received(g.p, g.h(), true);
        g.hold.tick(g.p, g.h(), true, true);
        expect(!g.tick(), "but not while the received career loads");
    }
    // The player's next career comes with a save handler of its own.
    struct Next {
        std::vector<uint8_t> handler = std::vector<uint8_t>(0x250, 0), name = std::vector<uint8_t>(0x50, 0);
        std::u16string id;
        Next(Fake &p, uintptr_t save, char16_t career) : id(std::u16string(32, career) + u'\0')
        {
            p.allow(handler.data(), handler.size());
            p.allow(name.data(), name.size());
            p.allow(id.data(), id.size() * sizeof(char16_t));
            const auto named = reinterpret_cast<uintptr_t>(name.data()), text = reinterpret_cast<uintptr_t>(id.data());
            const auto size = static_cast<int32_t>(id.size());
            std::memcpy(name.data() + career::NAME_STRING, &text, sizeof text);
            std::memcpy(name.data() + career::NAME_STRING + 8, &size, sizeof size);
            std::memcpy(name.data() + career::NAME_STRING + 12, &size, sizeof size);
            std::memcpy(handler.data() + career::HANDLER_NAME, &named, sizeof named);
            std::memcpy(handler.data() + career::HANDLER_SAVE, &save, sizeof save);
            handler[career::HANDLER_AUTOSAVE] = 1;
        }
        uintptr_t h() { return reinterpret_cast<uintptr_t>(handler.data()); }
        bool on() const { return handler[career::HANDLER_AUTOSAVE] != 0; }
    };
    for (bool shows : {false, true}) {
        Game g;
        shows ? void(g.hold.live(g.p, g.h())) : g.hold.received(g.p, g.h(), false);
        expect(!g.on() && g.hold.held(), "a room's career is held");
        expect(g.hold.tick(g.p, 0, false, true) == shows && !g.hold.held(),
               "the main menu ends the hold without a save handler too");
        Next own(g.p, 2, u'B');
        own.handler[career::HANDLER_AUTOSAVE] = 0;
        g.hold.tick(g.p, own.h(), false);
        expect(own.on() && !g.hold.held(), "so the player's own career has autosaves when it comes with a new handler");
    }
    for (bool shows : {false, true}) {
        Fake p;
        AutosaveHold hold;
        Next room(p, 1, u'A'), again(p, 2, u'A'), own(p, 3, u'B');
        shows ? void(hold.live(p, room.h())) : hold.received(p, room.h(), false);
        hold.tick(p, room.h(), false, false, true);
        hold.tick(p, again.h(), false);
        hold.tick(p, again.h(), false, false, true);
        expect(hold.held() && !again.on(), "the room's career stays held under a new handler");
        hold.tick(p, own.h(), false);
        hold.tick(p, own.h(), false, false, true);
        expect(!hold.held() && own.on(), "another career under a new handler has its autosaves once it stands still");
    }
    {
        Fake p;
        AutosaveHold hold;
        Next room(p, 1, u'A'), next(p, 2, u'B');
        hold.received(p, room.h(), false);
        hold.tick(p, next.h(), false);
        hold.tick(p, next.h(), false, false, true);
        expect(hold.held() && !next.on(), "a handler that came before the held career was known keeps the hold");
        hold.tick(p, 0, false, true);
        hold.tick(p, next.h(), false);
        expect(!hold.held() && next.on(), "until the main menu");
    }
    {
        Fake p;
        AutosaveHold hold;
        Next room(p, 1, u'A'), second(p, 2, u'C');
        hold.received(p, room.h(), false);
        hold.tick(p, room.h(), false, false, true);
        hold.received(p, second.h(), true);
        hold.tick(p, second.h(), true);
        hold.tick(p, second.h(), false, false, true);
        expect(hold.held() && !second.on(), "the next received career has a hold of its own");
    }
}

static void career_file()
{
    using namespace f1m;
    {
        CareerGame g;
        std::string host = CareerGame::image("host");
        for (int i = 0; i < 3; i++)
            expect(import_career(g.p, g.sites, g.h(), host.data(), host.size()).ok() && g.db == host, "an import goes in");
        expect(g.stored() == 0 && g.left() == 0 && g.heap.bad_frees == 0,
               "no image stays in the game's file store or on its heap after an import");
        g.bad = CareerGame::image("bad");
        expect(!import_career(g.p, g.sites, g.h(), g.bad.data(), g.bad.size()).ok() && g.db == host && g.stored() == 0 &&
                   g.left() == 0,
               "nor after a refused one, which leaves the career that was in");
    }
    {
        CareerGame g;
        g.bind_step();
        std::string bytes;
        expect(export_career(g.p, g.sites, g.h(), &bytes).ok() && bytes == CareerGame::image("mine+weekend mine"),
               "an export runs the game's step before a save, so the Save_ tables are the session's");
        expect(g.left() == 0 && g.p.locks == 1 && g.p.unlocks == 1, "under the lock, with nothing left over");
    }
    {
        CareerGame g;
        g.bind_step();
        std::string host = CareerGame::image("host"), file;
        expect(career_to_save(g.p, g.sites, g.h(), host.data(), host.size(), &file).ok() && file == "GVAS" + host,
               "the save file has the received career, without this game's own weekend");
        expect(g.db == CareerGame::image("mine") && g.seen == g.db, "and this game's career and save are what they were");
        expect(g.backups == std::vector<int32_t>{0, 0} && g.save[career::SAVE_BACKUPS[0]] == 7 &&
                   g.save[career::SAVE_BACKUPS[1]] == 9,
               "this career's backups are not in the file and still in the save");
        expect(g.stored() == 0 && g.left() == 0 && g.heap.bad_frees == 0 && g.p.locks == g.p.unlocks,
               "and nothing is left allocated");
        g.bad = host;
        expect(career_to_save(g.p, g.sites, g.h(), host.data(), host.size(), &file).code == Code::failed && file.empty() &&
                   g.saves == 1 && g.db == CareerGame::image("mine"),
               "an image the game refuses makes no file");
        g.handler[career::HANDLER_SAVE_STATE] = 1;
        expect(career_to_save(g.p, g.sites, g.h(), host.data(), host.size(), &file).code == Code::busy, "busy during a save");
    }
    {
        CareerGame g;
        const std::string id = "00112233445566778899AABBCCDDEEFF";
        const std::u16string wide(id.begin(), id.end());
        std::string host = CareerGame::image("host"), file;
        expect(career_to_save(g.p, g.sites, g.h(), host.data(), host.size(), &file, id).ok() &&
                   g.ids == std::vector<std::u16string>{wide, u"0123ABCD"} && g.running() == u"0123ABCD",
               "a received career's save has its own id when the caller gives it, and the running career keeps its id");
        g.ids.clear();
        expect(career_to_save(g.p, g.sites, g.h(), host.data(), host.size(), &file).ok() && g.ids[0] == u"0123ABCD",
               "and the running career's when not");
        expect(import_career(g.p, g.sites, g.h(), host.data(), host.size()).ok() && g.running() == u"0123ABCD",
               "an import in place without an id leaves the running one");
        g.bad = CareerGame::image("bad");
        expect(!import_career(g.p, g.sites, g.h(), g.bad.data(), g.bad.size(), id).ok() && g.running() == u"0123ABCD" &&
                   g.left() == 0,
               "and so does a refused one");
        expect(import_career(g.p, g.sites, g.h(), host.data(), host.size(), id).ok() && g.running() == wide && g.left() == 0 &&
                   g.heap.bad_frees == 0,
               "one with an id gives it to the running career and frees the old string");
        expect(valid_career_id(id) && !valid_career_id("") && !valid_career_id(id + "0") &&
                   !valid_career_id("..\\..\\..\\..\\..\\..\\..\\..\\..\\..\\xx") && !valid_career_id(std::string(32, 'G')),
               "a career id is 32 hex digits");
    }
    {
        check::TempDir dir("f1m-slot");
        expect(write_slot(dir.path / "SaveGames", "swofty_x", "one").ok() &&
                   write_slot(dir.path / "SaveGames", "swofty_x", "two").ok() &&
                   check::read(dir.path / "SaveGames" / "swofty_x.sav") == "two" &&
                   !std::filesystem::exists(dir.path / "SaveGames" / "swofty_x.sav.tmp"),
               "a slot is written under another name and moved over the old one");
        std::filesystem::create_directories(dir.path / "SaveGames" / "swofty_y.sav" / "in the way");
        expect(!write_slot(dir.path / "SaveGames", "swofty_y", "one").ok() &&
                   !std::filesystem::exists(dir.path / "SaveGames" / "swofty_y.sav.tmp"),
               "a slot that cannot be replaced fails and leaves no part file");
    }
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
} // namespace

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

    code[0x196] = 0x48;
    static int64_t now;
    now = 100000;
    set_clock([]() -> int64_t { return now; });
    auto refuse = [&] {
        lines.clear();
        l.on_can_advance_day(false, 0x7000);
        std::string said;
        for (const auto &s : lines)
            if (has(s, "CanAdvanceDay refuses day"))
                said += s;
        return said;
    };
    expect(has(refuse(), ": popup"), "outside a run a refusal names what the game waits for");
    asked = 0;
    expect(refuse().empty() && asked == 0, "the game is not asked again at once");
    now += 6000;
    expect(refuse().empty(), "a reason is said once a day");
    mail = 1;
    now += 6000;
    const std::string added = refuse();
    expect(has(added, ": mail") && !has(added, "popup"), "a new reason is said");
    lines.clear();
    l.on_can_advance_day(true, 0x7000);
    expect(lines.empty(), "a day that may advance says nothing");
    set_clock(check::test_time);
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
    expect(capability_def("track.guard") && capability_def("track.guard")->rows ==
                                                std::vector<std::string>{"track.guard.circuit_info", "track.guard.shot_last",
                                                                         "track.guard.shot_last_again", "track.guard.shot_tail"},
           "track.guard needs its four rows and nothing of the running game");
    expect(standalone("track.guard") && standalone("track.slots") && !standalone("race.read"),
           "the guard and the loader's capability need no game");
    {
        Fake p;
        Live l;
        auto t = table(arm_of({"track.guard"}));
        std::vector<std::string> lines;
        l.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
        expect(t.status("track.guard").ok() && !t.status("game").ok(), "armed alone, the guard is on and the game is off");
        expect(p.hooks.size() == 4 && p.hooked(Hook::track_guard) && p.hooked(Hook::shot_last) &&
                   p.hooked(Hook::shot_last_again) && p.hooked(Hook::shot_tail) && !p.hooked(Hook::engine_tick),
               "armed alone, only the guard's instructions are hooked: no engine tick, no patch of the game");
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
        lines.clear();
        l.on_shot_guard(rows.at("track.guard.shot_last").address);
        expect(l.shot_guard_repairs() == 1 && lines.size() == 1 && has(lines[0], "empty shot list"),
               "an empty shot list is logged");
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

    Live callers;
    callers.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
    lines.clear();
    for (int i = 0; i < 6; i++) {
        expect(callers.string_callers_wanted() == (i < 4), "callers are wanted for the first four refusals only");
        callers.on_string_guard(-1, " game.exe+0x10");
    }
    expect(lines.size() == 4 && has(lines[0], "called from game.exe+0x10"), "and are in their lines");
}

static void render_data()
{
    using namespace f1m;
    std::vector<uint8_t> code(render_check::DESTROY_OBJECT.begin(), render_check::DESTROY_OBJECT.end()), slot(16);
    const uintptr_t destroy = reinterpret_cast<uintptr_t>(code.data());
    std::memcpy(slot.data(), &destroy, sizeof destroy);
    Fake p;
    p.allow(code.data(), code.size());
    p.allow(slot.data(), slot.size());
    auto rows = all_rows();
    rows["ue.ism.render_data_table"].address = reinterpret_cast<uintptr_t>(slot.data());
    char on[64];
    std::snprintf(on, sizeof on, "render data check: on, table 0x%llx",
                  (unsigned long long)reinterpret_cast<uintptr_t>(slot.data()));
    for (bool allowed : {true, false}) {
        Live l;
        auto t = table(arm_of({"game"}));
        std::vector<std::string> lines;
        l.allow_render_check(allowed);
        l.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
        l.on_engine_tick();
        int started = 0, said = 0;
        for (const auto &line : lines) {
            started += has(line, on);
            said += has(line, "render data check");
        }
        expect(allowed ? started == 1 && said == 1 : said == 0,
               "the engine tick starts the check at its row's address, and not when it is switched off");
    }
    Live off;
    auto t = table(arm_of({"string.guard"}));
    std::vector<std::string> lines;
    off.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
    int said = 0;
    for (const auto &line : lines)
        said += has(line, "render data check: not started: state reading is off");
    expect(said == 1, "with state reading off one line says the check never starts");
}

static void season_rollover()
{
    using namespace f1m;
    auto rows = all_rows();
    expect(standalone("career.season_rollover") && !file_guard("career.season_rollover") &&
               capability_def("career.season_rollover") &&
               capability_def("career.season_rollover")->rows ==
                   std::vector<std::string>{"career.season_rollover.preseason", "career.season_rollover.settings_call",
                                            "career.season_rollover.current_season", "career.season_rollover.sponsor_reset",
                                            "career.season_rollover.sponsor_reset_quiet"},
           "career.season_rollover needs its five rows and nothing of the running game, and is no file guard");
    static constexpr uintptr_t DBM = 0x7000;
    Fake p;
    int64_t season = 2023, first = 2024;
    uint8_t settings[0x20] = {};
    p.allow(settings, sizeof settings);
    uintptr_t asked = 0;
    p.fns[at(rows, "career.season_rollover.current_season")] = [&](uintptr_t out, uintptr_t dbm, uintptr_t) {
        asked = dbm;
        std::memcpy(reinterpret_cast<void *>(out), &season, sizeof season);
        return out;
    };
    Live l;
    auto t = table(arm_of({"career.season_rollover"}));
    std::vector<std::string> lines;
    l.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
    expect(t.status("career.season_rollover").ok() && p.hooks.size() == 4 && p.hooked(Hook::preseason_start) &&
               p.hooked(Hook::preseason_settings) && p.hooked(Hook::preseason_sponsors) &&
               p.hooked(Hook::preseason_sponsors_quiet),
           "armed alone, the pre-season start, its settings call and its two sponsor resets are hooked");
    bool aside = false;
    auto run = [&](int64_t current, int64_t games) {
        season = current;
        first = games;
        std::memcpy(settings + 8, &first, sizeof first);
        lines.clear();
        aside = l.on_preseason_settings(DBM, reinterpret_cast<uintptr_t>(settings));
        std::memcpy(&first, settings + 8, sizeof first);
        return first;
    };
    expect(run(2023, 2024) == 0 && asked == DBM && lines.size() == 1 && has(lines[0], "season 2023"),
           "a career of an earlier season has the game's first season set aside, with one line");
    expect(run(2008, 2024) == 0 && aside, "so has one of any earlier season");
    Preseason now;
    {
        PreseasonScope outer(now, DBM);
        run(2023, 2024);
        now.earlier = aside;
        lines.clear();
        expect(!l.on_preseason_sponsors(now, DBM, true) && lines.size() == 1 && has(lines[0], "custom team"),
               "reaching 2024 from 2023, the sponsor reset is told it is not the first season");
        expect(!l.on_preseason_sponsors(now, DBM, false), "a flag that was not set stays so");
        expect(l.on_preseason_sponsors(now, DBM + 8, true), "another database's reset is left alone");
        {
            PreseasonScope inner(now, DBM);
            expect(l.on_preseason_sponsors(now, DBM, true), "a run starts knowing nothing of the one around it");
        }
        expect(!l.on_preseason_sponsors(now, DBM, true), "and gives it back when it ends");
    }
    expect(now.dbm == 0 && !now.earlier && l.on_preseason_sponsors(now, DBM, true), "after the pre-season start nothing is kept");
    try {
        PreseasonScope left(now, DBM);
        now.earlier = true;
        throw 1;
    } catch (int) {
    }
    expect(now.dbm == 0 && !now.earlier, "nor after a run left early");
    for (int64_t current : {2024, 2025, 0, -1}) {
        PreseasonScope stock(now, DBM);
        run(current, 2024);
        now.earlier = aside;
        expect(l.on_preseason_sponsors(now, DBM, true) &&
                   l.on_preseason_settings(DBM, reinterpret_cast<uintptr_t>(settings)) == false,
               "a career that started in 2024 keeps the game's own flag");
    }
    for (int64_t current : {2024, 2025, 2031, 0, -1})
        expect(run(current, 2024) == 2024 && lines.empty(),
               "a career that started in 2024, and a season that could not be read, are left as the game has them");
    expect(run(2023, 2030) == 2030 && lines.size() == 1 && has(lines[0], "nothing changed"),
           "settings without the first season where it was are left alone");
    p.fns.erase(at(rows, "career.season_rollover.current_season"));
    expect(run(2023, 2024) == 2024 && lines.size() == 1 && has(lines[0], "nothing changed"),
           "a season that cannot be read changes nothing");
    expect(season_rollover_off("0") && season_rollover_off("off") && !season_rollover_off("1") && !season_rollover_off(nullptr),
           "SWOFTY_F1M_SEASON_ROLLOVER=0 or off turns it off");

    Fake broken;
    broken.fail.insert(Hook::preseason_settings);
    Live other;
    auto u = table(arm_of({"career.season_rollover"}));
    lines.clear();
    other.start(&broken, rows, u, nullptr, [&](const std::string &s) { lines.push_back(s); });
    expect(!u.status("career.season_rollover").ok() && !lines.empty(), "a hook that does not go in is said and turns it off");
}

static void board_objectives()
{
    using namespace f1m;
    auto rows = all_rows();
    expect(standalone("career.board_objectives") && !file_guard("career.board_objectives") &&
               capability_def("career.board_objectives") &&
               capability_def("career.board_objectives")->rows ==
                   std::vector<std::string>{"career.board_objectives.long_term", "career.board_objectives.long_term_make",
                                            "career.board_objectives.season", "career.board_objectives.season_make"},
           "career.board_objectives needs its own four rows, none of the season change's");
    static constexpr uintptr_t DBM = 0x7000;
    Fake p;
    uintptr_t dbm = DBM;
    struct {
        uintptr_t holder;
        int64_t season;
        uint8_t flag;
    } closure{};
    int64_t team = 32;
    p.allow(&dbm, sizeof dbm);
    p.allow(&closure, sizeof closure);
    p.allow(&team, sizeof team);
    Live l;
    auto t = table(arm_of({"career.board_objectives"}));
    std::vector<std::string> lines;
    l.start(&p, rows, t, nullptr, [&](const std::string &s) { lines.push_back(s); });
    expect(t.status("career.board_objectives").ok() && p.hooks.size() == 2 && p.hooked(Hook::board_long_term) &&
               p.hooked(Hook::board_season),
           "armed alone, the two objective generators are hooked and nothing else");
    Preseason run{DBM, true};
    BoardObjective out;
    auto ask = [&](int64_t season, bool season_objective) {
        closure = {reinterpret_cast<uintptr_t>(&dbm), season, 1};
        out = {};
        lines.clear();
        return l.on_board_objective(run, reinterpret_cast<uintptr_t>(&closure), reinterpret_cast<uintptr_t>(&team),
                                    season_objective, out);
    };
    expect(ask(2024, false) && out.make == at(rows, "career.board_objectives.long_term_make") && out.dbm == DBM &&
               out.season == 2024 && out.team == 32 && out.flag == 1 && lines.size() == 1 && has(lines[0], "long-term"),
           "reaching 2024, team 32 gets its long-term objective from the game's generator");
    expect(ask(2023, true) && out.make == at(rows, "career.board_objectives.season_make") && out.season == 2023 &&
               lines.size() == 1 && has(lines[0], "season objective"),
           "and its season objective, asked with the season before");
    for (int64_t season : {2022, 2025}) {
        expect(!ask(season, false) && !ask(season - 1, true) && lines.empty(),
               "any other season is the game's own, so nothing is made twice");
    }
    team = 1;
    expect(!ask(2024, false) && !ask(2023, true), "every other team is the game's own");
    team = 32;
    run.earlier = false;
    expect(!ask(2024, false) && !ask(2023, true) && !out.make, "a career that began in 2024 is the game's own");
    run = {DBM + 8, true};
    expect(!ask(2024, false) && !ask(2023, true), "so is another database");
    run = {};
    expect(!ask(2024, false) && !ask(2023, true), "and any call outside the pre-season start");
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
           "after a list build a change is in effect from the next day on, not from the next load");
    expect(l.human_teams(&json).ok() && json == "[3,7]", "until then the last build's teams stay in effect");
    expect(l.set_human_teams("{\"teams\": [4]}", &result).ok(), "the room engine's {teams: [...]} shape is taken as the list");
    expect(l.set_human_teams("{}", &result).code == Code::refused && l.set_human_teams("[\"x\"]", &result).code == Code::refused,
           "team ids are a list of numbers");
}

static void humans_list()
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

    auto r = humans::set_teams(p, mgr, {}, {});
    expect(r.why.empty() && r.removed.empty() && count() == 10, "no human teams leave the list alone");
    r = humans::set_teams(p, mgr, {3, 7, 99}, {});
    expect(r.why.empty() && r.removed == std::vector<int64_t>({3, 7}) && count() == 8,
           "a list built before the humans were known loses exactly their teams");
    expect(std::vector<int64_t>(teams.begin(), teams.begin() + 8) == std::vector<int64_t>({1, 2, 4, 5, 6, 8, 9, 10}),
           "the other AI teams keep their order");
    r = humans::set_teams(p, mgr, {3, 7}, {});
    expect(r.why.empty() && r.removed.empty() && count() == 8, "pruning twice changes nothing more");
    r = humans::set_teams(p, mgr, {1, 2, 4, 5, 6, 8, 9, 10}, {});
    expect(r.why.empty() && r.removed.size() == 8 && count() == 0, "a list of only human teams empties");
    r = humans::set_teams(p, mgr, {1}, {1, 4, 7});
    expect(r.why.empty() && r.added == std::vector<int64_t>({4, 7}) && count() == 2 && teams[0] == 4 && teams[1] == 7,
           "teams go back on, but none a player runs");
    r = humans::set_teams(p, mgr, {}, {4, 7});
    expect(r.why.empty() && r.added.empty() && count() == 2, "a team that is on the list is not put on twice");
    put(0x16c, int32_t{2});
    r = humans::set_teams(p, mgr, {}, {5});
    expect(has(r.why, "no room") && r.added.empty() && count() == 2, "the list does not grow past its memory");
    put(0x16c, int32_t{12});

    put(0x168, int32_t{3});
    teams = {1, 2, 99999};
    r = humans::set_teams(p, mgr, {1}, {});
    expect(!r.why.empty() && r.removed.empty() && count() == 3 && teams[0] == 1, "a key that is no team id writes nothing");
    put(0x168, int32_t{20});
    r = humans::set_teams(p, mgr, {1}, {});
    expect(!r.why.empty() && count() == 20, "a count past the capacity writes nothing");
    put(0x168, int32_t{3});
    put(0x160, uintptr_t{0});
    expect(!humans::set_teams(p, mgr, {1}, {}).why.empty() && !humans::set_teams(p, 0, {1}, {}).why.empty(),
           "no list and no manager read as not read");
}

// A career that was open before the room named its teams: the list is set right before the AI's day, on the manager the
// game passes in.
static void humans_day()
{
    using namespace f1m;
    Fake p;
    World w;
    w.objs.reserve(32);
    uintptr_t c_mode = w.cls("RaceManagementGameMode"), c_ai = w.cls("AITeamsManager"), c_cust = w.cls("CustomisationManager"),
              c_handler = w.cls("SaveGameHandler"), c_db = w.cls("DatabaseManager");
    uintptr_t engine = w.obj(0xa00, 0, "GameEngine_0"), viewport = w.obj(0x100, 0, "GameViewportClient_0"),
              world = w.obj(0x200, 0, "World_0"), mode = w.obj(0x400, c_mode, "RaceManagementGameMode_0"),
              cust = w.obj(0x200, c_cust, "CustomisationManager_0"), handler = w.obj(0x250, c_handler, "SaveGameHandler_0"),
              db = w.obj(0x450, c_db, "DatabaseManager_0"), cache = w.obj(0x500, 0, "cache"),
              ai = w.obj(0x170, c_ai, "AITeamsManager"), later = w.obj(0x170, c_ai, "AITeamsManager");
    w.gengine = engine;
    w.put(engine + state::ENGINE_VIEWPORT, viewport);
    w.put(viewport + state::VIEWPORT_WORLD, world);
    w.put(world + state::WORLD_GAME_MODE, mode);
    w.put(mode + state::MODE_CUSTOMISATION, cust);
    w.put(mode + state::MANAGEMENT_AI_TEAMS, ai);
    w.put(cust + state::CUSTOMISATION_SAVE_HANDLER, handler);
    w.put(handler + state::SAVE_HANDLER_DB, db);
    w.put(db + state::DB_CACHE, cache);
    auto own = [&](int64_t team) { w.put(cache + state::CACHE_PLAYER + state::PLAYER_TEAM, team); };
    own(3);
    uintptr_t named = w.obj(0x80, 0, "CareerSave_0");
    std::u16string id(32, u'A');
    auto save_id = [&](char16_t digit) {
        id.assign(32, digit);
        w.put(named + career::NAME_STRING, reinterpret_cast<uintptr_t>(id.data()));
        w.put(named + career::NAME_STRING + 8, int32_t{32});
        w.put(named + career::NAME_STRING + 12, int32_t{32});
    };
    save_id(u'A');
    w.put(handler + career::HANDLER_NAME, named);
    p.allow(id.data(), id.size() * sizeof(char16_t));
    w.allow_all(p);
    std::vector<int64_t> teams(12, 0), others(12, 0);
    p.allow(teams.data(), teams.size() * sizeof(int64_t));
    p.allow(others.data(), others.size() * sizeof(int64_t));
    auto list = [&](uintptr_t manager, std::vector<int64_t> &at, const std::vector<int64_t> &with) {
        std::copy(with.begin(), with.end(), at.begin());
        w.put(manager + humans::MANAGER_TEAMS, reinterpret_cast<uintptr_t>(at.data()));
        w.put(manager + humans::MANAGER_TEAMS + 8, static_cast<int32_t>(with.size()));
        w.put(manager + humans::MANAGER_TEAMS + 12, int32_t{12});
    };
    auto now = [&](uintptr_t manager) {
        uintptr_t data = 0;
        int32_t n = 0;
        p.get(manager + humans::MANAGER_TEAMS, &data);
        p.get(manager + humans::MANAGER_TEAMS + 8, &n);
        auto *t = reinterpret_cast<int64_t *>(data);
        return std::vector<int64_t>(t, t + n);
    };
    using Teams = std::vector<int64_t>;
    // One action with a score entry for each of the teams 1 to 5.
    auto put = [](std::vector<uint8_t> &v, size_t off, auto x) { std::memcpy(v.data() + off, &x, sizeof x); };
    std::vector<uint8_t> action(0x100, 0), decision(0x100, 0), scores(0x770 * 5, 0);
    for (int64_t i = 0; i < 5; i++)
        put(scores, static_cast<size_t>(i) * 0x770, i + 1);
    decision[0xd0] = 1;
    put(action, 0x10, reinterpret_cast<uintptr_t>(decision.data()));
    put(action, 0x30, reinterpret_cast<uintptr_t>(scores.data()));
    put(action, 0x38, int32_t{5});
    put(action, 0x40, uint32_t{0x1f});
    put(action, 0x58, int32_t{5});
    std::vector<uintptr_t> actions = {reinterpret_cast<uintptr_t>(action.data()), 0};
    for (auto *v : {&action, &decision, &scores})
        p.allow(v->data(), v->size());
    p.allow(actions.data(), actions.size() * sizeof(uintptr_t));
    for (uintptr_t m : {ai, later}) {
        w.put(m + humans::MANAGER_ACTIONS, reinterpret_cast<uintptr_t>(actions.data()));
        w.put(m + humans::MANAGER_ACTIONS + 8, int32_t{1});
    }

    auto rows = all_rows();
    rows["ue.guobjectarray"].address = reinterpret_cast<uintptr_t>(w.arr.data());
    rows["ue.name_pool"].address = reinterpret_cast<uintptr_t>(w.pool.data());
    rows["ue.gengine"].address = reinterpret_cast<uintptr_t>(&w.gengine);
    rows["career.humans.ai_team_filter_site"].address = at(rows, "career.humans.ai_team_filter");
    std::vector<std::string> lines;
    Live l;
    auto t = table(arm_of({"game", "career.humans"}));
    l.start(&p, rows, t, nullptr, [&](const std::string &x) { lines.push_back(x); }, "Steam 1.11.0");
    expect(p.hooked(Hook::day_end) && p.hooked(Hook::ai_team_filter), "career.humans puts in the day end too");
    lines.clear();
    std::string result, json;
    l.on_engine_tick();
    std::string audit;
    expect(l.humans_audit([&](Status, std::string x) { audit = std::move(x); }).ok(), "the audit goes through the game queue");
    game_queue().drain();
    expect(has(audit, "\"manager\":" + std::to_string(ai)), "and reads the manager of the career's own game mode");
    lines.clear();
    auto poll = [&] {
        size_t n = lines.size();
        check::pass_time(1000);
        l.on_engine_tick();
        lines.resize(n);
    };
    auto build = [&](const Teams &all) {
        Teams on;
        for (int64_t x : all)
            if (l.on_ai_team_filter(x) && x != 3)
                on.push_back(x);
        return on;
    };

    list(ai, teams, build({1, 2, 3, 4, 5}));
    l.on_day_begin(100, ai);
    expect(now(ai) == Teams({1, 2, 4, 5}) && lines.empty(), "with no room the game's list stays as it is, and nothing is logged");

    expect(l.set_human_teams("{\"teams\": [1, 3]}", &result, 9).ok() && has(result, "now"),
           "a guest joins while the career is open");
    expect(now(ai) == Teams({1, 2, 4, 5}), "the list is the game's until its next day");
    l.on_day_begin(101, ai);
    expect(now(ai) == Teams({2, 4, 5}), "the guest's team is off the list before the AI's day");
    expect(lines.size() == 1 && has(lines[0], "day 101") && has(lines[0], "took team 1 off"), "and the log says so");
    expect(l.human_teams(&json).ok() && json == "[1]", "human_teams names it");
    l.on_day_begin(102, ai);
    expect(now(ai) == Teams({2, 4, 5}) && lines.size() == 1, "the next day has nothing to do and logs nothing");

    expect(l.set_human_teams("[3, 5]", &result, 9).ok(), "the guest takes another team");
    l.on_day_begin(103, ai);
    expect(now(ai) == Teams({2, 4, 1}) && lines.size() == 3 && has(lines[1], "took team 5 off") &&
               has(lines[2], "gave team 1 back"),
           "its old team goes back to the AI and the new one comes off");

    // A career loaded again: the build leaves the guest's team out, and what was off the list before is forgotten.
    list(later, others, build({1, 2, 3, 4, 5}));
    expect(now(later) == Teams({1, 2, 4}), "a list built while the room runs leaves the players' teams out");
    lines.clear();
    l.on_day_begin(104, later);
    expect(now(later) == Teams({1, 2, 4}) && lines.empty(), "and its first day has nothing to do");
    expect(l.human_teams(&json).ok() && json == "[3,5]", "human_teams names the ones the build left out");
    poll();
    l.closed(9);
    check::pass_time(10 * Live::GONE_MS);
    poll();
    l.on_day_begin(105, later);
    expect(now(later) == Teams({1, 2, 4}), "with the room's connection gone for long, its career keeps the players' teams");
    expect(l.set_human_teams("[3, 5]", &result, 10).ok(), "the room is there again");
    l.closed(9);
    save_id(u'B');
    poll();
    l.on_day_begin(106, later);
    expect(now(later) == Teams({1, 2, 4}) && lines.empty(), "a career the connected room loads is its career too");
    l.closed(10);
    save_id(u'C');
    poll();
    own(0);
    l.on_day_begin(107, later);
    l.on_day_begin(108, later);
    expect(now(later) == Teams({1, 2, 4}) && lines.size() == 1 && has(lines[0], "the player's own team does not read"),
           "while the player's own team does not read no team goes back, and that is logged once");
    own(3);
    l.on_day_begin(109, later);
    expect(now(later) == Teams({1, 2, 4, 5}) && lines.size() == 2 && has(lines[1], "gave team 5 back"),
           "in another career after the room the guest's team is the AI's again, the player's own is not");

    lines.clear();
    expect(l.set_human_teams("[2, 3]", &result, 11).ok(), "a room on a list that does not read");
    others[1] = 99999;
    l.on_day_begin(110, later);
    l.on_day_begin(111, later);
    expect(lines.size() == 1 && has(lines[0], "no team id") && others[1] == 99999, "a failure is logged once, with its reason");
    others[1] = 2;
    l.on_day_begin(112, later);
    expect(now(later) == Teams({1, 4, 5}) && lines.size() == 2 && has(lines[1], "took team 2 off"), "the next day tries again");
    l.on_day_begin(113, 0);
    expect(lines.size() == 2, "a day end with no manager writes nothing");

    lines.clear();
    expect(l.set_human_teams("{\"teams\": [1, 3], \"daily\": false}", &result, 11).ok(), "a room that turns the daily list off");
    l.on_day_begin(113, later);
    expect(now(later) == Teams({1, 4, 5}) && lines.empty(), "leaves the list as it is");
    expect(l.set_human_teams("[3]", &result, 11).ok(), "that guest leaves");
    put(scores, 0x770, int64_t{77});
    l.on_day_begin(114, later);
    l.on_day_begin(115, later);
    expect(now(later) == Teams({1, 4, 5}) && lines.size() == 1 && has(lines[0], "no scores for 1 team"),
           "a team the game has no score entry for stays off, since the game would read it unchecked");
    put(scores, 0x770, int64_t{2});
    l.on_day_begin(116, later);
    expect(now(later) == Teams({1, 4, 5, 2}) && lines.size() == 2 && has(lines[1], "gave team 2 back"), "with one it goes back");

    // The player's own career after the room: the game builds its list before the core has seen which career it is.
    expect(l.set_human_teams("{\"teams\": [1, 3], \"daily\": false}", &result, 12).ok(), "a last room, with the daily list off");
    poll();
    l.closed(12);
    save_id(u'D');
    list(later, others, build({1, 2, 3, 4, 5}));
    expect(now(later) == Teams({2, 4, 5}), "the career's list is built without the last room's team");
    poll();
    lines.clear();
    l.on_day_begin(117, later);
    expect(now(later) == Teams({2, 4, 5, 1}) && lines.size() == 1 && has(lines[0], "gave team 1 back"),
           "and its first day gives the team back, although the room had turned the daily list off");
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
              c_comms = w.cls("RaceSimNotificationsManager"), c_sim = w.cls("RaceSimManager");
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
    w.put(s + ue::OBJ_CLASS, c_sim);
    w.put(mode + state::SIM_MODE_SIM, s);
    std::memcpy(sim.data() + sim::SESSION, &sess, 8);
    session[sim::COUNT] = 3;
    sim[sim::PLAYER_TEAM] = 1;
    sim[sim::CARS + 1 * sim::CAR_STRIDE + sim::CAR_TEAM] = sim[sim::CARS + 2 * sim::CAR_STRIDE + sim::CAR_TEAM] = 1;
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
    a = {};
    l.command(0, "radio", "{\"accept\": true, \"dilemma\": 1}", a.done());
    l.on_engine_tick();
    expect(a.status.code == Code::refused && calls.size() == 2, "another team's car never answers this player's radio");
    w.put(mode + state::SIM_MODE_COMMS, other);
    a = {};
    l.command(1, "radio", "{\"accept\": true, \"dilemma\": 3}", a.done());
    l.on_engine_tick();
    expect(a.status.code == Code::refused && has(a.status.reason, "notifications manager") && calls.size() == 2,
           "without a notifications manager of its class, radio is refused and nothing is called");
}

static void guest_orders()
{
    using namespace f1m;
    Fake p;
    Live l;
    Events ev;
    auto rows = all_rows();
    auto t = table();
    World w;
    w.race(p, rows);
    l.start(&p, rows, t, ev.emit(), [](const std::string &) {});
    std::vector<uint8_t> sim(sim::OBJECT_SIZE, 0), session(0x5d610, 0), handlers(0x100, 0),
        weekend(setup::block(0, 3) + setup::SIZE, 0);
    for (auto *v : {&sim, &session, &handlers, &weekend})
        p.allow(v->data(), v->size());
    auto s = reinterpret_cast<uintptr_t>(sim.data()), h = reinterpret_cast<uintptr_t>(handlers.data());
    auto put = [&](uintptr_t off, auto v) { std::memcpy(sim.data() + off, &v, sizeof v); };
    put(sim::SESSION, reinterpret_cast<uintptr_t>(session.data()));
    auto strategies = reinterpret_cast<uintptr_t>(weekend.data());
    std::memcpy(handlers.data() + setup::WEEKEND, &strategies, 8);
    session[sim::COUNT] = 4;
    put(sim::SESSION_TYPE, uint8_t(3));
    put(sim::PLAYER_TEAM, uint8_t(0));
    for (unsigned i = 0; i < 4; i++) {
        put(sim::CARS + i * sim::CAR_STRIDE + sim::CAR_INDEX, uint8_t(i));
        put(sim::CARS + i * sim::CAR_STRIDE + sim::CAR_TEAM, uint8_t(i >> 1));
    }
    l.on_race_tick(s);
    std::memcpy(handlers.data() + sim::HANDLER_SIM, &s, sizeof s);
    w.show(s);
    l.on_registrar(h);
    auto order = [&](unsigned car, uintptr_t at) -> uint8_t & {
        return sim[sim::DRIVER_COMMANDS + car * sim::COMMAND_STRIDE + at];
    };
    auto run = [&](unsigned car) -> uint8_t & { return sim[sim::CARS + car * sim::CAR_STRIDE + orders::CAR_PIT_RUN]; };
    std::vector<uintptr_t> reasons;
    p.fns[at(rows, "race.cmd.pit_call_in")] = [&](uintptr_t, uintptr_t car, uintptr_t reason) {
        reasons.push_back(reason);
        order(static_cast<unsigned>(car), orders::PIT) = order(static_cast<unsigned>(car), orders::PIT_ON) = 1;
        return uintptr_t(0);
    };
    Answer a;
    auto give = [&](int car, const char *name, const char *args) {
        a = {};
        Status queued = l.command(car, name, args, a.done());
        if (!queued.ok())
            return queued;
        l.on_engine_tick();
        return a.status;
    };
    expect(give(2, "pit_call_in", "{\"value\": true, \"reason\": 7}").ok() && reasons == std::vector<uintptr_t>{7},
           "a call-in keeps the reason the player's screen gave it");
    expect(give(2, "pit_call_in", "{\"value\": true, \"reason\": 9}").code == Code::refused, "a reason is a PitLaneReason");
    order(2, orders::PIT_PENALTY) = 1;
    expect(give(2, "pit_cancel", "{}").ok() && order(2, orders::PIT) == 1 && order(2, orders::PIT_ON) == 0 &&
               order(2, orders::PIT_PENALTY) == 0 && reasons.size() == 1,
           "a cancel takes the call back and calls no car in");
    run(2) = 1;
    order(2, orders::PIT) = 0;
    order(2, orders::PIT_ON) = 1;
    expect(give(2, "pit_call_in", "{\"value\": false}").ok() && order(2, orders::PIT) == 1 && order(2, orders::PIT_ON) == 0 &&
               reasons.size() == 1,
           "a call-in taken back with value false cancels too");
    run(2) = 2;
    expect(give(2, "pit_cancel", "{}").code == Code::refused && has(a.status.reason, "in the pits"),
           "a car in the pits has nothing left to cancel");
    run(2) = orders::IN_GARAGE;
    expect(give(2, "pit_cancel", "{}").code == Code::refused, "nor has one in its garage");
    // The game keeps such an order until the car is back on the road, and calls it in again there.
    order(2, orders::PIT) = order(2, orders::PIT_ON) = 0;
    p.fns[at(rows, "race.cmd.pit_request")] = [&](uintptr_t, uintptr_t car, uintptr_t) {
        order(static_cast<unsigned>(car), orders::PIT) = order(static_cast<unsigned>(car), orders::PIT_ON) = 1;
        return uintptr_t(0);
    };
    auto &reason = sim[sim::CARS + 2 * sim::CAR_STRIDE + orders::CAR_PIT_REASON];
    const std::pair<const char *, const char *> calls[] = {{"pit_call_in", "{}"}, {"pit_request", "{\"tyre\": 3}"}};
    for (const auto &[name, args] : calls) {
        for (uint8_t in : {uint8_t(2), uint8_t(3), orders::IN_BOX, orders::IN_GARAGE, orders::SET_UP}) {
            order(2, orders::PIT) = order(2, orders::PIT_ON) = 0;
            run(2) = in;
            const char *why = in > orders::IN_BOX ? "already in its garage" : "already in the pits";
            expect(give(2, name, args).code == Code::refused && has(a.status.reason, why) && !order(2, orders::PIT) &&
                       !order(2, orders::PIT_ON),
                   "a car that is in is not called in, now or later");
            // As after a red flag, when the game takes the order where the car stands.
            reason = orders::HELD_IN;
            expect(give(2, name, args).ok() && order(2, orders::PIT) == 1, "but one the session holds there may choose");
            reason = 0;
        }
        for (uint8_t out : {uint8_t(0), uint8_t(1)}) {
            order(2, orders::PIT) = order(2, orders::PIT_ON) = 0;
            run(2) = out;
            expect(give(2, name, args).ok() && order(2, orders::PIT_ON) == 1, "and one on the road is called in");
        }
    }
    order(2, orders::PIT_ON) = 0;
    reasons.resize(1);
    run(2) = 0;
    order(2, orders::PIT) = 0;
    expect(give(2, "pit_cancel", "{}").code == Code::refused, "no call, no cancel");
    order(2, orders::RETIRE) = 1;
    expect(give(2, "pit_request", "{\"tyre\": 3}").code == Code::refused && has(a.status.reason, "retiring"),
           "a retiring car is refused a stop, which the game ignores");
    order(2, orders::RETIRE) = 0;
    p.fns[at(rows, "race.cmd.pace")] = [](uintptr_t, uintptr_t, uintptr_t) { return uintptr_t(0); };
    expect(give(2, "pace", "{\"value\": 2}").code == Code::refused, "an order the game did not take is never ok");
    bool plan = false;
    p.fns[at(rows, "race.cmd.strategy_set_active")] = [&](uintptr_t, uintptr_t, uintptr_t) {
        plan = true;
        return uintptr_t(0);
    };
    expect(give(2, "strategy", "{\"value\": 1}").code == Code::refused && !plan,
           "another player's plan is not the host's game's to switch");
    // As the game's own handlers: the reply first, if enough of the session went by since the last, then the mode.
    float replied = 0;
    unsigned replies = 0;
    const auto last_reply = [&] {
        float v = 0;
        std::memcpy(&v, handlers.data() + orders::LAST_REPLY, sizeof v);
        return v;
    };
    for (const auto &[row, at_value] :
         {std::pair{"race.cmd.pace", 0x3}, {"race.cmd.lift_coast", 0x1}, {"race.cmd.ers", 0x5}, {"race.cmd.attack", 0x7}})
        p.fns[at(rows, row)] = [&, value = uintptr_t(at_value)](uintptr_t, uintptr_t car, uintptr_t v) {
            const float now = 500, last = last_reply();
            if (!(last > 0) || now - last >= 5) {
                std::memcpy(handlers.data() + orders::LAST_REPLY, &now, sizeof now);
                replied = float(car);
                replies++;
            }
            order(static_cast<unsigned>(car), value - 1) = 1;
            order(static_cast<unsigned>(car), value) = uint8_t(v);
            return uintptr_t(0);
        };
    for (const float before : {0.0f, 400.0f, 498.0f}) {
        std::memcpy(handlers.data() + orders::LAST_REPLY, &before, sizeof before);
        for (const char *name : {"pace", "lift_coast", "ers", "attack"})
            expect(give(2, name, "{\"value\": 1}").ok() && !replies && last_reply() == before,
                   "another player's order is taken without a word on the host's radio");
    }
    expect(give(1, "pace", "{\"value\": 1}").ok() && !replies, "the host's own driver keeps the game's pause between replies");
    const float long_ago = 400;
    std::memcpy(handlers.data() + orders::LAST_REPLY, &long_ago, sizeof long_ago);
    expect(give(1, "pace", "{\"value\": 2}").ok() && replies == 1 && replied == 1 && last_reply() == 500,
           "and answers as ever, whatever another player just ordered");
    expect(give(1, "strategy", "{\"value\": 1}").ok() && plan, "the player's own is");

    expect(give(2, "tyre_select", "{\"value\": 4}").code == Code::refused &&
               give(2, "fuel_load", "{\"fuel\": 20}").code == Code::refused,
           "the handlers that need the player's own car are not run for another's");
    uint8_t &gearbox = weekend[setup::block(0, 2) - car_setup::STORED + car_setup::REPLACED + 5];
    bool fits = true;
    p.fns[at(rows, "race.cmd.quali_replace_part")] = [&](uintptr_t, uintptr_t, uintptr_t) {
        gearbox = fits;
        return uintptr_t(0);
    };
    expect(give(2, "quali_replace_part", "{\"part\": 5}").ok(), "a part change the weekend shows is taken");
    fits = false;
    expect(give(2, "quali_replace_part", "{\"part\": 5}").code == Code::refused &&
               give(2, "quali_replace_part", "{\"part\": 9}").code == Code::refused,
           "one it does not show, or of no part the game has, is not");
    expect(give(2, "pit_release", "{}").ok() && order(2, orders::RELEASE) == 1 && order(2, orders::RELEASED) == 1,
           "another player's car leaves its garage by its own block alone");
    order(2, orders::RELEASE) = order(2, orders::RELEASED) = 0;
    expect(give(2, "auto_stop", "{}").ok() && order(2, orders::RUN_PLAN_STOP) == 1,
           "a run plan ends in the car's own orders, not in the host's panel");
    order(2, orders::RUN_PLAN_STOP) = 0;
    expect(give(2, "delegation", "{\"value\": true}").code == Code::refused, "nobody hands over another player's car");

    orders::Echo echo;
    auto host = [&](int pace, int called) {
        std::string one = "{\"cars\": [";
        for (int i : {1, 2})
            one += std::string(i == 2 ? ", " : "") + "{\"index\": " + std::to_string(i) +
                   ", \"driver_commands\": {\"pace\": " + std::to_string(pace) + ", \"pit_called\": " + std::to_string(called) +
                   "}}";
        return one + "]}";
    };
    std::memset(sim.data() + sim::DRIVER_COMMANDS, 0, 4 * sim::COMMAND_STRIDE);
    order(1, 0x2) = 1;
    order(1, 0x3) = 4;
    echo.show(p, s, host(2, 1));
    expect(order(1, 0x3) == 4 && order(1, orders::PIT_ON) == 1 && order(2, 0x3) == 0,
           "the host's values show on the guest's own cars, and one just asked for waits");
    echo.show(p, s, host(4, 1));
    expect(order(1, 0x3) == 4 && order(1, 0x2) == 0, "the host's game took it: nothing is left to fire later");
    order(1, 0x2) = 1;
    order(1, 0x3) = 1;
    for (unsigned i = 0; i < orders::Echo::PATIENCE; i++)
        echo.show(p, s, host(4, 0));
    expect(order(1, 0x3) == 4 && order(1, 0x2) == 0 && order(1, orders::PIT_ON) == 0,
           "one the host's game never took goes back to what the car does");

    auto released = [&](unsigned car) { return order(car, orders::RELEASED) == 1; };
    for (unsigned car : {1u, 2u}) {
        order(car, orders::RELEASE) = order(car, orders::RELEASED) = 1;
        run(car) = orders::IN_GARAGE;
    }
    for (unsigned i = 0; i < orders::Echo::PATIENCE * 2; i++)
        echo.show(p, s, host(4, 0));
    expect(released(1), "a car just sent out keeps its release while the host's game still has it in the garage");
    for (uint8_t leaving : {uint8_t(9), uint8_t(8), uint8_t(5)}) {
        run(1) = leaving;
        for (unsigned i = 0; i < orders::Echo::RELEASE_PATIENCE; i++)
            echo.show(p, s, host(4, 0));
        expect(released(1), "and all the way out of the pit lane");
    }
    run(1) = run(2) = 0;
    echo.show(p, s, host(4, 0));
    expect(!released(1) && order(1, orders::RELEASE) == 0,
           "it ends once the car is out on the track, so the next time in the garage it can be sent out again");
    expect(released(2), "another team's car keeps its own");
    run(1) = orders::IN_GARAGE;
    order(1, orders::RELEASE) = order(1, orders::RELEASED) = 1;
    for (unsigned i = 1; i < orders::Echo::RELEASE_PATIENCE; i++)
        echo.show(p, s, host(4, 0));
    expect(released(1), "a car that waits for its gap stays sent out");
    echo.show(p, s, host(4, 0));
    expect(!released(1), "one the host's game never let out can be sent out again");
    auto refused = [](unsigned car) {
        return "{\"cars\": [{\"index\": " + std::to_string(car) + ", \"driver_commands\": {}, \"release_refused\": true}]}";
    };
    order(1, orders::RELEASE) = order(1, orders::RELEASED) = 1;
    echo.show(p, s, refused(2));
    expect(released(1) && released(2), "a refusal is for one car, and only for the guest's own");
    echo.show(p, s, refused(1));
    expect(!released(1) && order(1, orders::RELEASE) == 0, "one the host refused can be sent out again at once");
    order(1, orders::RELEASE) = order(1, orders::RELEASED) = 1;
    run(1) = 8;
    echo.show(p, s, refused(1));
    expect(released(1), "a car on its way out keeps going");
    run(1) = orders::IN_GARAGE;
    order(1, orders::RELEASE) = order(1, orders::RELEASED) = 0;

    order(1, orders::PIT) = order(1, orders::PIT_ON) = 1;
    echo.show(p, s, host(4, 0));
    expect(order(1, orders::PIT_ON) == 1, "a call-in just given stays while the host's game has not taken it");
    echo.show(p, s, host(4, 1));
    run(1) = orders::IN_PITS;
    echo.show(p, s, host(4, 1));
    expect(order(1, orders::PIT_ON) == 1 && order(1, orders::PIT) == 0, "it stays through the stop");
    run(1) = 0;
    echo.show(p, s, host(4, 0));
    expect(order(1, orders::PIT_ON) == 0, "and ends with it");
}

static void car_setups()
{
    using namespace f1m;
    Fake p;
    Live l;
    Events ev;
    auto rows = all_rows();
    auto t = table();
    World ue_world;
    ue_world.race(p, rows);
    std::vector<std::string> logged;
    l.start(&p, rows, t, ev.emit(), [&](const std::string &x) { logged.push_back(x); });
    std::vector<uint8_t> sim(sim::OBJECT_SIZE, 0), session(0x5d610, 0), handlers(0x100, 0),
        weekend(recording::WEEKEND_SIM + 8, 0), sets(4 * car_setup::TYRE_SET_SIZE, 0);
    for (auto *v : {&sim, &session, &handlers, &weekend, &sets})
        p.allow(v->data(), v->size());
    auto addr = [](std::vector<uint8_t> &v) { return reinterpret_cast<uintptr_t>(v.data()); };
    uintptr_t s = addr(sim), h = addr(handlers), w = addr(weekend), table_at = addr(sets);
    auto put = [&](uintptr_t off, auto v) { std::memcpy(sim.data() + off, &v, sizeof v); };
    put(sim::SESSION, addr(session));
    std::memcpy(handlers.data() + setup::WEEKEND, &w, 8);
    auto of_weekend = [&](uintptr_t off, uintptr_t v) { std::memcpy(weekend.data() + off, &v, 8); };
    of_weekend(recording::WEEKEND_SIM, s);
    of_weekend(car_setup::WEEKEND_PARTS, 1);
    of_weekend(car_setup::WEEKEND_RULES, 1);
    session[sim::COUNT] = 4;
    session[car_setup::STAGE] = 3;
    for (unsigned i = 0; i < 4; i++)
        put(sim::CARS + i * sim::CAR_STRIDE + sim::CAR_TEAM, uint8_t(i >> 1));
    int32_t count = 4;
    std::memcpy(weekend.data() + car_setup::TYRE_SETS + 2 * car_setup::TYRE_SETS_STRIDE, &table_at, 8);
    std::memcpy(weekend.data() + car_setup::TYRE_SETS + 2 * car_setup::TYRE_SETS_STRIDE + 8, &count, 4);
    sets[3 * car_setup::TYRE_SET_SIZE + car_setup::TYRE_SET_TYPE] = 2;
    uint8_t *stored = weekend.data() + setup::block(0, 2);
    uint32_t driver = 77;
    std::memcpy(stored + setup::DRIVER, &driver, 4);
    std::memcpy(stored + setup::FUEL, std::array{12.5f}.data(), 4);
    stored[setup::TYRE_TYPE] = 2;
    stored[setup::TYRE_ID] = 3;
    // The screen's sliders at 0.5 degrees of toe, 3.1 of camber, bars 5, front wing 5.5 and rear wing 12.5.
    const std::array<float, 5> shown = {0.5f, 0.5f, 0.5f, 0.55f, 0.5f};
    std::memcpy(stored - car_setup::STORED + car_setup::SHOWN, shown.data(), sizeof shown);
    int32_t flying = 2, extra = 1;
    put(car_setup::PLANS, flying);
    put(car_setup::PLANS + 4, uint8_t(1));
    put(car_setup::PLANS + 8, extra);
    l.on_race_tick(s);
    std::memcpy(handlers.data() + sim::HANDLER_SIM, &s, sizeof s);
    ue_world.show(s);
    l.on_registrar(h);
    std::string said;
    auto ask = [&](bool submit) {
        said.clear();
        l.setup_changed(2, submit, [&](std::string v) { said = std::move(v); });
        l.on_engine_tick();
        return said;
    };
    std::string why;
    auto v = car_setup::parse(ask(false), &why);
    expect(v && v->fuel == 12.5f && v->tyre_id == 3 && v->tyre_type == 2 && v->parts == shown && v->plan &&
               *v->plan == car_setup::Plan{2, 1, true},
           "a change before a session says all the screen shows, sliders 0..1 and the plan with it");
    stored[setup::TYRE_TYPE] = 1;
    v = car_setup::parse(ask(false), &why);
    expect(v && v->tyre_id == 3 && v->tyre_type == 2, "a tyre set goes out with its own compound, not the one of the set before");
    stored[setup::TYRE_TYPE] = 2;

    std::memcpy(stored - car_setup::STORED + car_setup::SHOWN, std::array<float, 5>{}.data(), 20);
    const uintptr_t wanted = car_setup::SEATS + car_setup::SEAT_WANTED_COUNT;
    put(wanted, int32_t(9));
    std::vector<unsigned> checked;
    int32_t seen = -1;
    p.fns[at(rows, "race.setup.pit_lane")] = [&](uintptr_t object, uintptr_t one, uintptr_t) {
        const auto *car = reinterpret_cast<const uint8_t *>(one);
        if (object == w && car[1])
            checked.push_back(car[0]);
        std::memcpy(&seen, sim.data() + wanted, 4);
        return uintptr_t(0);
    };
    bool takes = true;
    p.fns[at(rows, "race.cmd.setup_update")] = [&](uintptr_t, uintptr_t car, uintptr_t from) {
        if (takes)
            std::memcpy(weekend.data() + setup::block(0, static_cast<unsigned>(car)), reinterpret_cast<void *>(from),
                        setup::SIZE);
        return uintptr_t(0);
    };
    Answer a;
    auto give = [&](const std::string &args) {
        a = {};
        Status queued = l.command(2, "car_setup", args, a.done());
        if (!queued.ok())
            return queued;
        l.on_engine_tick();
        return a.status;
    };
    v->fuel = 30;
    expect(give(car_setup::dump(*v)).ok() && !std::memcmp(stored + setup::TOE, shown.data(), sizeof shown),
           "the host's game takes it");
    expect(checked == std::vector<unsigned>{2}, "and looks for a pit lane start of the car");
    swofty::json::Error bad;
    const auto told = swofty::json::parse(a.result, &bad)["setup"];
    expect(bad.ok() && told["fuel"].as_double() == 30 && told["tyre"].as_int() == 3 && told["tyre_type"].as_int() == 2 &&
               told["toe"].as_double() == 0.5,
           "and says what the car has now");
    uint32_t kept = 0;
    std::memcpy(&kept, stored + setup::DRIVER, 4);
    int32_t laps = 0;
    std::memcpy(&laps, sim.data() + sim::CARS + 2 * sim::CAR_STRIDE + car_setup::CAR_PLAN, 4);
    expect(kept == 77 && laps == 2, "with the driver left as he is and the run plan on the car");
    v->fuel = 31;
    const std::vector<uint8_t> untouched(stored, stored + setup::SIZE);
    for (uintptr_t off : {recording::WEEKEND_SIM, car_setup::WEEKEND_PARTS, car_setup::WEEKEND_RULES}) {
        of_weekend(off, 0);
        expect(has(give(car_setup::dump(*v)).reason, "not there yet") && !std::memcmp(stored, untouched.data(), setup::SIZE) &&
                   checked.size() == 1,
               "without what the pit lane check goes through nothing changes and the game is not asked");
        of_weekend(off, off == recording::WEEKEND_SIM ? s : 1);
    }
    auto looks = p.fns[at(rows, "race.setup.pit_lane")];
    p.fns.erase(at(rows, "race.setup.pit_lane"));
    v->fuel = 30.5f;
    expect(give(car_setup::dump(*v)).ok() && has(a.result, "on the car, but the game's check for a pit lane start failed") &&
               !std::memcmp(stored + setup::FUEL, &v->fuel, 4),
           "a check that fails after the change says so and does not call it refused");
    {
        auto both = *v;
        both.plan = car_setup::Plan{0, 0, false};
        std::string note;
        const car_setup::Calls calls{at(rows, "race.cmd.setup_update"), at(rows, "race.cmd.setup_submit"),
                                     at(rows, "race.setup.pit_lane"), true};
        expect(!car_setup::apply(p, s, h, calls, 2, both, &note) && has(note, "pit lane start failed") && has(note, "run plan"),
               "a run plan that fails as well does not hide it");
    }
    {
        const std::vector<uint8_t> was(stored, stored + setup::SIZE);
        const uint8_t stage = session[car_setup::STAGE];
        const car_setup::Calls calls{at(rows, "race.cmd.setup_update"), at(rows, "race.cmd.setup_submit"), 0, true};
        const auto had = *car_setup::stored(p, h, 2);
        auto other = had;
        other.fuel = 88;
        other.parts = {0.11f, 0.22f, 0.33f, 0.44f, 0.99f};
        for (uint8_t race : {car_setup::RACE, car_setup::SPRINT}) {
            session[car_setup::STAGE] = race;
            std::memcpy(stored, was.data(), setup::SIZE);
            std::string note;
            const bool took = !car_setup::apply(p, s, h, calls, 2, other, &note);
            const auto now = *car_setup::stored(p, h, 2);
            expect(took && has(note, "breaks parc ferme") && now.fuel == 88 && now.parts[3] == 0.44f &&
                       now.parts[0] == had.parts[0] && now.parts[1] == had.parts[1] && now.parts[2] == had.parts[2] &&
                       now.parts[4] == had.parts[4],
                   "without the check a race's set-up gives the fuel and front wing, and what parc ferme holds stays");
            auto fuel = now;
            fuel.fuel = 90;
            note.clear();
            expect(!car_setup::apply(p, s, h, calls, 2, fuel, &note) && note.empty() && car_setup::stored(p, h, 2)->fuel == 90,
                   "and one that breaks nothing says nothing");
        }
        session[car_setup::STAGE] = stage;
        std::string note;
        expect(!car_setup::apply(p, s, h, calls, 2, other, &note) && note.empty() &&
                   car_setup::stored(p, h, 2)->parts == other.parts,
               "before any other session all of it counts");
        std::memcpy(stored, was.data(), setup::SIZE);
    }
    p.fns[at(rows, "race.setup.pit_lane")] = looks;
    int32_t list = 0;
    std::memcpy(&list, sim.data() + wanted, 4);
    expect(list == 9, "and the host's part list is back");
    takes = false;
    v->fuel = 31;
    expect(give(car_setup::dump(*v)).code == Code::refused, "one the game did not take is never ok");
    v->tyre_type = 1;
    expect(has(give(car_setup::dump(*v)).reason, "compound"), "a tyre set that is another compound here is refused");
    v->tyre_type = 2;
    v->tyre_id = 9;
    expect(give(car_setup::dump(*v)).code == Code::refused, "and one the car does not have");
    v->tyre_id = 3;
    v->parts[1] = 3.1f;
    expect(give(car_setup::dump(*v)).code == Code::refused, "degrees are refused");
    v->parts[1] = 0.5f;
    l.puppet(true);
    auto early = car_setup::parse(ask(true), &why);
    expect(early && early->submit, "a guest's confirm before a session leaves its game, also while it shows the host's");
    l.puppet(false);
    takes = true;
    v->submit = true;
    expect(give(car_setup::dump(*v)).ok(), "and the host's game takes a confirmed one before a session");
    v->submit = false;

    put(sim::SESSION_TYPE, uint8_t(2));
    expect(ask(false).empty(), "in a session only the confirm changes the car");
    expect(give(car_setup::dump(*v)).code == Code::refused, "a set-up for the start is late once it runs");
    v->submit = true;
    unsigned submits = 0;
    uint8_t *block = nullptr;
    p.fns[at(rows, "race.cmd.setup_submit")] = [&](uintptr_t, uintptr_t car, uintptr_t) {
        submits++;
        block = sim.data() + sim::DRIVER_COMMANDS + car * sim::COMMAND_STRIDE;
        block[car_setup::SUBMITTED] = 1;
        return uintptr_t(0);
    };

    // Another player's car: never the game's own confirm, whose records are the host's two cars'.
    const uintptr_t car_at = sim::CARS + 2 * sim::CAR_STRIDE;
    session[sim::TEAM_COUNT] = 2;
    const uintptr_t team = sim::TEAMS + sim::TEAM_STRIDE;
    auto time_of = [&](uintptr_t off, float x) { std::memcpy(session.data() + team + off, &x, 4); };
    time_of(car_setup::TEAM_FUEL_TIME, 110);
    time_of(car_setup::TEAM_TYRE_TIME, 20);
    for (unsigned i = 0; i < 5; i++)
        time_of(car_setup::TEAM_PART_TIMES + i * 4, 30.0f + static_cast<float>(i) * 10);
    auto fitted = [&](float fuel, uint8_t tyre, const std::array<float, 5> &parts) {
        put(car_at + car_setup::CAR_SETUP, fuel);
        put(car_at + car_setup::CAR_SETUP + setup::TYRE_ID, tyre);
        std::memcpy(sim.data() + car_at + car_setup::CAR_SETUP + setup::TOE, parts.data(), sizeof parts);
    };
    auto ready = [&] {
        float x = 0;
        std::memcpy(&x, sim.data() + car_at + car_setup::CAR_READY, 4);
        return x;
    };
    takes = true;
    fitted(v->fuel, v->tyre_id, v->parts);
    put(sim::SECOND, 100.0f);
    put(car_setup::STAGE_CLOCK, 1000.0f);
    checked.clear();
    for (uint8_t run : {0, 1, 2, 5, 8, 9}) {
        put(car_at + orders::CAR_PIT_RUN, run);
        expect(has(give(car_setup::dump(*v)).reason, "not in its garage"), "a car that is not in its garage is refused");
    }
    put(car_at + orders::CAR_PIT_RUN, orders::IN_GARAGE);
    uint8_t *orders_of = sim.data() + sim::DRIVER_COMMANDS + 2 * sim::COMMAND_STRIDE;
    orders_of[orders::RELEASE] = 1;
    expect(has(give(car_setup::dump(*v)).reason, "not in its garage"), "nor one that was just sent out");
    orders_of[orders::RELEASE] = 0;
    expect(checked.empty() && ready() == 0, "and a refused order changes nothing");

    v->fuel += 10;
    takes = false;
    expect(give(car_setup::dump(*v)).code == Code::refused && ready() == 0 && checked.empty(),
           "one the game did not take leaves the car's time as it was");
    takes = true;
    expect(give(car_setup::dump(*v)).ok() && ready() == 1110 && submits == 0 && !orders_of[car_setup::SUBMITTED],
           "in its garage the car gets it at once, with the time the fuel takes, past the game's own confirm");
    int32_t back = 0;
    std::memcpy(&back, sim.data() + wanted, 4);
    expect(checked == std::vector<unsigned>{2} && seen == 0 && back == 9,
           "the game looks for a pit lane start of this car, without the host's own parts still to be fitted");
    fitted(v->fuel, v->tyre_id, v->parts);
    expect(has(give(car_setup::dump(*v)).reason, "being fitted") && checked.size() == 1, "one at a time");
    put(sim::SECOND, 109.0f);
    expect(has(give(car_setup::dump(*v)).reason, "being fitted"), "until the crew is done");
    put(sim::SECOND, 110.0f);
    v->fuel += 10;
    v->parts[1] += 0.1f;
    v->parts[3] += 0.1f;
    expect(give(car_setup::dump(*v)).ok() && ready() == 1110 + 60, "the slowest change is the time it takes");
    fitted(v->fuel, v->tyre_id + 1, v->parts);
    put(sim::SECOND, 170.0f);
    expect(give(car_setup::dump(*v)).ok() && ready() == 1170 + 20, "a tyre set takes its own time");
    fitted(v->fuel, v->tyre_id, v->parts);
    // Paused, the clocks stand and the time starts with them.
    put(sim::SECOND, 190.0f);
    v->fuel += 5;
    expect(give(car_setup::dump(*v)).ok() && ready() == 1190 + 5, "an order in a pause waits from where the session stopped");
    put(sim::SECOND, 500.0f);
    time_of(car_setup::TEAM_FUEL_TIME, std::numeric_limits<float>::quiet_NaN());
    v->fuel += 5;
    const size_t before = checked.size();
    expect(has(give(car_setup::dump(*v)).reason, "time the car's crew needs") && checked.size() == before,
           "a time that makes no sense stops it before anything changes");
    time_of(car_setup::TEAM_FUEL_TIME, 110);
    {
        auto one = table();
        one.set_unavailable("race.control.session_setup", "race.setup.times");
        car_setup::Calls calls{at(rows, "race.cmd.setup_update"), at(rows, "race.cmd.setup_submit"),
                               at(rows, "race.setup.pit_lane"), one.status("race.control.session_setup").ok()};
        std::string note;
        auto refused = car_setup::apply(p, s, h, calls, 2, *v, &note);
        expect(refused && has(*refused, "this game version") && submits == 0,
               "a game version without the addresses refuses it, and never falls back to the confirm");
    }

    a = {};
    l.command(2, "setup_submit", "null", a.done());
    l.on_engine_tick();
    expect(a.status.code == Code::refused && submits == 0, "nor does the plain order confirm it");

    // The host's own car stays with the game's own confirm.
    put(sim::PLAYER_TEAM, uint8_t(1));
    fitted(v->fuel, v->tyre_id, v->parts);
    const float left = ready();
    expect(give(car_setup::dump(*v)).ok() && submits == 1 && block[car_setup::FUEL_ON] && block[car_setup::TYRE_ID] == 3 &&
               block[car_setup::PARTS_ON] && ready() == left && checked.size() == before,
           "the player's own car waits for its crew the game's way");
    auto read = car_setup::parse(ask(true), &why);
    expect(read && read->submit && read->fuel == v->fuel && read->parts == v->parts, "a confirm says what waits on the car");
    l.puppet(true);
    expect(ask(true).empty(), "a guest's confirm never leaves its game");
    expect(l.session_setup(true, 7).ok() && !ask(true).empty(), "unless the room says that the host's game can take it");
    l.closed(8);
    expect(!ask(true).empty(), "another connection's end changes nothing");
    l.closed(7);
    expect(ask(true).empty(), "it ends with the connection that said so");
    expect(l.session_setup(true, 7).ok() && l.session_setup(false, 7).ok() && ask(true).empty(), "or when it is taken back");

    // The guest's own game: its simulation never takes the confirmed set-up, so the host's answer ends the wait.
    const uintptr_t record = setup::block(0, 2) - car_setup::STORED;
    auto pend = [&](const car_setup::Values &x) {
        for (uintptr_t on : {car_setup::PARTS_ON, car_setup::TYRE_ON, car_setup::FUEL_ON, car_setup::SUBMITTED})
            orders_of[on] = 1;
        std::memcpy(orders_of + car_setup::PARTS, x.parts.data(), sizeof x.parts);
        orders_of[car_setup::TYRE_ID] = x.tyre_id;
        std::memcpy(orders_of + car_setup::FUEL, &x.fuel, 4);
        std::memset(weekend.data() + record + car_setup::PART_TIMES, 1, 20);
        std::memset(weekend.data() + record + car_setup::SHOWN, 0, 20);
        std::memset(weekend.data() + record + car_setup::LOOKED_AT_TYRE, 0, 4);
        weekend[record + car_setup::CHANGED] = 0;
    };
    auto answer = [&](const car_setup::Values &x, bool ok) {
        a = {};
        Status queued = l.setup_answer(2, ok, car_setup::dump(x), a.done());
        if (!queued.ok())
            return queued;
        l.on_engine_tick();
        return a.status;
    };
    auto waits = [&] {
        return orders_of[car_setup::PARTS_ON] || orders_of[car_setup::TYRE_ON] || orders_of[car_setup::FUEL_ON] ||
               orders_of[car_setup::SUBMITTED];
    };
    auto holds = [&](const car_setup::Values &x) {
        return !std::memcmp(stored + setup::TOE, x.parts.data(), sizeof x.parts) &&
               !std::memcmp(stored + setup::FUEL, &x.fuel, 4);
    };
    auto shows = [&](const car_setup::Values &x) {
        return !std::memcmp(weekend.data() + record + car_setup::SHOWN, x.parts.data(), sizeof x.parts);
    };
    auto first = *v;
    first.parts = {0.1f, 0.2f, 0.3f, 0.4f, 0.5f};
    pend(first);
    expect(answer(first, true).ok() && holds(first) && !waits(), "the car has it and nothing waits any more");
    float took = 1;
    int32_t looked = 0;
    std::memcpy(&took, weekend.data() + record + car_setup::PART_TIMES + 16, 4);
    std::memcpy(&looked, weekend.data() + record + car_setup::LOOKED_AT_TYRE, 4);
    expect(shows(first) && took == 0 && looked == -1 && weekend[record + car_setup::CHANGED],
           "and the screen starts again from there");
    auto second = first;
    second.parts[4] = 0.9f;
    pend(second);
    expect(answer(second, true).ok() && holds(second) && !waits(), "a second one in the same session as well");
    auto third = second;
    third.parts[0] = 0.7f;
    pend(third);
    expect(answer(third, false).ok() && holds(second) && shows(second) && !waits(),
           "a refused one leaves the set-up the car has");
    pend(third);
    expect(answer(second, true).ok() && holds(second) && orders_of[car_setup::PARTS_ON] && !orders_of[car_setup::TYRE_ON] &&
               !orders_of[car_setup::SUBMITTED] && shows(third),
           "a slider moved since the confirm stays, on the screen too");
    pend(third);
    takes = false;
    expect(answer(third, true).code == Code::refused && waits(), "one this game did not take is not called settled");
    takes = true;
    put(sim::PLAYER_TEAM, uint8_t(0));
    expect(has(answer(third, true).reason, "own player") && waits(), "another player's car is left alone");
    put(sim::PLAYER_TEAM, uint8_t(1));
    auto early_one = third;
    early_one.submit = false;
    expect(answer(early_one, true).ok() && waits() && holds(second), "nor does a choice from before the session count");
    l.puppet(false);
    expect(has(answer(third, true).reason, "does not show") && waits(), "a game with its own race fits it itself");
    pend(*v);
    expect(!ask(true).empty(), "the player's own game keeps its confirm");
    expect(has(give(car_setup::dump(*v)).reason, "being fitted"), "one at a time");
    block[car_setup::SUBMITTED] = 0;
    session[car_setup::STAGE] = car_setup::RACE;
    expect(has(give(car_setup::dump(*v)).reason, "during a race"), "no fuel or set-up change in a race");

    // What a frame says of the tyre sets of another player's car.
    {
        const auto before = sets;
        auto set_left = [&](unsigned set, std::array<float, 4> of) {
            std::memcpy(&sets[set * car_setup::TYRE_SET_SIZE + car_setup::TYRE_SET_LEFT], of.data(), sizeof of);
        };
        for (uint8_t i = 0; i < 4; i++) {
            sets[i * car_setup::TYRE_SET_SIZE] = i;
            set_left(i, {1, 1, 1, 1});
        }
        set_left(1, {0.9f, 0.62f, 0.8f, 0.7f});
        sets[2 * car_setup::TYRE_SET_SIZE + car_setup::TYRE_SET_AWAY] = 1;
        const std::map<uint8_t, Controller> who = {{0, Controller::player}, {2, Controller::remote}};
        auto sets_told = [&](uintptr_t handlers_at) { return frame_json(p, s, who, "no fields here", {}, handlers_at); };
        const std::string rows_told = "\"tyre_sets\":[[0,0,100,0],[1,0,62,0],[2,0,100,1],[3,2,100,0]]";
        const std::string frame = sets_told(h);
        expect(has(frame, rows_told), "every set with its compound, what is left of it and whether the car still has it");
        expect(frame.find("tyre_sets") == frame.rfind("tyre_sets"), "only for another player's car");
        expect(!has(sets_told(0), "tyre_sets"), "and not without the race handlers");
        set_left(1, {1, 0.997f, 1, 1});
        expect(has(sets_told(h), "[1,0,99,0]"), "a set that was driven is never told as new");
        set_left(1, {0.9f, 1.5f, 0.8f, 0.7f});
        expect(!has(sets_told(h), "tyre_sets"), "a value that is no wear takes them all out");
        set_left(1, {0.9f, 0.62f, 0.8f, 0.7f});
        sets[car_setup::TYRE_SET_SIZE] = 9;
        expect(!has(sets_told(h), "tyre_sets"), "and so does a set with another number than its place");
        sets = before;
    }

    // The game builds the session and asks for the set each car starts on.
    using orders::GAME_DECIDES, orders::PLAYER_DECIDES;
    std::vector<uint8_t> strategy(0x200, 0), list_of(4 * 8, 0), ai(4 * 0x200, 0);
    for (auto *bytes : {&strategy, &list_of, &ai})
        p.allow(bytes->data(), bytes->size());
    auto into = [](std::vector<uint8_t> &to, uintptr_t off, auto x) { std::memcpy(to.data() + off, &x, sizeof x); };
    put(orders::STRATEGY, reinterpret_cast<uintptr_t>(strategy.data()));
    into(strategy, orders::STRATEGISTS, reinterpret_cast<uintptr_t>(list_of.data()));
    into(session, sim::TEAMS, int64_t(7));
    into(session, sim::TEAMS + sim::TEAM_STRIDE, int64_t(32));
    into(session, sim::PLAYER_TEAM_ID, int64_t(7));
    put(sim::PLAYER_TEAM, uint8_t(0));
    for (unsigned i = 0; i < 4; i++) {
        put(sim::CARS + i * sim::CAR_STRIDE + sim::CAR_INDEX, uint8_t(i));
        into(list_of, i * 8, reinterpret_cast<uintptr_t>(ai.data()) + i * 0x200);
        into(ai, i * 0x200 + orders::AI_CAR, s + sim::CARS + i * sim::CAR_STRIDE);
    }
    auto decides = [&](unsigned i) -> uint8_t & { return ai[i * 0x200 + orders::AI_DECIDES]; };
    auto built = [&](unsigned i) {
        decides(i) = GAME_DECIDES;
        return l.on_start_tyre(static_cast<uint8_t>(i), 8);
    };
    v->submit = false;
    put(sim::SESSION_TYPE, uint8_t(0));
    expect(give(car_setup::dump(*v)).ok(), "a set for the start of the race");
    expect(built(2) == 8 && decides(2) == GAME_DECIDES, "with no player on the car the game picks its set");
    expect(!l.keeps_setup(2), "and its set-up for a practice");
    expect(l.set_controllers("{\"teams\": {\"7\": \"player\", \"32\": \"remote\"}}", &said, 4).ok(), "a room gives its map");
    expect(built(2) == 3 && decides(2) == PLAYER_DECIDES, "another player's car starts on the set that player chose");
    expect(built(3) == 8 && decides(3) == GAME_DECIDES, "one without an order starts on the game's");
    expect(built(0) == 8 && decides(0) == GAME_DECIDES, "and so does every other car");
    expect(built(2) == 3, "a session that is built again gives it again");
    p.thread++;
    expect(built(2) == 8 && decides(2) == GAME_DECIDES, "off the game thread the game picks every set");
    p.thread--;
    expect(built(2) == 3, "and on it the order still counts");
    v->start_tyre = false;
    expect(has(car_setup::dump(*v), "\"start_tyre\":false") && give(car_setup::dump(*v)).ok(),
           "a set-up can leave the start set out");
    expect(built(2) == 8 && decides(2) == GAME_DECIDES, "then the game picks it, also over an earlier order");
    v->start_tyre = true;
    expect(!has(car_setup::dump(*v), "start_tyre") && give(car_setup::dump(*v)).ok() && built(2) == 3,
           "the next one gives it back");

    // The game has its AI set up every car but its own player's as a practice starts.
    expect(l.keeps_setup(2) && l.keeps_setup(3), "another player's cars keep their set-ups, ordered or not");
    expect(!l.keeps_setup(0) && !l.keeps_setup(9), "every other car is left to the game");
    expect(l.practice_setups(false, 6).ok() && !l.keeps_setup(2), "a room can leave them to the game's AI too");
    l.closed(5);
    expect(!l.keeps_setup(2), "another connection's end changes nothing");
    l.closed(6);
    expect(l.keeps_setup(2), "it ends with the connection that said so");
    p.thread++;
    expect(!l.keeps_setup(2), "off the game thread the game does what it does alone");
    p.thread--;
    l.puppet(true);
    expect(!l.keeps_setup(2), "and so does a game that shows another's race");
    l.puppet(false);
    l.on_engine_tick();

    // The game builds a race with its own fuel in every car's stored set-up, and starts each car with what that holds.
    {
        uintptr_t manager = ue_world.obj(0x2eb00, ue_world.cls("RaceWeekendManager"), "RaceWeekendManager_0");
        uintptr_t stages = ue_world.obj(0x40, 0, "stages"), stage = ue_world.obj(0x40, 0, "stage");
        ue_world.put(ue_world.race_mode + state::SIM_MODE_WEEKEND, manager);
        ue_world.put(manager + state::WEEKEND_STAGES + state::STAGES_ARRAY, stages);
        ue_world.put(manager + state::WEEKEND_STAGES + state::STAGES_CURRENT, int32_t{0});
        ue_world.put(stages, stage);
        ue_world.allow_all(p);
        auto weekend_stage = [&](uint8_t value) { ue_world.put(stage + state::STAGE_VALUE, value); };
        std::vector<uint8_t> entries(4 * grid::ENTRY_STRIDE, 0);
        p.allow(entries.data(), entries.size());
        put(grid::ENTRIES, addr(entries));
        auto start = [&](unsigned i, float games) {
            uint8_t *entry = entries.data() + i * grid::ENTRY_STRIDE;
            const auto number = static_cast<int32_t>(i);
            std::memcpy(entry + grid::ENTRY_CAR, &number, 4);
            std::memcpy(entry + grid::ENTRY_FUEL, &games, 4);
            built(i);
            float kg = 0;
            std::memcpy(&kg, entry + grid::ENTRY_FUEL, 4);
            return kg;
        };
        auto order = [&](float kg) {
            put(sim::SESSION_TYPE, uint8_t(0));
            v->fuel = kg;
            expect(give(car_setup::dump(*v)).ok(), "a set-up before the session");
        };
        auto said_of = [&](const std::string &line) {
            return std::any_of(logged.begin(), logged.end(), [&](const std::string &x) { return has(x, line); });
        };
        weekend_stage(9);
        session[car_setup::STAGE] = car_setup::RACE;
        order(101.5f);
        std::memcpy(stored + setup::FUEL, std::array{98.0f}.data(), 4);
        expect(start(2, 98) == 98 && said_of("race.control.start_fuel: car 2, ordered 101.50 kg, stored 98.00 kg, the "
                                             "game's 98.00 kg, off, nothing written"),
               "unless switched on, nothing is written and the line says so");
        l.write_start_fuel(true);
        expect(start(2, 98) == 101.5f, "another player's car starts with the fuel that player chose");
        expect(said_of("race.control.start_fuel: car 2, ordered 101.50 kg, stored 98.00 kg, the game's 98.00 kg, written "
                       "101.50 kg"),
               "and says so");
        expect(start(2, 98) == 101.5f, "a restarted race gives it again");
        expect(start(2, 101.46f) == 101.46f, "one as good as the order stays");
        expect(start(3, 97) == 97 && said_of("car 3, ordered none"), "a car without an order starts with the game's");
        expect(start(0, 96) == 96, "and so does the host's own");
        session[car_setup::STAGE] = car_setup::SPRINT;
        expect(start(2, 98) == 101.5f, "a sprint the same way");
        session[car_setup::STAGE] = 3;
        expect(start(2, 98) == 98, "another session is left alone");
        session[car_setup::STAGE] = car_setup::RACE;
        p.thread++;
        expect(start(2, 98) == 98, "off the game thread too");
        p.thread--;
        l.puppet(true);
        expect(start(2, 98) == 98, "and on a game that shows another's race");
        l.puppet(false);

        {
            const uintptr_t at = sim::CARS + 2 * sim::CAR_STRIDE;
            put(at + orders::CAR_PIT_RUN, orders::IN_GARAGE);
            put(at + car_setup::CAR_READY, 0.0f);
            sim.data()[sim::DRIVER_COMMANDS + 2 * sim::COMMAND_STRIDE + orders::RELEASE] = 0;
            session[car_setup::STAGE] = 3;
            put(sim::SESSION_TYPE, uint8_t(2));
            v->submit = true;
            v->fuel = 40;
            expect(give(car_setup::dump(*v)).ok(), "a set-up in a running session");
            v->submit = false;
            put(sim::SESSION_TYPE, uint8_t(0));
            session[car_setup::STAGE] = car_setup::RACE;
            expect(start(2, 98) == 101.5f, "leaves the race's start fuel as it was ordered");
        }

        // Where the fuel of each player's car came from is in the log, the host's own cars too, in kg and in laps.
        {
            std::vector<uint8_t> asset(0x800, 0), burn(0x80, 0);
            p.allow(asset.data(), asset.size());
            p.allow(burn.data(), burn.size());
            into(asset, laps::ASSET_FUEL, addr(burn));
            into(burn, laps::FUEL_HEAVY, 1.1f);
            into(burn, laps::FUEL_WEIGHT, 1.4f);
            session[laps::RACE_LAPS] = session[laps::SCREEN_LAPS] = 50;
            for (unsigned i = 0; i < 4; i++) {
                put(sim::CARS + i * sim::CAR_STRIDE + laps::CAR_DATA_ASSET, addr(asset));
                put(sim::CARS + i * sim::CAR_STRIDE + laps::CAR_FUEL, 2.0f);
            }
            const auto need = laps::need(p, s, 2);
            expect(need && need->laps == 50 && std::abs(need->kg - 104.7624) < 0.001 &&
                       std::abs(need->lap * 50 - need->kg) < 1e-9,
                   "the fuel for a race counts what the fuel itself weighs, as the game's own does");
            into(burn, laps::FUEL_HEAVY, 1.0f);
            auto look = [&](int64_t ms = 600) {
                check::pass_time(ms);
                l.on_engine_tick();
            };
            auto holds = [&](float kg) { std::memcpy(stored + setup::FUEL, &kg, 4); };
            holds(98);
            look();
            logged.clear();
            look();
            expect(!said_of("race.fuel"), "nothing is said while the fuel stays");
            holds(96.5f);
            look();
            expect(said_of("race.fuel: car 2's set-up holds 96.50 kg = 48.25 of 50 laps at 2.0000 kg, before 98.00 kg = 49.00 of "
                           "50 laps at 2.0000 kg (weekend stage 9, session "),
                   "a stored fuel that changes is logged with what it was and where the weekend is");
            session[laps::RACE_LAPS] = 40;
            look();
            expect(said_of("car 2's set-up holds 96.50 kg = 48.25 of 40 laps at 2.0000 kg, its screen counts 50, before "),
                   "and so are the same kg that come to be other laps");
            session[laps::RACE_LAPS] = 50;
            look();
            l.fuel_asked(0, 88.5, 44.25);
            l.fuel_asked(40, 1, std::nullopt);
            look();
            expect(
                said_of("race.fuel: car 0, the page asks for 88.50 kg = 44.25 of 50 laps at 2.0000 kg, the page's 44.25 laps") &&
                    !said_of("car 40"),
                "what the page's player sets is logged");
            expect(start(0, 96) == 96 &&
                       said_of("race.fuel: car 0 starts with 96.00 kg = 48.00 of 50 laps at 2.0000 kg, its "
                               "set-up holds ") &&
                       said_of(", the page asked for 88.50 kg = "),
                   "the start says what the host's own car gets next to what was asked for");
            holds(0);
            start(2, 110);
            expect(said_of("its set-up holds 0.00 kg, which the game makes 110 kg, the page asked for none"),
                   "a stored 0 is named");
            holds(98);
            put(sim::CARS + car_setup::CAR_FUEL_KG, 95.5f);
            put(sim::CARS + laps::CAR_SPARE, -4.5f);
            put(sim::SESSION_TYPE, uint8_t(2));
            look();
            expect(said_of("race.fuel: car 0 has 95.50 kg = 47.75 of 50 laps at 2.0000 kg in it, to spare none told"),
                   "the session's start says what each car drives with");
            logged.clear();
            look();
            expect(!said_of("race.fuel"), "once");
            put(sim::CARS + laps::CAR_SPARE_ON, uint8_t(1));
            look(31000);
            expect(said_of("in it, to spare -4.50 kg"), "and again a while later, with what the pages show to spare");
            logged.clear();
            look(31000);
            expect(!said_of("race.fuel"), "then no more");
            put(sim::SESSION_TYPE, uint8_t(0));
            look();
            logged.clear();
            weekend_stage(5);
            holds(12);
            look();
            expect(!said_of("race.fuel"), "a qualifying is left out");
            weekend_stage(9);
            for (unsigned i = 0; i < 4; i++)
                put(sim::CARS + i * sim::CAR_STRIDE + laps::CAR_DATA_ASSET, uintptr_t(0));
        }

        order(150);
        expect(start(2, 98) == 98, "more than a car can start with is not written, nor the order before it");

        weekend_stage(5);
        order(40);
        weekend_stage(9);
        expect(start(2, 98) == 98, "a qualifying's fuel never reaches the race");

        order(101.5f);
        weekend_stage(1);
        check::pass_time(600);
        l.on_engine_tick();
        weekend_stage(9);
        expect(start(2, 98) == 98, "nor does a race's reach the next weekend's");
        put(grid::ENTRIES, uintptr_t(0));
        ue_world.put(ue_world.race_mode + state::SIM_MODE_WEEKEND, uintptr_t(0));
    }

    // The sim's step takes a car sent out through its order block (rva 0x2272a2e) and notes it on the pit card: the first
    // car's for controller 1, the second's for any other. Cars 0 and 1 are the host's.
    constexpr uintptr_t STAGE = 0x288;
    std::array<bool, 2> enough{};
    std::array<int, 2> runs{};
    const auto note = [&](unsigned car, uint8_t controller) {
        if (!l.shows_release(static_cast<uint8_t>(car)))
            return;
        enough[controller == 1 ? 0 : 1] = false;
        runs[controller == 1 ? 0 : 1]++;
    };
    const auto send_out = [&](unsigned car, uint8_t controller) {
        const uintptr_t block = orders::block(s, car);
        expect(!orders::pit_release(p, s, car), "the car is sent out");
        uint8_t stage = 0;
        p.get(s + STAGE, &stage);
        p.put(block + orders::RELEASE, uint8_t(0));
        p.put(block + orders::RELEASED, uint8_t(0));
        if (stage != 6 && stage != 7 && stage < 0xb)
            note(car, controller);
    };
    const auto fresh = [&] {
        enough = {true, true};
        runs = {};
    };
    const std::pair<uint8_t, const char *> stages[] = {
        {0, "practice 1"},          {1, "practice 2"},          {2, "practice 3"},          {3, "Q1"}, {4, "Q2"}, {5, "Q3"},
        {8, "sprint qualifying 1"}, {9, "sprint qualifying 2"}, {10, "sprint qualifying 3"}};
    const auto told_out = [&] {
        return std::count_if(logged.begin(), logged.end(),
                             [](const std::string &x) { return has(x, "race.control.release_cards: car"); });
    };
    for (const auto &[stage, name] : stages) {
        const std::string in = std::string(" in ") + name;
        put(STAGE, stage);
        fresh();
        const auto before = told_out();
        for (int run = 0; run < 2; run++) {
            send_out(2, 3);
            send_out(3, 4);
        }
        expect(enough[0] && enough[1] && !runs[0] && !runs[1],
               "another player's cars sent out leave the host's cards alone" + in);
        expect(told_out() == before + 4, "and the log names each" + in);
        send_out(2, 1);
        send_out(3, 2);
        expect(enough[0] && enough[1] && !runs[0] && !runs[1], "also with a player's controller" + in);
        const auto own = told_out();
        send_out(1, 2);
        expect(enough[0] && !enough[1] && !runs[0] && runs[1] == 1, "the host's second car asks for a set-up after a run" + in);
        fresh();
        send_out(0, 1);
        expect(!enough[0] && enough[1] && runs[0] == 1 && !runs[1], "and his first" + in);
        send_out(2, 3);
        expect(!enough[0] && enough[1], "another player's car does not give it back either" + in);
        expect(told_out() == own + 1, "the host's own cars go out without a word" + in);
    }
    put(STAGE, uint8_t(0));
    p.thread++;
    expect(!l.shows_release(2) && l.shows_release(1), "the sim's step may run on another thread");
    p.thread--;
    expect(l.shows_release(sim::MAX_CARS) && l.shows_release(255), "a car that is none is left to the game");
    // One byte of the sim that does not read, with the race itself still found.
    const auto mem = p.mem;
    const auto unread = [&](uintptr_t off) {
        p.mem = mem;
        std::erase_if(p.mem, [&](const auto &m) { return m.first == s; });
        p.mem.emplace_back(s, off);
        p.mem.emplace_back(s + off + 1, sim::OBJECT_SIZE - off - 1);
        return l.sim() == s && !p.mapped(s + off, 1) && p.mapped(s + off - 1, 1) && p.mapped(s + off + 1, 1);
    };
    expect(unread(sim::CARS + 2 * sim::CAR_STRIDE + sim::CAR_TEAM), "a car's team does not read, the race does");
    expect(l.shows_release(2), "and so is one whose team does not read");
    expect(!l.shows_release(3) && l.shows_release(0), "the other cars still go by their teams");
    expect(unread(sim::PLAYER_TEAM), "the player's own team does not read, the race does");
    expect(l.shows_release(2) && l.shows_release(3) && l.shows_release(0),
           "and so is every car while the own team does not read");
    p.mem = mem;
    expect(!l.shows_release(2), "until it reads again");

    stored[setup::TYRE_ID] = 1;
    expect(built(2) == 8 && decides(2) == GAME_DECIDES, "a set the car no longer has in its set-up is not used");
    stored[setup::TYRE_ID] = 3;
    l.puppet(true);
    expect(built(2) == 8 && decides(2) == GAME_DECIDES, "a game that shows another's race leaves its own cars alone");
    l.puppet(false);
    put(sim::SESSION_TYPE, uint8_t(2));
    l.on_sim_step(s);
    expect(built(2) == 8 && decides(2) == GAME_DECIDES, "an order counts for the one session it was given for");
    // The end of the puppet is still in the queue, and the next test would run it without this Live.
    l.on_engine_tick();
}

static void drivers()
{
    using namespace f1m;
    using orders::GAME_DECIDES, orders::PLAYER_DECIDES;
    Fake p;
    std::vector<uint8_t> sim(sim::OBJECT_SIZE, 0), session(0x5d610, 0), strategy(0x200, 0), list(4 * 8, 0), ai(4 * 0x200, 0);
    for (auto *v : {&sim, &session, &strategy, &list, &ai})
        p.allow(v->data(), v->size());
    auto s = reinterpret_cast<uintptr_t>(sim.data());
    auto put = [](std::vector<uint8_t> &v, uintptr_t off, auto x) { std::memcpy(v.data() + off, &x, sizeof x); };
    put(sim, sim::SESSION, reinterpret_cast<uintptr_t>(session.data()));
    put(sim, orders::STRATEGY, reinterpret_cast<uintptr_t>(strategy.data()));
    put(strategy, orders::STRATEGISTS, reinterpret_cast<uintptr_t>(list.data()));
    session[sim::COUNT] = 4;
    session[sim::TEAM_COUNT] = 2;
    auto team_of_slot = [&](unsigned slot, int64_t id) { put(session, sim::TEAMS + slot * sim::TEAM_STRIDE, id); };
    // The host runs team 7 in the first slot, the guest the created team in the second.
    team_of_slot(0, 7);
    team_of_slot(1, 32);
    put(session, sim::PLAYER_TEAM_ID, int64_t(7));
    auto car = [&](unsigned i, uintptr_t off) -> uint8_t & { return sim[sim::CARS + i * sim::CAR_STRIDE + off]; };
    for (unsigned i = 0; i < 4; i++) {
        car(i, sim::CAR_INDEX) = uint8_t(i);
        car(i, sim::CAR_TEAM) = uint8_t(i >> 1);
        put(list, i * 8, reinterpret_cast<uintptr_t>(ai.data()) + i * 0x200);
        put(ai, i * 0x200 + orders::AI_CAR, s + sim::CARS + i * sim::CAR_STRIDE);
        ai[i * 0x200 + orders::AI_DECIDES] = GAME_DECIDES;
    }
    auto decides = [&](unsigned i) -> uint8_t & { return ai[i * 0x200 + orders::AI_DECIDES]; };
    orders::Drivers d;
    std::map<int64_t, Controller> who = {{7, Controller::player}, {32, Controller::remote}};
    expect(car_teams(p, s) == std::vector<int64_t>{7, 7, 32, 32}, "the session says which career team each car is of");
    auto untouched = [&](const char *what) {
        expect(car_teams(p, s).empty() && d.keep(p, s, who) == 0 && decides(2) == GAME_DECIDES && decides(3) == GAME_DECIDES,
               what);
    };
    put(session, sim::PLAYER_TEAM_ID, int64_t(5));
    untouched("no car changes while the player's own slot names another team");
    put(session, sim::PLAYER_TEAM_ID, int64_t(7));
    team_of_slot(1, 7);
    untouched("nor while one team stands twice in the table");
    team_of_slot(1, 0);
    untouched("nor while a team has no id yet");
    team_of_slot(1, 32);
    car(3, sim::CAR_INDEX) = 2;
    untouched("nor while a car has another car's number");
    car(3, sim::CAR_INDEX) = 3;
    expect(d.keep(p, s, who) == 2 && decides(2) == PLAYER_DECIDES && decides(3) == PLAYER_DECIDES && decides(0) == GAME_DECIDES &&
               decides(1) == GAME_DECIDES && d.keep(p, s, who) == 0,
           "before the first step the guest's cars are the guest's, and no other car changes");
    decides(2) = GAME_DECIDES;
    d.keep(p, s, who);
    expect(decides(2) == PLAYER_DECIDES, "one the game takes back is given back");
    who[32] = Controller::ai;
    d.keep(p, s, who);
    expect(decides(2) == GAME_DECIDES && decides(3) == GAME_DECIDES, "a player who drops out leaves the cars to the game");
    who[32] = Controller::remote;
    d.keep(p, s, who);
    d.keep(p, s, {});
    expect(decides(2) == GAME_DECIDES && decides(3) == GAME_DECIDES, "so does one the room no longer has");
    d.keep(p, s, who);
    expect(decides(2) == PLAYER_DECIDES && decides(3) == PLAYER_DECIDES, "and has them again when back");
    team_of_slot(0, 32);
    team_of_slot(1, 7);
    sim[sim::PLAYER_TEAM] = 1;
    decides(0) = decides(1) = GAME_DECIDES;
    d.keep(p, s, who);
    expect(car_teams(p, s) == std::vector<int64_t>{32, 32, 7, 7} && decides(0) == PLAYER_DECIDES && decides(1) == PLAYER_DECIDES,
           "a grid in another order moves the guest's cars with its team");
    team_of_slot(0, 7);
    team_of_slot(1, 32);
    sim[sim::PLAYER_TEAM] = 0;
    put(ai, 2 * 0x200 + orders::AI_CAR, s);
    decides(2) = GAME_DECIDES;
    expect(d.keep(p, s, who) == 0, "a strategist of another car is left alone");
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
    std::map<std::string, RowResult> rows = all_rows();
    w.race(p, rows);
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

    w.show(s);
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

// A sim object with the recording's arrays, as the game's commit leaves them.
struct SimImage {
    static constexpr unsigned FRAMES = 3000;
    // 100 on the main lap, then the pit lane.
    static constexpr int32_t SEGMENTS = 120, LAP_SEGMENTS = 100;
    unsigned cars;
    // How hard it rains in the seconds commit() makes.
    float rain = 0;
    // The compound each car has on in those; none is 0.
    std::vector<uint8_t> tyres;
    std::vector<uint8_t> sim, session, task, poses, safety, track, segments;
    f1m::recording::Recorder recorder;
    std::vector<std::vector<uint8_t>> actors, records;
    Fake &p;

    SimImage(Fake &fake, unsigned n, int32_t capacity = 64)
        : cars(n), sim(fake.layout.size, 0), session(0x5d620, 0), task(0x40, 0), poses(FRAMES * f1m::recording::FRAME_STRIDE, 0),
          safety(FRAMES * f1m::recording::POSE_STRIDE, 0), track(0x700, 0), segments(SEGMENTS * 0x98, 0), p(fake)
    {
        using namespace f1m;
        using namespace f1m::recording;
        for (auto *v : {&sim, &session, &task, &poses, &safety, &track, &segments})
            p.allow(v->data(), v->size());
        put(sim::SESSION, address(session));
        session[sim::COUNT] = static_cast<uint8_t>(n);
        session[SESSION_TRACK_ID] = 12;
        put(TRACK, address(track));
        put_track(TRACK_SEGMENTS, address(segments));
        put_track(TRACK_SEGMENT_COUNT, SEGMENTS);
        put_track(TRACK_LAP_SEGMENTS, LAP_SEGMENTS);
        put_track(TRACK_PIT_FROM, int32_t(5));
        put_track(TRACK_PIT_TO, SEGMENTS - 2);
        put(TASK, address(task));
        put(POSES, address(poses));
        put(POSE_COUNT, int32_t(FRAMES));
        put(SAFETY_POSES, address(safety));
        put(ROW_MAX, int32_t(7328));
        put(TIMELINE_MAX, int32_t(7328));
        put(WEATHER_MAX, int32_t(7328));
        put(WEATHER_NUM, int32_t(1));
        put(RECORD_ARRAYS, int32_t(SLOTS));
        put(TYRE_ROW_NUM, int32_t(n));
        put(ORDER_NUM, int32_t(n));
        records.resize(n);
        actors.resize(n);
        for (unsigned i = 0; i < n; i++) {
            records[i].assign(static_cast<size_t>(capacity) * RECORD_SIZE, 0);
            p.allow(records[i].data(), records[i].size());
            put(RECORDS + i * 0x10, address(records[i]));
            put(RECORDS + i * 0x10 + 0xc, capacity);
            actors[i].assign(cardata::CAR_DATA + cardata::SIZE, 0);
            actors[i][cardata::ACTOR_SIM_ID] = static_cast<uint8_t>(i);
            p.allow(actors[i].data(), actors[i].size());
            put(cardata::CAR_ACTORS + i * 8, address(actors[i]));
            put(sim::CARS + i * sim::CAR_STRIDE + sim::CAR_INDEX, uint8_t(i));
            put(ORDER + i, uint8_t(i));
            put(ORDER_CARS + i * 8, car_block(at(), i));
            put(sim::CARS + i * sim::CAR_STRIDE + CAR_PLACE, static_cast<uint8_t>(i));
        }
        recorder.set_rate_at(p.layout.rate);
        // Where the other build has its rate this one has something else.
        put(p.layout.rate == STEAM.rate ? EPIC.rate : STEAM.rate, 1e9f);
    }
    static uintptr_t address(std::vector<uint8_t> &v) { return reinterpret_cast<uintptr_t>(v.data()); }
    uintptr_t at() { return address(sim); }
    template <class T> void put(uintptr_t off, T v) { std::memcpy(sim.data() + off, &v, sizeof v); }
    template <class T> void put_track(uintptr_t off, T v) { std::memcpy(track.data() + off, &v, sizeof v); }
    template <class T> T get(uintptr_t off) const
    {
        T v;
        std::memcpy(&v, sim.data() + off, sizeof v);
        return v;
    }
    template <class T> T car(unsigned i, uintptr_t off) const { return get<T>(f1m::sim::CARS + i * f1m::sim::CAR_STRIDE + off); }
    uint8_t *pose(unsigned frame, unsigned car)
    {
        return poses.data() + (frame % FRAMES) * f1m::recording::FRAME_STRIDE + car * f1m::recording::POSE_STRIDE;
    }
    template <class T> T pose_field(unsigned frame, unsigned car, uintptr_t off)
    {
        T v;
        std::memcpy(&v, pose(frame, car) + off, sizeof v);
        return v;
    }
    float x(unsigned frame, unsigned car) { return pose_field<float>(frame, car, f1m::recording::POSE_POSITION); }
    const uint8_t *record_of(unsigned frame, unsigned car)
    {
        return records[car].data() + pose_field<uint16_t>(frame, car, f1m::recording::POSE_RECORD) * f1m::recording::RECORD_SIZE;
    }
    int32_t record_count(unsigned car) const { return get<int32_t>(f1m::recording::RECORDS + car * 0x10 + 8); }

    // The pit state (EPitStopState) of a car from the next second on, where it is not on the road.
    static constexpr uintptr_t RECORD_PIT = 0x31;
    std::map<unsigned, uint8_t> pits;
    // What the race screen's panel shows of a car (rva 0x21f2d70): nothing while the clock is behind the furthest it was.
    uint8_t panel_pit(unsigned car)
    {
        using namespace f1m::recording;
        const float clock = get<float>(CLOCK);
        return clock < get<float>(CLOCK_MAX) ? 0 : record_of(static_cast<unsigned>(clock * float(FPS)), car)[RECORD_PIT] & 0xf;
    }

    // The game's commit of second n: car i at `base` + 1000 * i cm, 10 cm a frame; the last car leads.
    void commit(unsigned n, float base, uint8_t mark, float distance = 1000)
    {
        using namespace f1m;
        using namespace f1m::recording;
        for (unsigned i = 0; i < cars; i++) {
            int32_t num = record_count(i);
            if ((static_cast<size_t>(num) + 1) * RECORD_SIZE > records[i].size()) {
                expect(false, "the test's race has room for its seconds");
                std::exit(1);
            }
            uint8_t *r = records[i].data() + static_cast<size_t>(num) * RECORD_SIZE;
            std::memset(r, 0, RECORD_SIZE);
            float time = 81.5f;
            std::memcpy(r, &time, 4);
            r[RECORD_LAP] = 7;
            const uint8_t tyre = tyres.empty() ? 0 : tyres[i];
            r[RECORD_PLACE] = static_cast<uint8_t>((cars - 1 - i) | unsigned(tyre) << 5);
            r[RECORD_COMPOUND] = 0xff;
            r[RECORD_TYRE_ROW] = static_cast<uint8_t>(i);
            r[0x30] = mark;
            const auto pit = pits.find(i);
            r[RECORD_PIT] = pit == pits.end() ? 0 : pit->second;
            put(RECORDS + i * 0x10 + 8, num + 1);
            for (unsigned f = 0; f < FPS; f++) {
                uint8_t *q = pose((n - 1) * FPS + f, i);
                float at[7] = {0, 0, 0, 1, base + 1000.0f * float(i) + 10.0f * float((n - 1) * FPS + f), 5, 6};
                std::memcpy(q, at, sizeof at);
                uint16_t index = static_cast<uint16_t>(num), rpm = 9000;
                uint32_t bits = 250u << 4 | 3;
                std::memcpy(q + POSE_RECORD, &index, 2);
                std::memcpy(q + POSE_RPM, &rpm, 2);
                std::memcpy(q + POSE_BITS, &bits, 4);
            }
            uint8_t row[ROW_STRIDE] = {mark};
            row[ROW_SEGMENT] = static_cast<uint8_t>(i);
            float fuel = 50.5f;
            std::memcpy(row + 0x1c, &fuel, 4);
            std::memcpy(sim.data() + ROWS + n * ROW_SECOND + i * ROW_STRIDE, row, sizeof row);
            sim[TYRE_ROWS + i * TYRE_ROW_SIZE] = mark;
            uintptr_t c = sim::CARS + i * sim::CAR_STRIDE;
            put(c + CAR_LAP, int32_t(7));
            put(c + CAR_RACE_TIME, float(n) + 0.5f);
            put(c + CAR_LAP_DISTANCE, distance);
            put(c + CAR_TYRE_TYPE, tyre);
            put(c + CAR_RUN, uint8_t(i == 0 ? 2 : 1));
            put(c + CAR_RUN + 1, uint8_t(i == 0 ? 6 : 0));
            if (pit != pits.end())
                put(c + CAR_RUN, pit->second);
        }
        for (unsigned f = (n - 1) * FPS; f < n * FPS; f++) {
            int32_t footer[2] = {int32_t(cars), int32_t(SLOTS)};
            std::memcpy(pose(f, SLOTS), footer, sizeof footer);
        }
        sim[TIMELINE + n * TIMELINE_STRIDE] = mark;
        put(ROW_NUM, int32_t(n + 1));
        put(TIMELINE_NUM, int32_t(n + 1));
        put(WEATHER + n * WEATHER_STRIDE, rain);
        put(WEATHER + n * WEATHER_STRIDE + 0x10, 23.5f);
        put(WEATHER + n * WEATHER_STRIDE + 0x18, float(n));
        put(WEATHER + n * WEATHER_STRIDE + WEATHER_STATE, uint8_t(rain > 0 ? 0x10 : 1));
        put(WEATHER + n * WEATHER_STRIDE + 0x24, rain * 2);
        put(WEATHER_NUM, int32_t(n + 1));
        put(PUBLISHED, float(n));
        put(NEXT, float(n));
        put(CLOCK, float(n) - 1);
        put(CLOCK_MAX, float(n) - 1);
        recorder.see(p, at());
    }
    // The game's reset of the same sim object for the next session.
    void reset()
    {
        using namespace f1m::recording;
        for (uintptr_t off : {PUBLISHED, NEXT, CLOCK, CLOCK_MAX, ROW_NUM, TIMELINE_NUM})
            put(off, int32_t(0));
        put(WEATHER_NUM, int32_t(1));
        for (unsigned i = 0; i < cars; i++)
            put(RECORDS + i * 0x10 + 8, int32_t(0));
    }
};

static std::string recorded_frame(SimImage &host, std::optional<int64_t> stage = 9, const std::string &build = "1.11.0")
{
    return f1m::frame_json(host.p, host.at(), {}, {}, host.recorder.frame(host.p, host.at(), stage, build));
}

static void recording_wire()
{
    using namespace f1m;
    using namespace f1m::recording;
    for (unsigned cars : {20u, 22u}) {
        Fake p;
        SimImage host(p, cars);
        host.commit(1, 0, 0x11);
        host.commit(2, 0, 0x22);
        expect(layout_problem(p, host.at()).empty() && published(p, host.at()) == 2, "the fake sim is laid out as the game's");
        auto s = capture(p, host.at(), 2);
        expect(s && s->cars.size() == cars && !s->safety.empty(), "a finished second is captured");
        std::string wire = encode(*s), why;
        size_t want = 7 + s->frames.size() + TIMELINE_STRIDE + cars * (14 + ROW_STRIDE + 1 + RECORD_SIZE) +
                      s->frames.size() * (cars + 1) * 27 + cars * (1 + TYRE_ROW_SIZE);
        expect(wire.size() == want, "the wire form is the size its layout gives");
        std::printf("a second of %u cars with one record each: %zu bytes, %zu in base64\n", cars, wire.size(),
                    (wire.size() + 2) / 3 * 4);
        auto back = decode(wire, cars, &why);
        expect(back && encode(*back) == wire, "a second survives the wire");
        expect(!decode(wire, cars - 1, &why), "a second for another car count is refused");
        for (size_t n = 0; n < wire.size(); n++)
            if (decode(std::string_view(wire).substr(0, n), cars, &why)) {
                expect(false, "a cut second is refused");
                break;
            }
        expect(!decode(wire + "x", cars, &why), "a second with more after it is refused");
        auto refused = [&](const char *what, auto change) {
            Second bad = *s;
            change(bad);
            expect(!decode(encode(bad), cars, &why), what);
        };
        const float nan = std::numeric_limits<float>::quiet_NaN(), inf = std::numeric_limits<float>::infinity();
        refused("second 0 is refused", [](Second &b) { b.number = 0; });
        refused("a second past the recording's end is refused", [](Second &b) { b.number = MAX_SECOND + 1; });
        refused("frames out of order are refused", [](Second &b) { std::swap(b.frames[1], b.frames[2]); });
        refused("a frame past the second is refused", [](Second &b) { b.frames.back() = FPS; });
        refused("a pose that names no record is refused", [](Second &b) { b.poses[1][1].record = 1; });
        refused("a position that is not a number is refused", [&](Second &b) { b.poses[0][0].position[1] = nan; });
        refused("a safety car position that is not finite is refused", [&](Second &b) { b.safety[0].position[1] = inf; });
        refused("a row float that is not finite is refused", [&](Second &b) { std::memcpy(&b.cars[0].row[0x2c], &nan, 4); });
        refused("a record float that is not finite is refused",
                [&](Second &b) { std::memcpy(&b.cars[0].records[0][0x10], &inf, 4); });
        const float far = 1e30f;
        refused("a distance into a segment the reader would loop over for ever is refused",
                [&](Second &b) { std::memcpy(&b.cars[0].row[ROW_SEGMENT_DISTANCE], &far, 4); });
        refused("a row distance no lap has is refused", [&](Second &b) { std::memcpy(&b.cars[0].row[0x2c], &far, 4); });
        refused("the record float the reader takes at +0xc is checked",
                [&](Second &b) { std::memcpy(&b.cars[0].records[0][0xc], &nan, 4); });
        for (size_t off : {0x8, 0xc, 0x10})
            refused("a timeline float that is not finite is refused", [&](Second &b) { std::memcpy(&b.timeline[off], &inf, 4); });
        refused("a tyre type the game has no row for is refused",
                [](Second &b) { b.cars[0].records[0][RECORD_PLACE] = 5 << 5 | 1; });
        refused("a run state the game does not have is refused", [](Second &b) { b.cars[0].run = {0xc, 0}; });
        auto lane = read_track(p, host.at());
        expect(lane && lane->id == 12 && misfit(*s, *lane).empty(), "a second fits the track it was driven on");
        for (int segment : {SimImage::SEGMENTS, 255, SimImage::SEGMENTS - 1 + 0}) {
            Second off = *s;
            off.cars[1].row[ROW_SEGMENT] = static_cast<uint8_t>(segment);
            bool last = segment == SimImage::SEGMENTS - 1;
            expect(misfit(off, *lane).empty() == last,
                   last ? "the pit lane's last segment is followed by one on the lap" : "a segment past the table does not fit");
        }
        lane->pit_to = 0;
        Second off = *s;
        off.cars[1].row[ROW_SEGMENT] = uint8_t(SimImage::SEGMENTS - 1);
        expect(!misfit(off, *lane).empty(), "a segment whose next one is past the table does not fit");
        refused("a place past the field is refused", [&](Second &b) { b.cars[0].records[0][RECORD_PLACE] = uint8_t(cars); });
        refused("a record's tyre row past the table is refused",
                [](Second &b) { b.cars[0].records[0][RECORD_TYRE_ROW] = MAX_TYRE_ROWS; });
        refused("a tyre row past the table is refused", [](Second &b) { b.tyre_rows[0].first = MAX_TYRE_ROWS; });
        refused("a lap out of range is refused", [](Second &b) { b.cars[0].lap = 5000; });
        Second pit = *s;
        pit.cars[0].records[0][RECORD_TYRE] = 0x3;
        auto cleared = decode(encode(pit), cars, &why);
        expect(cleared && cleared->cars[0].records[0][RECORD_TYRE] == 0x2,
               "a tyre change with no compound loses its tyre change bit");
        pit.cars[0].records[0][RECORD_COMPOUND] = 7;
        cleared = decode(encode(pit), cars, &why);
        expect(cleared && cleared->cars[0].records[0][RECORD_TYRE] == 0x3, "a tyre change with a compound keeps it");
        std::memcpy(host.records[0].data() + RECORD_SIZE + 0x10, &nan, 4);
        std::memcpy(host.sim.data() + ROWS + 2 * ROW_SECOND + ROW_SEGMENT_DISTANCE, &far, 4);
        host.sim[ROWS + 2 * ROW_SECOND + ROW_SEGMENT] = 0xff;
        s = capture(p, host.at(), 2);
        expect(s && decode(encode(*s), cars, &why) && misfit(*s, *read_track(p, host.at())).empty(),
               "the host's own odd floats do not make its second one a guest refuses");
    }
}

struct PuppetRig {
    Fake p;
    f1m::Live l;
    Events ev;
    std::map<std::string, f1m::RowResult> rows = all_rows();
    f1m::CapabilityTable t = table();
    std::vector<std::string> lines;
    unsigned grown = 0;
    World world;
    // Where the game's handler of a restart is; RestartRig fills it.
    std::vector<uint8_t> restart_code = std::vector<uint8_t>(0x400, 0);
    explicit PuppetRig(const Layout &layout = game, std::optional<uint32_t> operand = {}, const char *off = nullptr) : p(layout)
    {
        if (off)
            t.set_unavailable(off, "a row it needs is not in this game");
        p.operand = operand.value_or(layout.rate);
        rows["race.puppet.rate"].address = reinterpret_cast<uintptr_t>(&p.operand);
        rows["race.puppet.restart"].address = reinterpret_cast<uintptr_t>(restart_code.data());
        world.race(p, rows);
        l.start(&p, rows, t, ev.emit(), [this](const std::string &s) { lines.push_back(s); }, layout.build);
        // The seconds of a test take no time.
        l.set_doubt_for(0);
    }
    void tick(uintptr_t sim)
    {
        world.show(sim);
        l.on_race_tick(sim);
    }
    // The game finishes four more seconds of the session.
    void runs_on(SimImage &own, unsigned from)
    {
        for (unsigned n = from; n < from + 4; n++) {
            own.commit(n, 0, 1);
            tick(own.at());
        }
    }
    // As a room's host has it.
    void control(uint64_t conn = 0)
    {
        std::string said;
        l.set_controllers("{\"teams\": {\"4\": \"remote\"}}", &said, conn);
    }
    std::string feed()
    {
        Answer a;
        l.puppet_feed(a.done());
        l.on_engine_tick();
        return a.result;
    }
    // The queue outlives this Live: what puppet(false) left in it runs while there is still one.
    // The sims a test made are gone by then, and so is the world that names them.
    ~PuppetRig()
    {
        world.gengine = 0;
        p.mem.clear();
        l.on_engine_tick();
    }
    f1m::Status apply(const std::string &frame, std::string *result = nullptr)
    {
        Answer a;
        f1m::Status s = l.apply(frame, a.done());
        if (!s.ok())
            return s;
        l.on_engine_tick();
        if (result)
            *result = a.result;
        return a.called ? a.status : f1m::Status::failed("no answer");
    }
};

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
    l.set_settle(0, 0);
    expect(p.hooked(Hook::engine_tick) && !p.hooked(Hook::race_tick) && game_queue().available() && p.hooks.size() == 1,
           "game alone puts in the engine tick and nothing else");
    l.on_engine_tick();
    expect(ev.has(SWOFTY_F1M_EVENT_STATE_CHANGED, "\"screen\":\"career\"") && ev.has(SWOFTY_F1M_EVENT_CAREER_LOADED) &&
               std::count_if(lines.begin(), lines.end(),
                             [](const std::string &x) { return has(x, "engine tick: first call, on thread 7"); }) == 1 &&
               std::count_if(lines.begin(), lines.end(), [](const std::string &x) { return has(x, "state (engine tick 1)"); }) ==
                   1,
           "the first engine tick logs, reads the state and sends state_changed and career_loaded");
    expect(day_calls == 2 &&
               std::any_of(lines.begin(), lines.end(),
                           [](const std::string &x) { return has(x, "state (engine tick 1)") && has(x, "\"day\":45341"); }),
           "the first state line has the day");
    size_t events_before = ev.got.size();
    l.on_engine_tick();
    expect(ev.got.size() == events_before, "no change, no event (and the poll waits its interval)");
    Answer a;
    expect(l.game_state(a.done()).ok() && !a.called, "game.state goes through the game queue");
    game_queue().drain();
    expect(a.called && a.status.ok() && has(a.result, "\"day\":45341") && day_calls == 3, "on the game thread it asks the day");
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
    check::pass_time(300);
    l.on_engine_tick();
    expect(!a.called, "the call waits while the game writes the slot");
    w.put(handler + career::HANDLER_SAVE_STATE, uint8_t{0});
    check::pass_time(300);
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
    check::pass_time(300);
    l.on_engine_tick();
    expect(!a.called, "the load waits for the new world");
    uintptr_t world2 = w.obj(0x200, 0, "World_1");
    p.allow(reinterpret_cast<void *>(world2), 0x200);
    w.put(world2 + state::WORLD_GAME_MODE, mgmt);
    w.put(viewport + state::VIEWPORT_WORLD, world2);
    check::pass_time(300);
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
    check::TempDir dir("f1m-reload");
    l.set_saved_dir(dir.path);
    auto slot_file = dir.path / "SaveGames" / "swofty_mp-reload.sav", auto_file = dir.path / "SaveGames" / "autosave.sav";
    auto keep_file = dir.path / "Swofty" / "autosave.keep", old_file = dir.path / "Swofty" / "autosave-before-room-unknown.sav";
    const std::string own_id(32, 'A');
    const std::string own_auto = career_save("OWN", 30, "the player's own");
    l.set_saved_dir({});
    put_file(slot_file, "left by a game that ended during its load");
    l.set_saved_dir(dir.path);
    expect(!std::filesystem::exists(slot_file), "a received career left on disk is gone before Continue can open it");
    put_file(auto_file, own_auto);
    AutosaveCopy(dir.path / "SaveGames", dir.path / "Swofty").take(career_save("ROOM", 90, "room"));
    put_file(auto_file, career_save("ROOM", 90, "room"));
    l.set_saved_dir({});
    expect(!l.set_saved_dir(dir.path).empty() && check::read(auto_file) == own_auto && !std::filesystem::exists(keep_file),
           "the next start puts back the autosave of a game killed during its load, and says so");
    auto own_time = std::filesystem::last_write_time(auto_file) - std::chrono::hours(1);
    std::filesystem::last_write_time(auto_file, own_time);
    GameHeap game_heap(p, at(all, "ue.fmemory_malloc"), at(all, "ue.fmemory_free"));
    std::string mine("SQLite format 3\0mine", 20), db_image("SQLite format 3\0rest of the image", 33), in_db = mine, in_save,
                                                                                                       in_id;
    uintptr_t save = w.obj(0x290, 0, "CareerSaveGame_0"), name_holder = w.obj(0x50, 0, "holder");
    p.allow(reinterpret_cast<void *>(save), 0x290);
    p.allow(reinterpret_cast<void *>(name_holder), 0x50);
    // The object array holds the save handler, which the calls in place and the export look up there.
    std::vector<uint8_t> chunk(ue::ITEM_SIZE, 0);
    uintptr_t chunks[1] = {reinterpret_cast<uintptr_t>(chunk.data())};
    std::memcpy(chunk.data(), &handler, sizeof handler);
    p.allow(chunk.data(), chunk.size());
    p.allow(chunks, sizeof chunks);
    w.put(reinterpret_cast<uintptr_t>(w.arr.data()) + ue::ARRAY_OBJECTS, reinterpret_cast<uintptr_t>(chunks));
    w.put(reinterpret_cast<uintptr_t>(w.arr.data()) + ue::ARRAY_COUNT, int32_t{1});
    w.put(handler + career::HANDLER_SAVE, save);
    w.put(handler + career::HANDLER_NAME, name_holder);
    w.put(handler + career::HANDLER_AUTOSAVE, uint8_t{1});
    auto nothing = [](uintptr_t, uintptr_t, uintptr_t) { return uintptr_t(0); };
    for (const char *id : {"career.import_step1", "career.import_step3", "career.import_restore"})
        p.fns[at(all, id)] = nothing;
    p.fns[at(all, "career.export")] = [&](uintptr_t, uintptr_t out, uintptr_t) {
        uintptr_t arr = game_heap.array(p, at(all, "ue.fmemory_malloc"), in_db);
        std::memcpy(reinterpret_cast<void *>(out), &arr, 8);
        return out;
    };
    p.fns[at(all, "career.import_step2")] = [&](uintptr_t, uintptr_t img, uintptr_t) {
        uintptr_t arr = *reinterpret_cast<uintptr_t *>(img);
        in_db.assign(*reinterpret_cast<char **>(arr), static_cast<size_t>(*reinterpret_cast<int32_t *>(arr + 8)));
        return uintptr_t(1);
    };
    p.fns[at(all, "career.save_refresh")] = [&](uintptr_t s, uintptr_t d, uintptr_t id) {
        expect(s && d == db, "the career save object is filled from the database manager");
        in_save = in_db;
        std::u16string text;
        if (uintptr_t data = *reinterpret_cast<uintptr_t *>(id)) {
            text = reinterpret_cast<const char16_t *>(data);
            p.fns[at(all, "ue.fmemory_free")](data, 0, 0);
        }
        in_id = text.empty() ? std::string("ROOM") : std::string(text.begin(), text.end());
        return uintptr_t(0);
    };
    p.fns[at(all, "career.save_to_memory")] = [&](uintptr_t, uintptr_t out, uintptr_t) {
        uintptr_t arr = game_heap.array(p, at(all, "ue.fmemory_malloc"), career_save(in_id, 90, in_save));
        std::memcpy(reinterpret_cast<void *>(out), reinterpret_cast<void *>(arr), 16);
        p.fns[at(all, "ue.fmemory_free")](arr, 0, 0);
        return uintptr_t(1);
    };
    p.fns[at(all, "career.slots.save")] = [&](uintptr_t, uintptr_t, uintptr_t) {
        order.push_back("save");
        return uintptr_t(0);
    };
    p.fns[at(all, "career.slots.load_params")] = [&](uintptr_t params, uintptr_t name, uintptr_t) {
        loaded = fstring(name);
        return params;
    };
    p.fns[at(all, "career.slots.start_game")] = [&](uintptr_t, uintptr_t, uintptr_t) {
        std::string file = check::read(slot_file);
        order.push_back("start " + loaded + ": " + file.substr(file.rfind('\0') + 1));
        auto id = read_save_id(file);
        if (id && id->career == own_id)
            expect(!std::filesystem::exists(keep_file) && check::read(old_file) == own_auto,
                   "before an owned career loads, the autosave it replaces is kept under its own name");
        else
            expect(check::read(keep_file) == own_auto, "the copy of the player's autosave is whole before the load starts");
        return uintptr_t(0);
    };
    auto autosave = [&] {
        uint8_t on = 9;
        p.get(handler + career::HANDLER_AUTOSAVE, &on);
        return on;
    };
    auto wait = [&] {
        check::pass_time(300);
        l.on_engine_tick();
    };
    // A new world whose career save object is `s`, as a load makes them; the game turns autosaves on for it.
    int worlds = 2;
    auto arrives = [&](uintptr_t s, uintptr_t mode) {
        uintptr_t next = w.obj(0x200, 0, "World_" + std::to_string(worlds++));
        p.allow(reinterpret_cast<void *>(next), 0x200);
        w.put(next + state::WORLD_GAME_MODE, mode);
        w.put(viewport + state::VIEWPORT_WORLD, next);
        w.put(handler + career::HANDLER_SAVE, s);
        w.put(handler + career::HANDLER_AUTOSAVE, uint8_t{1});
    };

    for (uint8_t busy_state : {1, 2, 3, 4}) {
        w.put(handler + career::HANDLER_SAVE_STATE, busy_state);
        a = {};
        l.import_file(db_image, a.done());
        game_queue().drain();
        expect(a.called && a.status.code == Code::busy && order.empty() && !std::filesystem::exists(slot_file),
               "a received career waits while the game saves or loads");
        a = {};
        l.load_slot("mp-base", a.done());
        game_queue().drain();
        expect(a.called && a.status.code == Code::busy && order.empty(), "and so does a slot's load");
    }
    w.put(handler + career::HANDLER_SAVE_STATE, uint8_t{0});

    std::filesystem::create_directories(dir.path / "Swofty" / "autosave.keep.tmp" / "in the way");
    a = {};
    l.import_file(db_image, a.done());
    game_queue().drain();
    expect(a.called && a.status.code == Code::failed && has(a.status.reason, "autosave was not copied") && order.empty() &&
               check::read(auto_file) == own_auto && !std::filesystem::exists(slot_file),
           "no load starts without a copy of the player's autosave");
    std::filesystem::remove_all(dir.path / "Swofty");

    for (uintptr_t mode : {mgmt, sim_mode}) {
        w.put(viewport + state::VIEWPORT_WORLD, world);
        w.put(world + state::WORLD_GAME_MODE, mode);
        order.clear();
        lines.clear();
        a = {};
        expect((mode == mgmt ? l.career_import(db_image, SWOFTY_F1M_IMPORT_RELOAD, a.done()) : l.import_file(db_image, a.done()))
                   .ok(),
               "a received career goes through the game queue");
        game_queue().drain();
        expect(!a.called && order == std::vector<std::string>{"start swofty_mp-reload: rest of the image"} && in_db == mine &&
                   in_save == mine,
               "it is written as the std slot's file and loaded: no SaveSlot, and this game's career is untouched until then");
        expect(game_heap.blocks.empty() && game_heap.bad_frees == 0, "with none of the game's memory kept");
        expect(autosave() == 0, "the game writes no autosave of a received career");
        uintptr_t next_save = w.obj(0x290, 0, "CareerSaveGame_n");
        p.allow(reinterpret_cast<void *>(next_save), 0x290);
        put_file(auto_file, career_save("ROOM", 90, "the received career, saved by the game's load"));
        arrives(next_save, mode);
        w.put(handler + career::HANDLER_SAVE_STATE, uint8_t{1});
        wait();
        expect(!a.called && check::read(keep_file) == own_auto, "the copy stays while the game still saves after the load");
        put_file(auto_file, career_save("ROOM", 90, "the received career, saved late"));
        w.put(handler + career::HANDLER_SAVE_STATE, uint8_t{0});
        wait();
        expect(check::read(auto_file) == own_auto && std::filesystem::last_write_time(auto_file) == own_time,
               "the player's own autosave is back after the game's load wrote over it");
        expect(!std::filesystem::exists(slot_file) && !std::filesystem::exists(keep_file),
               "with no received career left for Continue, and no copy");
        expect(a.called && a.status.ok() && a.result == "{\"name\":\"mp-reload\",\"slot\":\"swofty_mp-reload\"}",
               "it answers its name and slot once the career is back");
        l.on_engine_tick();
        expect(autosave() == 0, "autosaves stay off after the load turned them on");
        arrives(save, mgmt);
        l.on_engine_tick();
        expect(autosave() == 1, "the player's own next career has them again");
        w.put(handler + career::HANDLER_AUTOSAVE, uint8_t{1});
        l.on_engine_tick();
        expect(autosave() == 1, "and keeps them");
        wait();
        l.on_engine_tick();
        auto told = [&](std::string_view part) {
            return std::count_if(lines.begin(), lines.end(), [&](const std::string &x) { return has(x, part); });
        };
        expect(told("race.fuel: that load is made in a race weekend") == (mode == sim_mode ? 1 : 0),
               "a load in a race weekend says that the cars are set up again");
        expect(told("a hold on autosave starts, a received career") == 1 &&
                   told("the hold on autosave ended; the game's autosave is on") == 1 &&
                   told("the career after the hold stands still; the game's autosave is on") == 1,
               "the log says once when a hold starts, when it ends and what the game's flag is then");
    }
    uintptr_t third = w.obj(0x290, 0, "CareerSaveGame_m");
    p.allow(reinterpret_cast<void *>(third), 0x290);
    for (uintptr_t mode : {mgmt, sim_mode}) {
        put_file(auto_file, own_auto);
        w.put(handler + career::HANDLER_SAVE, save);
        w.put(handler + career::HANDLER_AUTOSAVE, uint8_t{1});
        a = {};
        expect(l.career_import(db_image, SWOFTY_F1M_IMPORT_LIVE, a.done()).ok(), "an import in place is queued");
        game_queue().drain();
        expect(a.called && a.status.ok() && autosave() == 0, "a received career in place holds autosaves");
        in_db = mine;
        a = {};
        l.import_file(db_image, a.done(), {own_id, true});
        game_queue().drain();
        expect(!a.called && autosave() == 0, "that hold lasts until the player's own career is in");
        const std::string room_auto = career_save(own_id, 91, "the player's own room");
        put_file(auto_file, room_auto);
        arrives(third, mode);
        w.put(handler + career::HANDLER_AUTOSAVE, uint8_t{0});
        wait();
        expect(a.called && a.status.ok() && autosave() == 1 && check::read(auto_file) == room_auto,
               "then the game's autosave is on, in the career and in a weekend, and its file stays");
        l.on_engine_tick();
        expect(autosave() == 1, "with no hold left");
        w.put(handler + career::HANDLER_AUTOSAVE, uint8_t{0});
        a = {};
        l.career_import(db_image, SWOFTY_F1M_IMPORT_LIVE, a.done(), {own_id, true});
        game_queue().drain();
        l.on_engine_tick();
        expect(a.called && a.status.ok() && autosave() == 1 && check::read(auto_file) == room_auto,
               "an owned career in place has them on as well");
        in_db = mine;
        a = {};
        l.career_import(db_image, SWOFTY_F1M_IMPORT_LIVE, a.done(), {"", true});
        game_queue().drain();
        expect(a.called && a.status.ok() && autosave() == 0, "own without a career changes nothing: autosaves are held");
        in_db = mine;
    }
    // The page names its screens from here on: a load waits until they stand still, unless the game has that career.
    put_file(auto_file, own_auto);
    p.memory = uint64_t{5000} << 20;
    std::string game_db(512, '\0');
    game_db.replace(0, 18, std::string("SQLite format 3\0\2\0", 18));
    uintptr_t fifth = w.obj(0x290, 0, "CareerSaveGame_5");
    p.allow(reinterpret_cast<void *>(fifth), 0x290);
    auto logged = [&](std::string_view part) {
        return std::any_of(lines.begin(), lines.end(), [&](const std::string &x) { return has(x, part); });
    };
    auto receive = [&](const std::string &image, ImportAs as = {}) {
        order.clear();
        lines.clear();
        a = {};
        l.import_file(image, a.done(), std::move(as));
        game_queue().drain();
    };
    auto finish = [&](uintptr_t s) {
        arrives(s, mgmt);
        wait();
        expect(a.called && a.status.ok(), "and the load ends as ever");
    };
    auto shows = [&](const char *screen) {
        l.page_screen(screen);
        l.on_engine_tick();
    };
    const char *WAITS = "waits until the game's screen has settled";
    // The career in the database is the player's own here, so a file's CareerID does not tell whose load it is.
    auto checked_start = p.fns[at(all, "career.slots.start_game")];
    p.fns[at(all, "career.slots.start_game")] = [&](uintptr_t, uintptr_t, uintptr_t) {
        order.push_back("start " + loaded);
        return uintptr_t(0);
    };
    l.set_settle(300, 60000);
    arrives(save, mgmt);
    receive(db_image);
    expect(order.empty() && logged(WAITS), "with a page that names no screen, a career that just opened is waited for too");
    wait();
    expect(order.size() == 1, "until its world has stood for a while");
    arrives(fifth, sim_mode);
    wait();
    expect(a.called && a.status.ok(), "the load may end in a weekend");
    receive(db_image);
    expect(order.empty() && logged(WAITS), "a weekend that just opened is waited for as well");
    wait();
    expect(order.size() == 1, "for as long as a career");
    finish(fifth);
    l.page_screen("mainmenu");
    arrives(save, mgmt);
    receive(db_image);
    expect(!a.called && order.empty() && logged(WAITS), "a received career is not loaded over a career whose hub is not up");
    expect(logged("memory: the game has 5000 MB committed (a career opened"), "the game's memory is logged when a career opens");
    wait();
    expect(!a.called && order.empty(), "however long it takes");
    expect(l.import_file(db_image, [](const Status &, std::string) {}).code == Code::busy,
           "another career call is busy meanwhile");
    shows("hub");
    expect(order.empty(), "nor in the moment the hub comes up");
    wait();
    expect(order.size() == 1 && logged("has settled") && logged("(a load begins"),
           "it is loaded once the hub was up for a while, and the log says so and what memory the game had");
    finish(fifth);
    receive(db_image);
    expect(order.empty() && logged(WAITS), "a later career is not loaded over in its first moment either");
    wait();
    expect(order.size() == 1, "but once it stands still");
    finish(save);
    wait();
    receive(db_image);
    expect(order.size() == 1 && !logged(WAITS), "a screen that has stood still for long is not waited for");
    finish(fifth);
    wait();
    shows("other");
    receive(db_image);
    expect(order.empty() && logged(WAITS), "a screen the player just left is waited for in any career");
    shows("hub");
    wait();
    expect(order.size() == 1, "until the one after it stands still");
    arrives(save, sim_mode);
    wait();
    expect(a.called && a.status.ok(), "the load may end in a weekend");
    wait();
    shows("weekend");
    receive(db_image);
    expect(order.empty() && logged(WAITS), "leaving the weekend's preparation is such a change too");
    wait();
    expect(order.size() == 1, "and the race's own screen is enough there");
    finish(fifth);
    shows("other");
    a = {};
    order.clear();
    l.load_slot("mp-base", a.done());
    game_queue().drain();
    expect(!a.called && order.empty(), "a slot's load waits like that as well");
    l.set_settle(300, 0);
    l.on_engine_tick();
    expect(order.empty(), "the limit alone does not start it while the screen changes");
    w.put(handler + career::HANDLER_SAVE_STATE, uint8_t{1});
    wait();
    expect(order.empty() && logged("still waits"), "nor while the game saves, and the log says it still waits");
    w.put(handler + career::HANDLER_SAVE_STATE, uint8_t{0});
    wait();
    expect(logged("neither the hub nor the race") && order == std::vector<std::string>{"start swofty_mp-base"},
           "past the limit it goes over a screen that stands still without them");
    finish(save);
    l.set_settle(300, 60000);
    w.put(sim + state::SIM_SESSION_STATE, uint8_t{0});
    w.put(weekend + state::WEEKEND_STAGES + state::STAGES_CURRENT, int32_t{2});
    arrives(fifth, sim_mode);
    shows("other");
    receive(db_image);
    wait();
    expect(!a.called && order.empty() && logged(WAITS), "a weekend's screen without a name is not enough");
    shows("preparation");
    expect(order.empty(), "nor is its set-up screen in the moment it comes up");
    wait();
    expect(order.size() == 1 && logged("has settled"), "a set-up screen that stands still is");
    finish(save);
    w.put(sim + state::SIM_SESSION_STATE, uint8_t{1});
    arrives(fifth, sim_mode);
    shows("preparation");
    receive(db_image);
    wait();
    expect(!a.called && order.empty(), "it is not once its session begins");
    w.put(sim + state::SIM_SESSION_STATE, uint8_t{0});
    w.put(weekend + state::WEEKEND_STAGES + state::STAGES_CURRENT, int32_t{-1});
    wait();
    expect(!a.called && order.empty(), "nor while the weekend has no stage");
    w.put(weekend + state::WEEKEND_STAGES + state::STAGES_CURRENT, int32_t{2});
    wait();
    expect(!a.called && order.empty(), "nor in the moment it has one");
    wait();
    expect(order.size() == 1, "and is again with both");
    finish(save);
    for (const char *between : {"preparation", "overview"}) {
        for (uint8_t left : {uint8_t{0}, uint8_t{5}}) {
            w.put(sim + state::SIM_SESSION_STATE, left);
            arrives(fifth, sim_mode);
            shows(between);
            wait();
            receive(db_image);
            expect(order.size() == 1 && !logged(WAITS),
                   "the weekend's overview or set-up screen that has stood still is not waited for, a session behind it or not");
            finish(save);
        }
    }
    shows("hub");
    wait();
    receive(db_image);
    expect(order.size() == 1 && !logged(WAITS), "nor is a page of targets, which is one of the hub's");
    finish(save);
    for (uint8_t runs : {uint8_t{1}, uint8_t{2}, uint8_t{3}}) {
        w.put(sim + state::SIM_SESSION_STATE, runs);
        arrives(fifth, sim_mode);
        shows("overview");
        receive(db_image);
        wait();
        wait();
        expect(!a.called && order.empty() && logged(WAITS), "the overview is not enough while a session runs or ends");
        w.put(sim + state::SIM_SESSION_STATE, uint8_t{5});
        wait();
        expect(order.empty(), "nor in the moment it is over");
        wait();
        expect(order.size() == 1 && logged("has settled"), "but once that stands still");
        finish(save);
    }
    arrives(fifth, sim_mode);
    shows("overview");
    wait();
    w.put(stage + state::STAGE_VALUE, uint8_t{5});
    receive(db_image);
    expect(!a.called && order.empty() && logged(WAITS), "an overview whose stage just changed is waited for");
    shows("other");
    wait();
    expect(!a.called && order.empty(), "also when a film or a summary comes over it");
    shows("overview");
    expect(order.empty(), "and in the moment it is back");
    wait();
    expect(order.size() == 1 && logged("has settled"), "until it stands still");
    finish(save);
    w.put(stage + state::STAGE_VALUE, uint8_t{9});
    w.put(sim + state::SIM_SESSION_STATE, uint8_t{0});
    shows("preparation");
    receive(db_image);
    wait();
    expect(!a.called && order.empty(), "that name means nothing over a career");
    shows("hub");
    wait();
    expect(order.size() == 1, "which waits for its hub");
    finish(save);
    l.set_settle(300, 60000);
    in_db = game_db;
    receive(game_db);
    expect(a.called && a.status.ok() && order.empty() && has(a.result, "\"loaded\":false") && logged("it is not loaded again") &&
               logged("compared in") && autosave() == 0,
           "the career the game has loaded already is not loaded a second time, hub or not, and its autosaves are held");
    receive(game_db, {std::string(32, 'F'), false});
    expect(!a.called && order.empty() && logged("another CareerID") && logged(WAITS),
           "the same tables under another CareerID are another career");
    l.set_settle(60000, 0, 0);
    wait();
    expect(a.called && a.status.code == Code::busy && order.empty() && logged("does not settle"),
           "a load whose screen never settles is given up as busy, and nothing is loaded");
    auto asks = [&](uint64_t conn, ImportAs as = {}) {
        order.clear();
        lines.clear();
        a = {};
        ev.got.clear();
        l.import_file(db_image, a.done(), std::move(as), conn);
        game_queue().drain();
        shows("hub");
        expect(!a.called && order.empty(), "a received career waits");
    };
    auto opens = [&](uintptr_t mode) { arrives(save, mode); };
    auto loads = [&] {
        order.clear();
        a = {};
        l.load_slot("mp-base", a.done());
        game_queue().drain();
    };
    auto never = [&](const char *what) {
        expect(a.called && a.status.code == Code::busy, what);
        wait();
        wait();
        expect(order.empty(), "and nothing is imported or loaded later");
    };
    const char *TOLD = "career.load_waits";
    l.set_settle(300, 60000, 100000, 0);
    opens(mgmt);
    asks(7);
    expect(ev.has(TOLD, "true"), "a guest whose career waits for long is told");
    l.closed(8);
    l.on_engine_tick();
    expect(!a.called, "another connection's end changes nothing");
    l.closed(7);
    l.on_engine_tick();
    expect(ev.has(TOLD, "false"), "and is told no longer once the wait is over");
    never("left the room while waiting: the load is not made");
    opens(mgmt);
    asks(7);
    opens(menu);
    wait();
    never("went to the main menu while waiting: the load is not made");
    opens(mgmt);
    wait();
    asks(7);
    opens(mgmt);
    wait();
    never("own career loaded while waiting: the load is not made");
    opens(mgmt);
    l.page_screen("hub", 9);
    l.on_engine_tick();
    order.clear();
    a = {};
    l.import_file(db_image, a.done(), {}, 7);
    game_queue().drain();
    l.closed(9);
    l.on_engine_tick();
    never("the page went away while waiting: the load is not made");
    opens(mgmt);
    shows("hub");
    wait();
    wait();
    l.set_settle(300, 60000, 100000, 60000, 0);
    ev.got.clear();
    loads();
    expect(!a.called && !ev.has(TOLD), "a load that does not wait tells nobody");
    wait();
    expect(a.called && a.status.code == Code::failed, "one deadline holds for the whole job");
    l.set_settle(300, 60000);
    in_db = mine;
    opens(mgmt);
    asks(7, {own_id, true});
    l.closed(7);
    l.on_engine_tick();
    expect(!a.called, "the player's own career still comes back when the room's connection is over");
    wait();
    expect(order.size() == 1, "once the screen stands still");
    finish(save);
    put_file(auto_file, own_auto);
    in_db = game_db;
    l.set_settle(0, 0);
    shows("hub");
    std::string other_db = game_db;
    other_db[400] = 1;
    receive(other_db);
    expect(order.size() == 1 && logged("is not the one the game has loaded"), "a career that differs is loaded");
    finish(save);
    in_db = mine;
    a = {};
    l.career_import(game_db, SWOFTY_F1M_IMPORT_LIVE, a.done());
    game_queue().drain();
    receive(game_db);
    expect(order.size() == 1, "nor is an import in place taken for a load: the game still shows what it had before");
    finish(fifth);
    in_db = game_db;
    p.fns[at(all, "career.slots.start_game")] = checked_start;
    receive(game_db, {own_id, true});
    expect(order.size() == 1, "the player's own career is loaded whenever that is asked for");
    put_file(auto_file, own_auto);
    finish(save);
    p.memory = 0;
    in_db = mine;
    // A received career that does not get in: the player is told whether their own is whole.
    const char *FAILED = "career.load_failed";
    auto takes = p.fns[at(all, "career.import_step2")];
    auto plays = [&](uintptr_t s) {
        opens(mgmt);
        w.put(handler + career::HANDLER_SAVE, s);
        wait();
        in_db = mine;
        put_file(auto_file, own_auto);
        ev.got.clear();
    };
    auto refuses = [&](bool own_too) {
        p.fns[at(all, "career.import_step2")] = [&, own_too](uintptr_t d, uintptr_t img, uintptr_t e) {
            uintptr_t arr = *reinterpret_cast<uintptr_t *>(img);
            std::string now(*reinterpret_cast<char **>(arr), static_cast<size_t>(*reinterpret_cast<int32_t *>(arr + 8)));
            return now == mine && !own_too ? takes(d, img, e) : uintptr_t(0);
        };
    };
    plays(fifth);
    expect(autosave() == 1 && !ev.has(FAILED), "a career the player loaded has its autosaves");
    refuses(false);
    receive(db_image);
    expect(a.called && a.status.code == Code::failed && in_db == mine && autosave() == 1 && ev.has(FAILED, "true"),
           "an image the game refuses leaves the player's own career in, with its autosaves, and they are told");
    refuses(true);
    ev.got.clear();
    receive(db_image);
    expect(a.called && a.status.code == Code::failed && autosave() == 0 && ev.has(FAILED, "false"),
           "when their own does not come back either, the game may not autosave and they are told not to save");
    w.put(handler + career::HANDLER_AUTOSAVE, uint8_t{1});
    ev.got.clear();
    l.on_engine_tick();
    expect(autosave() == 0 && !ev.has(FAILED), "also when the game turns it on");
    l.page_screen("hub", 11);
    l.on_engine_tick();
    expect(ev.has(FAILED, "false"), "a new page tells it again");
    opens(menu);
    w.put(handler + career::HANDLER_SAVE, fifth);
    w.put(handler + career::HANDLER_AUTOSAVE, uint8_t{0});
    l.on_engine_tick();
    opens(mgmt);
    w.put(handler + career::HANDLER_SAVE, fifth);
    w.put(handler + career::HANDLER_AUTOSAVE, uint8_t{0});
    shows("hub");
    wait();
    l.on_engine_tick();
    expect(autosave() == 1, "quitting and loading their own career gives autosaves back, whatever the game does with the flag");
    p.fns[at(all, "career.import_step2")] = takes;
    plays(save);
    l.page_screen("hub", 12);
    l.on_engine_tick();
    expect(autosave() == 1 && !ev.has(FAILED), "until the player loads a career");
    refuses(true);
    a = {};
    l.career_import(db_image, SWOFTY_F1M_IMPORT_LIVE, a.done());
    game_queue().drain();
    expect(a.called && a.status.code == Code::failed && autosave() == 0 && ev.has(FAILED, "false"),
           "an import in place that loses the career is told and held the same way");
    p.fns[at(all, "career.import_step2")] = takes;
    plays(fifth);
    // A day in place: it waits for the page, then goes in, and whoever listens for a table that differs is told, once each.
    struct Listener {
        uint32_t name[2];
        uint64_t calls[3];
        int32_t next, hash;
    };
    static_assert(sizeof(Listener) == career::LISTENER);
    std::vector<Listener> listeners{{{w.name("player_state"), 0}, {}, -1, 0},
                                    {{w.name("Mail_Inbox"), 0}, {}, -1, 0},
                                    {{w.name("Finance_TeamBalance"), 0}, {}, -1, 0}};
    p.allow(listeners.data(), listeners.size() * sizeof(Listener));
    w.put(db + career::DBM_LISTENERS + ue::MAP_DATA, reinterpret_cast<uintptr_t>(listeners.data()));
    w.put(db + career::DBM_LISTENERS + ue::MAP_NUM, int32_t{3});
    w.put(db + career::DBM_LISTENERS + ue::MAP_BITS_INLINE, uint32_t{0b101});
    w.put(db + career::DBM_LISTENERS + ue::MAP_BITS_NUM, int32_t{3});
    std::vector<uint8_t> both(ue::ITEM_SIZE * 2, 0);
    std::memcpy(both.data(), &handler, sizeof handler);
    std::memcpy(both.data() + ue::ITEM_SIZE, &events, sizeof events);
    p.allow(both.data(), both.size());
    chunks[0] = reinterpret_cast<uintptr_t>(both.data());
    w.put(reinterpret_cast<uintptr_t>(w.arr.data()) + ue::ARRAY_COUNT, int32_t{2});
    w.put(events + uintptr_t{0x248}, db);
    std::vector<std::string> noticed;
    std::string at_notice;
    p.fns[at(all, "career.table_notice")] = [&](uintptr_t to, uintptr_t name, uintptr_t) {
        const auto *who = reinterpret_cast<const uintptr_t *>(to);
        expect(who[0] == db && who[1] == events, "the notice gets the database manager and the event manager");
        noticed.push_back(*reinterpret_cast<uint32_t *>(name) == listeners[0].name[0] ? "Player_State" : "another");
        at_notice = in_db;
        return uintptr_t(0);
    };
    const std::string today = day_image(10), tomorrow = day_image(11);
    auto sees = [&] {
        in_db = today;
        Answer seen;
        l.career_export(seen.done());
        game_queue().drain();
        expect(seen.called && seen.status.ok() && seen.result == today, "the caller sees the career first");
    };
    bool answers = false;
    auto answer = [&] {
        l.page_free(true, 21);
        l.on_engine_tick();
    };
    auto goes_in = [&](uint64_t conn = 21) {
        noticed.clear();
        ev.got.clear();
        a = {};
        expect(l.import_in_place(tomorrow, a.done(), {}, "Swofty", conn).ok(), "a day in place is queued");
        game_queue().drain();
        if (answers)
            answer();
    };
    const char *LINE = "\"waiting\":true";
    l.set_free_wait(0, 60000);
    sees();
    goes_in();
    expect(!a.called && in_db == today && ev.has("career.load_waits", LINE) && ev.has("career.load_waits", "\"from\":\"Swofty\""),
           "with something open on the page nothing goes in, and the player is told whose day waits");
    expect(l.career_export([](const Status &, std::string) {}).code == Code::busy, "no other career call runs meanwhile");
    answer();
    l.on_engine_tick();
    expect(!a.called && in_db == today && ev.has("career.page_ask", "{}"),
           "a page that says it is free is asked once more right before the day goes in");
    l.page_free(false, 21);
    l.on_engine_tick();
    expect(!a.called && in_db == today, "a dialog that opened meanwhile keeps the day out");
    answer();
    expect(!a.called, "and the page is asked again after it");
    answers = true;
    answer();
    expect(a.called && a.status.ok() && in_db == tomorrow && at_notice == tomorrow,
           "it goes in once the page is free, and the listeners hear of it only with the whole career in");
    expect(noticed == std::vector<std::string>{"Player_State"} && has(a.result, "\"told\":1") && has(a.result, "Player_State") &&
               ev.has("career.load_waits", "\"waiting\":false"),
           "only the table that differs is told, a listener that is gone never, and the line goes");
    expect(autosave() == 0 && order.empty(), "a received day holds autosaves and loads nothing");
    sees();
    in_db = day_image(12);
    goes_in();
    expect(a.called && a.status.code == Code::busy && in_db == day_image(12) && noticed.empty(),
           "what the player did since the export is never lost under it");
    sees();
    in_db = day_image(12);
    l.career_export([](const Status &, std::string) {}, nullptr, "another.addon");
    game_queue().drain();
    goes_in();
    expect(a.called && a.status.code == Code::busy && in_db == day_image(12) && has(a.status.reason, "since its export"),
           "nor when another addon exported the career after it");
    sees();
    w.put(events + state::EVENT_MANAGER_DAYS_LEFT, int32_t{1});
    w.put(handler + career::HANDLER_SAVE_STATE, uint8_t{1});
    goes_in();
    expect(!a.called && in_db == today && noticed.empty(), "it waits for a save that runs");
    w.put(events + state::EVENT_MANAGER_DAYS_LEFT, int32_t{0});
    w.put(handler + career::HANDLER_SAVE_STATE, uint8_t{0});
    p.fns.erase(at(all, "career.table_notice"));
    l.on_engine_tick();
    answer();
    expect(a.called && a.status.code == Code::failed && in_db == tomorrow,
           "a notice that does not get through is a failure, so the caller loads the career");
    sees();
    answers = false;
    l.page_free(false, 21);
    l.set_free_wait(0, 0);
    goes_in();
    expect(a.called && a.status.code == Code::unavailable && in_db == today, "a page that stays open ends the wait");
    l.set_free_wait(0, 60000);
    goes_in(22);
    l.closed(22);
    game_queue().drain();
    expect(a.called && a.status.code == Code::busy && in_db == today, "so does the connection that asked");
    w.put(events + uintptr_t{0x248}, uintptr_t{1});
    l.page_free(true, 21);
    answers = true;
    goes_in();
    expect(a.called && a.status.code == Code::unavailable && in_db == today, "another career's event manager is told nothing");
    in_db = mine;
    order.clear();
    p.fns[at(all, "career.slots.start_game")] = [&](uintptr_t, uintptr_t, uintptr_t) { return uintptr_t(0); };
    l.set_settle(0, 0, 0, 60000, 0);
    plays(fifth);
    expect(autosave() == 0, "the career a received day went into is held for as long as it is in the game");
    receive(db_image);
    wait();
    expect(a.called && a.status.code == Code::failed && autosave() == 0 && !ev.has(FAILED),
           "a load over it that does not arrive gives it no autosaves and is not told as the player's own career");
    opens(menu);
    l.on_engine_tick();
    plays(fifth);
    expect(autosave() == 1, "the player's own career after the main menu has its autosaves");
    receive(db_image);
    expect(!a.called && autosave() == 0, "a load that does not arrive");
    wait();
    expect(a.called && a.status.code == Code::failed && autosave() == 1 && ev.has(FAILED, "true"),
           "ends with the player's own career, its autosaves and a word about it");
    l.set_settle(0, 0);
    p.fns[at(all, "career.slots.start_game")] = checked_start;
    auto export_stage = [&](uintptr_t mode, uint8_t may_save, int32_t bound) {
        w.put(viewport + state::VIEWPORT_WORLD, world);
        w.put(world + state::WORLD_GAME_MODE, mode);
        w.put(handler + career::HANDLER_MAY_SAVE, may_save);
        w.put(handler + career::HANDLER_SAVE_STEP, uintptr_t(0));
        w.put(handler + career::HANDLER_SAVE_STEP + 8, bound);
        auto stage = std::make_shared<ExportStage>();
        a = {};
        l.career_export(a.done(), stage);
        game_queue().drain();
        expect(a.called && a.status.ok() && a.result == in_db, "an export goes out whatever stage it carries");
        return stage_json(*stage);
    };
    w.put(weekend + state::WEEKEND_STAGES + state::STAGES_CURRENT, int32_t{2});
    expect(export_stage(sim_mode, 1, 1) == "{\"stage\":9,\"carried\":true}",
           "an export the game would let the player save carries the weekend's stage");
    expect(export_stage(sim_mode, 0, 1) == "{\"stage\":9,\"carried\":false}",
           "on another screen it says it does not, and which stage the game is in");
    expect(has(export_stage(sim_mode, 1, 0), "\"carried\":false"), "nor without the game's step before a save");
    expect(export_stage(mgmt, 1, 1) == "null", "in the career there is no stage");
    expect(stage_json({}).empty(), "a game whose state does not read says nothing");
    expect(l.import_file(db_image, a.done(), {"..", false}).code == Code::refused &&
               l.career_import(db_image, SWOFTY_F1M_IMPORT_LIVE, a.done(), {"..", false}).code == Code::refused,
           "a career that is not an id is refused");
    // An addon's import: the player's career is backed up first, and the game autosaves the new one.
    {
        check::TempDir store("f1m-addon-backups");
        uint64_t room_left = uint64_t{1} << 40;
        auto kept = [&] {
            std::vector<std::string> names;
            for (const auto &e : std::filesystem::directory_iterator(store.path))
                names.push_back(e.path().filename().string());
            std::sort(names.begin(), names.end());
            return names;
        };
        auto holds = [&](std::string_view kind, const std::string &career, const std::string &stream) {
            for (const auto &name : kept())
                if (has(name, kind) && check::read(store.path / name) == career_save(career, career == "OWN" ? 30 : 90, stream))
                    return true;
            return false;
        };
        const std::string running_id(32, 'B');
        const uintptr_t name_at = name_holder + career::NAME_STRING;
        const std::u16string running_name(running_id.begin(), running_id.end());
        const size_t name_bytes = (running_name.size() + 1) * 2;
        uintptr_t name_data = 0;
        p.get(name_at, &name_data);
        if (name_data)
            p.fns[at(all, "ue.fmemory_free")](name_data, 0, 0);
        name_data = p.fns[at(all, "ue.fmemory_malloc")](name_bytes, 0, 0);
        std::memcpy(reinterpret_cast<void *>(name_data), running_name.c_str(), name_bytes);
        w.put(name_at, name_data);
        w.put(name_at + 8, static_cast<int32_t>(running_name.size() + 1));
        w.put(handler + career::HANDLER_SAVE_STEP + 8, int32_t{0});
        const char *NO_BACKUP = "career.no_backup";
        const ImportAs by_addon{{}, false, "hub.addon"};
        l.set_settle(0, 0);
        l.set_backups(store.path, [&](const std::filesystem::path &) { return room_left; });
        p.fns[at(all, "career.slots.start_game")] = [&](uintptr_t, uintptr_t, uintptr_t) {
            order.push_back("start " + loaded);
            return uintptr_t(0);
        };
        auto live = [&](ImportAs as) {
            a = {};
            l.career_import(db_image, SWOFTY_F1M_IMPORT_LIVE, a.done(), std::move(as));
            game_queue().drain();
        };
        opens(menu);
        l.on_engine_tick();
        plays(fifth);
        live({});
        expect(a.called && a.status.ok() && kept().empty() && autosave() == 0,
               "a room's import makes no backup and holds autosaves as before");
        opens(menu);
        l.on_engine_tick();
        plays(fifth);

        room_left = 1000;
        ev.got.clear();
        live(by_addon);
        expect(a.called && a.status.code == Code::failed && has(a.status.reason, "was not replaced") &&
                   has(a.status.reason, "free space") && in_db == mine && kept().empty(),
               "without room on the disk nothing is replaced, and the addon gets the reason");
        expect(ev.has(NO_BACKUP, "hub.addon"), "the player is told which addon it was");
        ev.got.clear();
        live(by_addon);
        expect(!a.status.ok() && !ev.has(NO_BACKUP), "but once, not on every try");
        order.clear();
        receive(db_image, by_addon);
        expect(a.called && !a.status.ok() && order.empty() && in_db == mine, "a load through the game is refused as well");
        room_left = uint64_t{1} << 40;

        live(by_addon);
        expect(a.called && a.status.ok() && in_db == db_image && kept().size() == 2 &&
                   holds("-before-addon-first-hub.addon.sav", running_id, mine) &&
                   holds("-before-addon-career-hub.addon.sav", "OWN", "the player's own"),
               "the career that runs and the autosave of another one are backed up, whole");
        l.on_engine_tick();
        expect(autosave() == 1, "the game's autosave stays on after an addon's import");
        in_db = mine;
        live({running_id, true, "hub.addon"});
        expect(a.called && a.status.ok() && kept().size() == 3 && holds("-before-addon-again-", running_id, mine) &&
                   autosave() == 1,
               "an import that says the career is the player's own is backed up too, and the same autosave not twice");

        in_db = mine;
        receive(db_image, by_addon);
        expect(!a.called && order == std::vector<std::string>{"start swofty_mp-reload"} && kept().size() == 4 && autosave() == 1,
               "a load through the game is backed up and holds no autosaves");
        const std::string imported = career_save("NEW", 90, "saved by the game's load");
        put_file(auto_file, imported);
        finish(fifth);
        l.on_engine_tick();
        expect(check::read(auto_file) == imported && !std::filesystem::exists(keep_file) && autosave() == 1,
               "the game's autosave of the new career stays for Continue");

        in_db = game_db;
        receive(game_db, by_addon);
        expect(a.called && a.status.ok() && has(a.result, "\"loaded\":false") && kept().size() == 4 && autosave() == 1,
               "the career that is in already replaces nothing: no backup, no hold");
        in_db = mine;

        auto loads_own = [&](const std::string &addon) {
            order.clear();
            a = {};
            const Status st = l.load_slot("base", a.done(), 0, addon);
            game_queue().drain();
            return st;
        };
        loads_own("hub.addon");
        expect(a.called && a.status.code == Code::refused && order.empty() && kept().size() == 4,
               "a slot the addon never saved is refused before anything is backed up");
        const std::string addon_slot = slot_for("base", "hub.addon");
        put_file(dir.path / "SaveGames" / (addon_slot + ".sav"), "the addon's own");
        loads_own("other.addon");
        expect(a.called && a.status.code == Code::refused && order.empty(), "another addon does not reach that slot");
        w.put(cust + state::CUSTOMISATION_SAVE_HANDLER, uintptr_t(0));
        loads_own("hub.addon");
        expect(a.called && a.status.code == Code::busy && order.empty() && kept().size() == 4,
               "while the career that runs can't be read, nothing is loaded over it");
        w.put(cust + state::CUSTOMISATION_SAVE_HANDLER, handler);
        loads_own("hub.addon");
        expect(!a.called && order == std::vector<std::string>{"start " + addon_slot} && kept().size() == 6,
               "loading it backs up the career that runs, and the autosave that is another career's");
        finish(save);
        for (const char *name : {"mp-reload", "mp-base"})
            expect(l.load_slot(name, a.done(), 0, "hub.addon").code == Code::refused &&
                       l.save_slot(name, a.done(), "hub.addon").code == Code::refused,
                   "an addon gets none of the rooms' slot names");
        l.set_backups({});
        ev.got.clear();
        live(by_addon);
        expect(a.called && a.status.code == Code::unavailable && in_db == mine && ev.has(NO_BACKUP),
               "with no folder for backups nothing is replaced");

        l.set_backups(store.path, [&](const std::filesystem::path &) { return room_left; });
        const size_t before = kept().size();
        p.fns[at(all, "career.table_notice")] = [](uintptr_t, uintptr_t, uintptr_t) { return uintptr_t(0); };
        w.put(events + uintptr_t{0x248}, db);
        l.set_free_wait(0, 60000);
        sees();
        a = {};
        l.import_in_place(tomorrow, a.done(), by_addon, "Hub", 21);
        game_queue().drain();
        l.on_engine_tick();
        answer();
        answer();
        expect(a.called && a.status.ok() && in_db == tomorrow && kept().size() > before && holds("", running_id, today) &&
                   autosave() == 1,
               "a day an addon puts in in place is backed up first as well");
        p.get(name_at, &name_data);
        p.fns[at(all, "ue.fmemory_free")](name_data, 0, 0);
        w.put(name_at, uintptr_t(0));
        w.put(name_at + 8, int32_t{0});
        in_db = mine;
    }
    w.put(world + state::WORLD_GAME_MODE, menu);
    w.put(viewport + state::VIEWPORT_WORLD, world);
    a = {};
    l.import_file(db_image, a.done());
    game_queue().drain();
    expect(a.called && a.status.code == Code::refused, "no career to replace in the main menu");
    w.put(world + state::WORLD_GAME_MODE, mgmt);
    l.set_saved_dir({});
    expect(l.import_file(db_image, a.done()).code == Code::unavailable, "without the game's save folder it is unavailable");
    Answer adv;
    Status after = l.flow_advance_to(45341, adv.done());
    expect(after.code != Code::refused, "after a load the flow counts days from the loaded career, not the last day that ended");
    game_queue().drain();
    {
        const uintptr_t is_advancing = at(all, "career.flow.is_advancing"), advance_days = at(all, "career.flow.advance_days");
        int left = 0, runs = 0;
        p.fns[is_advancing] = [&](uintptr_t, uintptr_t, uintptr_t) { return uintptr_t(left > 0); };
        p.fns[advance_days] = [&](uintptr_t, uintptr_t, uintptr_t) {
            runs++;
            left = 1;
            return uintptr_t(0);
        };
        std::vector<uint8_t> view(0x40, 0);
        std::memcpy(view.data() + 0x38, &events, 8);
        p.allow(view.data(), view.size());
        l.on_advance_pressed(reinterpret_cast<uintptr_t>(view.data()));
        auto advance = [&](bool after_save) {
            adv = {};
            l.flow_advance(adv.done(), after_save);
            game_queue().drain();
            return adv.called && adv.status.code == Code::busy && has(adv.status.reason, "saving");
        };
        auto stop = [&] {
            left = 0;
            l.on_engine_tick();
        };
        auto said = [&](const char *what) {
            return std::count_if(lines.begin(), lines.end(), [&](const std::string &x) { return has(x, what); });
        };
        w.put(handler + career::HANDLER_AUTOSAVE, uint8_t{1});
        w.put(handler + career::HANDLER_AUTOSAVE_REQUESTS, int32_t{0});
        w.put(handler + career::HANDLER_SAVE_STATE, career::SAVE_STATE_AUTOSAVE);
        check::pass_time(600);
        l.on_engine_tick();
        expect(advance(true) && runs == 0, "no day starts while the game writes its autosave");
        check::pass_time(500);
        expect(advance(true) && runs == 0 && said("no day starts after day") == 1, "nor at the next try, said once in the log");
        check::pass_time(700);
        w.put(handler + career::HANDLER_SAVE_STATE, uint8_t{0});
        l.on_engine_tick();
        expect(said("the game saved its autosave in 1200 ms") == 1, "the log says how long the save took");
        expect(!advance(true) && runs == 1 && said("days start 1200 ms after the first of 2 tries") == 1,
               "the days start once it is written, and the log says how long they waited");
        stop();
        w.put(handler + career::HANDLER_AUTOSAVE_REQUESTS, int32_t{1});
        l.on_engine_tick();
        expect(advance(true) && runs == 1, "nor do they while an autosave is asked for and not begun");
        check::pass_time(Live::SAVE_START_MS - 1);
        l.on_engine_tick();
        expect(advance(true) && runs == 1, "up to the limit for one the game does not begin");
        check::pass_time(1);
        l.on_engine_tick();
        expect(!advance(true) && runs == 2 && said("without the autosave the game has not begun in 3000 ms") == 1,
               "at the limit the days start, and the log says so");
        stop();
        expect(!advance(true) && runs == 3, "the same one does not hold the next days again");
        stop();
        w.put(handler + career::HANDLER_SAVE_STATE, career::SAVE_STATE_AUTOSAVE);
        l.on_engine_tick();
        check::pass_time(2 * Live::SAVE_START_MS);
        l.on_engine_tick();
        expect(advance(true) && runs == 3, "one the game writes holds them past that limit");
        w.put(handler + career::HANDLER_SAVE_STATE, uint8_t{0});
        expect(advance(true) && runs == 3, "and the next one asked for has the whole limit again");
        w.put(handler + career::HANDLER_AUTOSAVE, uint8_t{0});
        expect(!advance(true) && runs == 4, "one that is never written, with autosaves off, holds nothing");
        stop();
        w.put(handler + career::HANDLER_SAVE_STATE, career::SAVE_STATE_SLOT);
        expect(!advance(false) && runs == 5, "a caller that does not ask gets its days as before");
        stop();
        w.put(handler + career::HANDLER_SAVE_STATE, uint8_t{0});
        w.put(handler + career::HANDLER_AUTOSAVE_REQUESTS, int32_t{0});
        p.fns.erase(is_advancing);
        p.fns.erase(advance_days);
    }
    game_queue().set_available(false, "engine.tick");
    // A guest whose session shows the host's race, with the whole core and the game's own order of events.
    Live guest;
    guest.set_settle(0, 0);
    auto writes = table();
    guest.start(&p, all, writes, ev.emit(), [&](const std::string &x) { lines.push_back(x); }, "Steam 1.11.0");
    guest.set_saved_dir(dir.path);
    auto set_autosave = [&](uintptr_t h, uint8_t on) { w.put(h + career::HANDLER_AUTOSAVE, on); };
    Fake host_game;
    std::vector<std::unique_ptr<SimImage>> sims;
    auto shows_host = [&] {
        auto &host = *sims.emplace_back(std::make_unique<SimImage>(host_game, 20));
        auto &own = *sims.emplace_back(std::make_unique<SimImage>(p, 20));
        own.commit(1, 0, 1);
        own.commit(2, 0, 2);
        for (unsigned n = 39; n <= 42; n++)
            host.commit(n, 0, uint8_t(n), 40000);
        w.put(viewport + state::VIEWPORT_WORLD, world);
        w.put(world + state::WORLD_GAME_MODE, sim_mode);
        w.put(handler + career::HANDLER_SAVE, save);
        set_autosave(handler, 1);
        guest.on_engine_tick();
        w.put(own.at() + ue::OBJ_CLASS, c_sim);
        w.put(sim_mode + state::SIM_MODE_SIM, own.at());
        guest.on_race_tick(own.at());
        guest.puppet(true);
        a = {};
        guest.apply(recorded_frame(host), a.done());
        guest.on_engine_tick();
        guest.on_sim_step(own.at());
        guest.on_engine_tick();
        expect(a.called && a.status.ok() && guest.puppeted() && autosave() == 0, "a guest's game that shows the host's race");
    };
    shows_host();
    w.put(world + state::WORLD_GAME_MODE, uintptr_t(0));
    set_autosave(handler, 1);
    guest.on_engine_tick();
    expect(autosave() == 0, "the hold goes on while the game has no way to its save handler but the last one still lives");
    std::memset(both.data(), 0, sizeof handler);
    set_autosave(handler, 1);
    guest.on_engine_tick();
    expect(autosave() == 1, "a save handler the game has thrown away is not written");
    std::memcpy(both.data(), &handler, sizeof handler);
    w.put(world + state::WORLD_GAME_MODE, sim_mode);
    guest.on_engine_tick();
    expect(autosave() == 0, "and the hold is there when it has one again");
    arrives(third, sim_mode);
    bool stays = true;
    for (int i = 0; i < 3; i++) {
        guest.on_engine_tick();
        stays = stays && autosave() == 1;
    }
    expect(stays, "the player's own career loaded over the session has autosaves, though the old session is not gone yet");

    shows_host();
    put_file(auto_file, own_auto);
    in_db = mine;
    a = {};
    guest.import_file(db_image, a.done(), {std::string(32, 'B'), false});
    game_queue().drain();
    bool off = !a.called && autosave() == 0;
    guest.on_engine_tick();
    off = off && autosave() == 0;
    arrives(third, sim_mode);
    for (int i = 0; i < 6; i++) {
        guest.on_engine_tick();
        off = off && autosave() == 0;
        check::pass_time(120);
    }
    expect(off && a.called && a.status.ok(), "the host's career loads over it without one tick that has autosaves on");
    uintptr_t handler2 = w.obj(0x250, c_handler, "SaveGameHandler_1"), fourth = w.obj(0x290, 0, "CareerSaveGame_4");
    p.allow(reinterpret_cast<void *>(handler2), 0x250);
    p.allow(reinterpret_cast<void *>(fourth), 0x290);
    w.put(reinterpret_cast<uintptr_t>(w.pool.data()) + ue::POOL_CURSOR, w.cursor);
    w.put(handler2 + state::SAVE_HANDLER_DB, db);
    w.put(handler2 + career::HANDLER_SAVE, fourth);
    set_autosave(handler2, 1);
    set_autosave(handler, 1);
    w.put(cust + state::CUSTOMISATION_SAVE_HANDLER, handler2);
    auto second_on = [&] {
        uint8_t on = 9;
        p.get(handler2 + career::HANDLER_AUTOSAVE, &on);
        return on;
    };
    guest.on_engine_tick();
    expect(second_on() == 0 && autosave() == 1, "a new save handler during the hold is held, and the old one is not written");
    w.put(handler2 + career::HANDLER_SAVE, save);
    set_autosave(handler2, 1);
    guest.on_engine_tick();
    guest.on_engine_tick();
    expect(second_on() == 1, "until the player's own next career");
    game_queue().set_available(false, "engine.tick");
}

static void puppet_apply()
{
    using namespace f1m;
    using namespace f1m::recording;
    PuppetRig r;
    Fake hp;
    SimImage host(hp, 20), guest(r.p, 20);
    guest.commit(1, 500000, 0x01);
    guest.commit(2, 500000, 0x02);
    // A frame repeats the second before its own, so these are at the start too.
    host.commit(39, 0, 0x39, 100);
    host.commit(40, 0, 0x40, 150);
    uint8_t *actor = host.actors[3].data() + cardata::CAR_DATA;
    float best = 80.25f;
    std::memcpy(actor + cardata::BEST_LAP, &best, 4);
    std::string result;

    expect(r.apply("{}").code == Code::refused, "apply is refused until puppet begin");
    r.tick(guest.at());
    expect(r.ev.has(SWOFTY_F1M_EVENT_RACE_TICK) && !r.ev.has(SWOFTY_F1M_EVENT_RACE_TICK, "\"recording\"") &&
               r.l.on_sim_step(guest.at()),
           "a race no room follows records nothing");
    r.control(4);
    guest.commit(3, 500000, 0x03);
    r.tick(guest.at());
    expect(r.ev.has(SWOFTY_F1M_EVENT_RACE_TICK, "\"recording\":{"), "a host's sends its finished seconds");
    r.ev.got.clear();
    r.l.puppet(true);
    expect(r.l.on_sim_step(guest.at()), "with nothing from the host this game's own race goes on");
    expect(r.apply(frame_json(hp, host.at(), {}, {})).code == Code::refused, "a frame with no recording is refused");
    const auto untouched = guest.sim;
    const auto untouched_poses = guest.poses;
    std::string frame = recorded_frame(host);
    std::string bad = frame;
    bad.replace(bad.find("\"car_count\":20"), 14, "\"car_count\":19");
    expect(r.apply(bad).code == Code::refused, "a frame of another car count is refused");
    auto swapped = [&](const std::string &from, const std::string &to) {
        std::string f = frame;
        f.replace(f.find(from), from.size(), to);
        return r.apply(f);
    };
    expect(has(swapped("\"track\":12", "\"track\":13").reason, "another track"), "a frame of another track is refused");
    expect(has(swapped("\"segments\":120", "\"segments\":121").reason, "laid out differently"),
           "a frame of the same track laid out differently is refused");
    expect(has(swapped("\"build\":\"1.11.0\"", "\"build\":\"1.10.0\"").reason, "another version (1.10.0"),
           "a frame of another version of the game is refused, and says which");
    auto weather_as = [&](const std::string &value) {
        std::string f = frame;
        size_t from = f.find("\"weather\":\"") + 11;
        f.replace(from, f.find('"', from) - from, value);
        return r.apply(f).code == Code::refused;
    };
    std::array<uint8_t, WEATHER_STRIDE> sky{};
    sky[WEATHER_STATE] = 0x21;
    expect(weather_as("AAAA") && weather_as(ws::base64(sky.data(), sky.size())),
           "weather of another size, or in a state the game does not have, is refused");
    sky[WEATHER_STATE] = 4;
    sky[2] = 0x80;
    sky[3] = 0x7f;
    expect(weather_as(ws::base64(sky.data(), sky.size())), "and so is a temperature that is not finite");
    bad = frame;
    bad.replace(bad.find("\"data\":\"") + 8, 8, "AAAAAAAA");
    expect(r.apply(bad).code == Code::refused, "a frame with a bad second is refused");
    expect(r.l.on_sim_step(guest.at()) && guest.sim == untouched && guest.poses == untouched_poses,
           "what is refused writes nothing and leaves the race running");

    host.commit(41, 0, 0x41, 200);
    expect(r.apply(recorded_frame(host)).ok() && r.l.on_sim_step(guest.at()),
           "in a race the guest's own start runs until a host car is 300 m into a lap");
    host.rain = 0.75f;
    host.commit(42, 0, 0x42);
    frame = recorded_frame(host);
    expect(r.apply(frame, &result).ok() && has(result, "\"seconds\":1") && has(result, "\"attached\":false"),
           "apply takes the host's new second");
    expect(r.apply(frame, &result).ok() && has(result, "\"seconds\":0"), "the same frame again takes nothing");
    guest.task[TASK_PENDING] = 1;
    expect(r.l.on_sim_step(guest.at()) && guest.sim == untouched, "nothing is written while the sim's task runs");
    guest.task[TASK_PENDING] = 0;
    SimImage other(r.p, 20);
    other.commit(1, 0, 0);
    expect(r.l.on_sim_step(other.at()), "a sim that has not ticked yet makes its own first step");
    r.p.thread = 8;
    expect(r.l.on_sim_step(guest.at()) && guest.sim == untouched, "another thread's step is the game's own");
    r.p.thread = 7;

    r.p.fns[at(r.rows, "race.puppet.records_grow")] = [](uintptr_t, uintptr_t, uintptr_t) { return uintptr_t(0); };
    expect(!r.l.on_sim_step(guest.at()), "once the host is under way its seconds go in and the game's own step is skipped");
    expect(guest.get<float>(PUBLISHED) == 42 && guest.get<float>(NEXT) == 42 && guest.get<float>(CLOCK) == 39 &&
               guest.get<int32_t>(ROW_NUM) == 43 && guest.get<int32_t>(TIMELINE_NUM) == 43,
           "the published second and the row counts are as the game's commit leaves them, the clock at the first second shown");
    bool same = true, record = true;
    for (unsigned f = 41 * FPS; f < 42 * FPS; f++)
        for (unsigned i = 0; i < 20; i++) {
            same = same && std::fabs(guest.x(f, i) - host.x(f, i)) < 0.1f &&
                   guest.pose_field<uint32_t>(f, i, POSE_BITS) == host.pose_field<uint32_t>(f, i, POSE_BITS) &&
                   guest.pose_field<uint16_t>(f, i, POSE_RPM) == 9000 && guest.pose_field<float>(f, i, 0xc) > 0.999f;
            record = record && !std::memcmp(guest.record_of(f, i), host.record_of(f, i), RECORD_SIZE);
        }
    expect(same, "every pose of the second is the host's, the frames between its samples too");
    expect(record, "each pose names a record that holds the host's");
    expect(!std::memcmp(&guest.sim[ROWS + 42 * ROW_SECOND], &host.sim[ROWS + 42 * ROW_SECOND], 20 * ROW_STRIDE) &&
               !std::memcmp(&guest.sim[ROWS + 40 * ROW_SECOND], &host.sim[ROWS + 40 * ROW_SECOND], 20 * ROW_STRIDE) &&
               !std::memcmp(&guest.sim[ROWS + 39 * ROW_SECOND], &host.sim[ROWS + 40 * ROW_SECOND], 20 * ROW_STRIDE) &&
               guest.get<int32_t>(ROWS + 42 * ROW_SECOND + 0x528) == 22 && guest.sim[TIMELINE + 42 * TIMELINE_STRIDE] == 0x42,
           "the per-second rows are the host's, and the clock's own second has rows to read");
    auto same_weather = [&](unsigned n, unsigned of) {
        return !std::memcmp(&guest.sim[WEATHER + n * WEATHER_STRIDE], &host.sim[WEATHER + of * WEATHER_STRIDE], WEATHER_STRIDE);
    };
    expect(guest.get<int32_t>(WEATHER_NUM) == 43 && same_weather(39, 40) && same_weather(40, 40) && same_weather(41, 41) &&
               same_weather(42, 42),
           "each second has the host's weather, the clock's own second that of the first shown");
    expect(guest.get<float>(WEATHER + 41 * WEATHER_STRIDE) == 0 && guest.get<float>(WEATHER + 42 * WEATHER_STRIDE) == 0.75f,
           "and when it starts to rain on the host, it does on a guest whose own session was dry");
    expect(guest.car<uint8_t>(19, CAR_PLACE) == 0 && guest.car<uint8_t>(0, CAR_PLACE) == 19 &&
               guest.car<int32_t>(0, CAR_LAP) == 7 && guest.sim[ORDER] == 19 &&
               guest.get<uintptr_t>(ORDER_CARS) == car_block(guest.at(), 19) && guest.sim[TYRE_ROWS] == 0x42,
           "the standing, laps, race order and tyre rows are the host's");
    expect(guest.car<uint8_t>(0, CAR_RUN) == 2 && guest.car<uint8_t>(0, CAR_RUN + 1) == 6 &&
               guest.car<uint8_t>(1, CAR_RUN) == 1 && guest.get<int32_t>(RUNNING) == 19 &&
               guest.get<uint32_t>(sim::FLAGS) == 0x42,
           "a car that is out, how many still run and the session's flags are the host's");
    expect(has(r.feed(), "\"state\":\"showing\"") && r.ev.has(SWOFTY_F1M_EVENT_RACE_PUPPET_FEED, "\"showing\""),
           "the feed says the host's race is shown, by call and by event");

    expect(!r.l.on_sim_step(guest.at()) && guest.get<float>(PUBLISHED) == 42, "with no new second the guest waits");
    int32_t records = guest.record_count(0);
    host.commit(43, 0, 0x43);
    r.apply(recorded_frame(host));
    r.l.on_sim_step(guest.at());
    expect(guest.get<float>(PUBLISHED) == 43 && guest.get<float>(CLOCK) == 39 && guest.record_count(0) == records + 1,
           "the next second follows on without moving the clock");
    host.commit(44, 0, 0x44);
    recorded_frame(host);
    host.commit(45, 0, 0x45);
    recorded_frame(host);
    host.commit(46, 0, 0x46);
    r.apply(recorded_frame(host));
    r.l.on_sim_step(guest.at());
    r.l.on_sim_step(guest.at());
    float mid = guest.x(43 * FPS + 15, 5), want = host.x(43 * FPS + 15, 5);
    expect(guest.get<float>(PUBLISHED) == 46 && std::fabs(mid - want) < 40,
           "over seconds that never came the cars are drawn moving");

    auto shown = guest.actors[3].data();
    r.l.on_car_updated(reinterpret_cast<uintptr_t>(shown));
    float got = 0;
    std::memcpy(&got, shown + cardata::CAR_DATA + cardata::BEST_LAP, 4);
    expect(got == 80.25f, "the lap times, which the recording does not hold, are laid over the car's data");
    r.ev.got.clear();
    r.tick(guest.at());
    expect(!r.ev.has(SWOFTY_F1M_EVENT_RACE_TICK, "\"recording\""), "a puppet does not send the host's seconds on");

    // The leader's flag, the seconds after it, and the session's end.
    host.put(sim::SESSION_TYPE, uint8_t(3));
    host.commit(47, 0, 0x47);
    r.apply(recorded_frame(host));
    r.l.on_sim_step(guest.at());
    host.put(sim::SESSION_TYPE, uint8_t(5));
    host.commit(48, 0, 0x48);
    r.apply(recorded_frame(host));
    r.l.puppet(false);
    r.tick(guest.at());
    expect(!r.l.on_sim_step(guest.at()) && guest.get<float>(PUBLISHED) == 48, "a second that came before the end still goes in");
    const auto last = guest.sim;
    const auto last_poses = guest.poses;
    for (int i = 0; i < 3; i++) {
        r.tick(guest.at());
        expect(!r.l.on_sim_step(guest.at()), "after the end the guest's own race never goes on");
    }
    expect(guest.sim == last && guest.poses == last_poses, "it stands on the host's last second, its clock where it was");
    expect(has(r.feed(), "\"state\":\"finished\"") && has(r.feed(), "\"host_state\":5") && r.l.puppeted(),
           "and the feed says the host's session is over");
    expect(r.apply(frame).code == Code::refused, "nothing is taken after the end");
}

// A guest at the host's playback rate for half a minute of the player's own time. Its link stands still for a while and
// then brings what it held, and its game may draw slowly or stop for a moment every few seconds.
static void puppet_pace()
{
    using namespace f1m;
    using namespace f1m::recording;
    struct Case {
        float rate, fps, stall, hitch;
    };
    for (const Case &c : {Case{1, 60, 3, 0}, Case{8, 60, 1.5f, 0}, Case{8, 15, 1.5f, 0}, Case{8, 60, 1.5f, 0.25f},
                          Case{16, 60, 1.5f, 0.25f}, Case{16, 30, 1.5f, 0}, Case{16, 20, 1.5f, 0}}) {
        PuppetRig r;
        Fake hp;
        SimImage host(hp, 20, 1000), guest(r.p, 20, 1000);
        guest.commit(1, 0, 1);
        r.tick(guest.at());
        r.l.puppet(true);
        guest.put(r.p.layout.rate, c.rate);
        r.p.fns[at(r.rows, "race.cmd.set_playback_rate")] = [](uintptr_t, uintptr_t, uintptr_t) { return uintptr_t(0); };
        host.put(hp.layout.rate, c.rate);
        constexpr unsigned FROM = 50;
        constexpr float STALL_AT = 5;
        std::vector<std::string> waiting;
        float most = 0, lead = 0, settled = 0, trails = 0, hitch_at = 4;
        unsigned next = FROM;
        bool every = true;
        for (float time = 0; time < 30;) {
            float frame = 1 / c.fps;
            if (c.hitch > 0 && time > hitch_at) {
                frame = c.hitch;
                hitch_at += 4;
            }
            time += frame;
            const float sent = float(FROM) + time * c.rate;
            for (; float(next) <= sent; next++) {
                host.commit(next, 0, uint8_t(next), 40000);
                waiting.push_back(recorded_frame(host));
            }
            if (time < STALL_AT || time > STALL_AT + c.stall) {
                for (const auto &f : waiting)
                    every = every && r.apply(f).ok();
                waiting.clear();
            }
            // The game's own Tick: the clock up to the last second, then the step for the next one.
            const float published = guest.get<float>(PUBLISHED);
            const float clock =
                std::min(guest.get<float>(CLOCK) + r.l.race_delta(guest.at(), frame * c.rate), published - 1.0f / 30);
            guest.put(CLOCK, clock);
            if (guest.get<float>(NEXT) - clock < 0.5f)
                r.l.on_sim_step(guest.at());
            r.tick(guest.at());
            r.ev.got.clear();
            const float now = guest.get<float>(PUBLISHED);
            if (published < float(FROM))
                continue;
            most = std::max(most, now - published);
            lead = std::max(lead, now - guest.get<float>(CLOCK));
            trails = sent - guest.get<float>(CLOCK);
            if (time < STALL_AT + c.stall + 2)
                settled = trails;
        }
        const std::string game_at = "at " + std::to_string(int(c.rate)) + "x and " + std::to_string(int(c.fps)) + " fps" +
                                    (c.hitch > 0 ? " with hitches " : " ");
        expect(every, (game_at + "every frame is taken").c_str());
        expect(settled > 2, (game_at + "a guest is behind once its link stood still").c_str());
        expect(trails < std::min(settled + 1, 3 + 1.5f * c.rate), (game_at + "it catches up again").c_str());
        expect(most <= 1 + c.rate / 4, (game_at + "its race does not come in lumps").c_str());
        expect(lead <= 2 + c.rate / 4, (game_at + "the standing never runs far ahead of the cars").c_str());
    }
    for (float rate : {1.0f, 16.0f}) {
        PuppetRig r;
        Fake hp;
        SimImage host(hp, 20, 400), guest(r.p, 20, 400);
        guest.commit(1, 0, 1);
        r.tick(guest.at());
        r.l.puppet(true);
        guest.put(r.p.layout.rate, rate);
        host.commit(50, 0, 1, 40000);
        r.apply(recorded_frame(host));
        r.l.on_sim_step(guest.at());
        const unsigned last = 51 + unsigned(Puppet::most_late(rate)), lands = last - Puppet::lands_behind(rate);
        for (unsigned n = 51; n <= last; n++) {
            host.commit(n, 0, 1, 40000);
            r.apply(recorded_frame(host));
        }
        guest.put(CLOCK, 49.6f);
        r.l.on_sim_step(guest.at());
        expect(guest.get<float>(PUBLISHED) == float(last) && guest.get<float>(CLOCK) == float(lands),
               "a guest too far behind jumps to the host's newest second, its clock too");
    }
}

// A host and a guest of one room, each second of both played frame by frame: the host's session clock, what it sends
// with the link's delay, and the guest's game with its own pause layer.
struct RoomClock {
    static constexpr float FRAME = 1.0f / 60;
    PuppetRig r;
    Fake hp;
    SimImage host, guest;
    std::vector<uint8_t> screen = std::vector<uint8_t>(0x60, 0);
    // The game's time-scale map: every pause layer in one bucket, a scale of -1 for none.
    struct Layer {
        uint8_t layer = 0;
        float scale = -1;
        uint32_t on = 0;
        int32_t next = -1, bucket = 0;
    };
    std::array<Layer, f1m::PAUSE_LAYERS> layers;
    float rate, clock = 50, delay = 0.06f, time = 0, guest_rate = 1;
    // How far past the host's clock its seconds are out.
    float out = 1.5f;
    unsigned next = 51, jitter = 0;
    bool stands = false, every = true;
    // Of the seconds the host makes, one in `carried` gets through, and none before `dead_until`. The newest one waits,
    // and goes out before a stand does.
    unsigned carried = 1;
    std::string waits;
    float dead_until = 0;
    // What happens in the host's race, by its second.
    std::map<unsigned, std::string> happened;
    struct Sent {
        float at;
        std::string frame, stand;
    };
    std::deque<Sent> link;
    // Per frame of the guest's game: the furthest it moved on, for its own time, and back.
    float fastest = 0, back = 0;
    explicit RoomClock(float x) : host(hp, 20, 1500), guest(r.p, 20, 1500), rate(x)
    {
        using namespace f1m;
        using namespace f1m::recording;
        guest.commit(1, 0, 1);
        for (uint8_t i = 0; i < PAUSE_LAYERS; i++) {
            layers[i].layer = i;
            layers[i].next = i + 1 < PAUSE_LAYERS ? i + 1 : -1;
        }
        r.p.allow(layers.data(), sizeof layers);
        const uintptr_t map = r.p.layout.rate - LAYERS_BEFORE_RATE;
        guest.put(map, reinterpret_cast<uintptr_t>(layers.data()));
        guest.put(map + 0x8, int32_t(PAUSE_LAYERS));
        guest.put(map + 0x48, int32_t(1));
        const uintptr_t shown_in = guest.at();
        std::memcpy(screen.data() + sim::HANDLER_SIM, &shown_in, sizeof shown_in);
        r.p.allow(screen.data(), screen.size());
        r.l.on_registrar(SimImage::address(screen));
        r.p.fns[at(r.rows, "race.cmd.set_playback_rate")] = [this](uintptr_t, uintptr_t, uintptr_t) {
            guest_rate = r.p.last_float;
            return uintptr_t(0);
        };
        r.p.fns[at(r.rows, "race.cmd.sim_pause")] = [this](uintptr_t, uintptr_t on, uintptr_t which) {
            if (!on || r.l.on_time_scale_push(static_cast<uint8_t>(which), true, 0))
                set(static_cast<uint8_t>(which), on ? 0.0f : -1.0f, on != 0);
            return uintptr_t(0);
        };
        r.tick(guest.at());
        r.l.puppet(true);
        send_stand();
    }
    void set(uint8_t layer, float scale, bool on)
    {
        layers[layer].scale = scale;
        layers[layer].on = on;
    }
    bool paused() const
    {
        return std::ranges::any_of(layers, [](const Layer &l) { return l.scale == 0; });
    }
    float shown() { return guest.get<float>(f1m::recording::CLOCK); }
    void send(std::string frame, std::string stand)
    {
        // Late by up to a third more, and never before what was sent earlier.
        const float at = time + delay * (1 + float(jitter++ % 5) / 12);
        link.push_back({link.empty() ? at : std::max(at, link.back().at), std::move(frame), std::move(stand)});
    }
    void send_stand()
    {
        if (!waits.empty())
            send(std::exchange(waits, {}), {});
        send({}, stands ? "{\"clock\": " + swofty::json::dump(swofty::json::Value(double(clock))) + "}" : "{\"clock\": null}");
    }
    void hold(bool on)
    {
        stands = on;
        send_stand();
    }
    void frame(const std::function<void(const std::string &, const std::string &)> &heard = {})
    {
        using namespace f1m::recording;
        const auto before_ms = static_cast<int64_t>(time * 1000);
        time += FRAME;
        check::pass_time(static_cast<int64_t>(time * 1000) - before_ms);
        if (!stands)
            clock += FRAME * rate;
        host.put(hp.layout.rate, stands ? 0.0f : rate);
        // As the game's own Tick has it: the next second once the clock is within half a second of the last one's end.
        while (float(next) < clock + out) {
            host.commit(next, 0, uint8_t(next), 40000);
            host.put(CLOCK, clock);
            waits = recorded_frame(host);
            if (const auto it = happened.find(next); it != happened.end())
                waits.insert(waits.size() - 1, ",\"events\":{\"run\":7,\"list\":[" + it->second + "]}");
            if (next % carried == 0)
                send(std::exchange(waits, {}), {});
            next++;
        }
        host.put(CLOCK, clock);
        for (; time >= dead_until && !link.empty() && link.front().at <= time; link.pop_front()) {
            if (link.front().stand.empty())
                every = r.apply(link.front().frame).ok() && every;
            else
                every = r.l.puppet_stand(link.front().stand, [](const f1m::Status &, std::string) {}).ok() && every;
        }
        // The game's own Tick; its world stands while a layer pauses it.
        const float rated = paused() ? 0 : guest_rate, before = shown(), published = guest.get<float>(PUBLISHED);
        guest.put(r.p.layout.rate, rated);
        const float delta = r.l.race_delta(guest.at(), FRAME * rated), from = shown();
        if (delta > 0)
            guest.put(CLOCK, std::max(0.0f, std::min(from + delta, published - 1.0f / 30)));
        guest.put(CLOCK_MAX, std::max(guest.get<float>(CLOCK_MAX), shown()));
        const bool shows = r.l.puppeted() && published >= 50;
        if (guest.get<float>(NEXT) - shown() < 0.5f)
            r.l.on_sim_step(guest.at());
        r.tick(guest.at());
        r.l.on_engine_tick();
        if (heard)
            for (const auto &[event, json] : r.ev.got)
                heard(event, json);
        r.ev.got.clear();
        if (!shows)
            return;
        fastest = std::max(fastest, (shown() - before) / FRAME);
        back = std::max(back, before - shown());
    }
    void run(float seconds)
    {
        for (float to = time + seconds; time < to;)
            frame();
    }
    bool same_picture()
    {
        using namespace f1m::recording;
        const auto at = static_cast<unsigned>(clock * float(FPS)), second = static_cast<unsigned>(clock);
        bool same = shown() == clock && guest.get<float>(PUBLISHED) >= clock && guest.get<float>(CLOCK_MAX) == clock;
        for (unsigned i = 0; i < 20; i++)
            same = same && std::fabs(guest.x(at, i) - host.x(at, i)) < 0.1f;
        for (unsigned n : {second, second + 1})
            same =
                same &&
                !std::memcmp(&guest.sim[WEATHER + n * WEATHER_STRIDE], &host.sim[WEATHER + n * WEATHER_STRIDE], WEATHER_STRIDE) &&
                !std::memcmp(&guest.sim[ROWS + n * ROW_SECOND], &host.sim[ROWS + n * ROW_SECOND], 20 * ROW_STRIDE) &&
                guest.sim[TIMELINE + n * TIMELINE_STRIDE] == host.sim[TIMELINE + n * TIMELINE_STRIDE];
        return same;
    }
};

// A guest's panel shows a car in its garage as in, and one on the road as out, also when the host stands at a second the
// guest has already passed.
static void puppet_pit_state()
{
    using namespace f1m;
    using namespace f1m::recording;
    constexpr unsigned CAR = 12;
    for (float rate : {1.0f, 8.0f, 16.0f}) {
        const std::string at_rate = "at " + std::to_string(int(rate)) + "x ";
        // Until the host's own picture has the car in that state.
        const auto reaches = [&](RoomClock &room, uint8_t pit) {
            room.host.pits[CAR] = pit;
            for (int i = 0; i < 600 && room.host.record_of(static_cast<unsigned>(room.clock * float(FPS)), CAR)[0x31] != pit; i++)
                room.frame();
        };
        const auto stops_past = [&](RoomClock &room, float past) {
            room.guest.put(CLOCK, room.clock + past);
            room.guest.put(CLOCK_MAX, room.clock + past);
            room.hold(true);
            room.run(1.5f);
        };
        RoomClock room(rate);
        room.run(4);
        reaches(room, orders::IN_GARAGE);
        stops_past(room, 0.3f);
        expect(room.shown() == room.clock && room.guest.panel_pit(CAR) == orders::IN_GARAGE,
               (at_rate + "a car that reached its garage as the host stopped is shown in it").c_str());
        room.hold(false);
        room.run(2);
        expect(room.shown() > room.clock - 2 - 1.5f * rate && room.guest.panel_pit(CAR) == orders::IN_GARAGE,
               (at_rate + "and still is as both go on").c_str());
        reaches(room, 0);
        stops_past(room, 0.3f);
        expect(room.guest.panel_pit(CAR) == 0 && room.guest.car<uint8_t>(CAR, CAR_RUN) == 0,
               (at_rate + "one that left it is shown out").c_str());
        room.hold(false);
        room.run(2);

        // The seconds in which it went in never come.
        room.host.pits[CAR] = orders::IN_GARAGE;
        for (float to = room.time + 1; room.time < to; room.frame())
            std::erase_if(room.link, [](const RoomClock::Sent &s) { return s.stand.empty(); });
        room.run(3);
        stops_past(room, 0.2f);
        expect(room.guest.panel_pit(CAR) == orders::IN_GARAGE, (at_rate + "also when those seconds were lost").c_str());

        // As after a rejoin: the car was in its garage before the first second this guest got.
        RoomClock late(rate);
        late.host.pits[CAR] = orders::IN_GARAGE;
        late.run(3);
        stops_past(late, 0.3f);
        expect(late.guest.panel_pit(CAR) == orders::IN_GARAGE, (at_rate + "and for a guest that came later").c_str());
    }
}

// A guest whose link carries only some of the host's seconds, or stops for a while.
static void puppet_near()
{
    using namespace f1m;
    for (unsigned carried : {2u, 3u, 5u}) {
        const std::string of = "with one second of the race in " + std::to_string(carried) + " at 16x ";
        RoomClock room(16);
        room.carried = carried;
        room.run(3);
        float most = 0;
        for (int i = 0; i < 60 * 60; i++) {
            room.frame();
            most = std::max(most, room.clock - room.shown());
        }
        expect(room.every && most <= 32, (of + "a guest is never two seconds behind").c_str());
        room.hold(true);
        room.run(1.1f);
        expect(std::fabs(room.shown() - room.clock) < 0.01f && room.paused(),
               (of + "it stands with the host within a second").c_str());
    }
    for (float rate : {1.0f, 4.0f, 8.0f, 16.0f}) {
        const std::string at_rate = "at " + std::to_string(int(rate)) + "x ";
        RoomClock room(rate);
        room.run(5);
        room.dead_until = room.time + 12;
        room.run(11.5f);
        expect(room.clock - room.shown() > 8 * rate, (at_rate + "a guest whose link stops shows an old race").c_str());
        room.run(1);
        expect(room.clock - room.shown() < recording::Puppet::most_late(rate), (at_rate + "and jumps once it goes on").c_str());
        room.run(10);
        expect(room.clock - room.shown() < 3 + 1.5f * rate && room.every, (at_rate + "where it stays near").c_str());
        // The host stops at different places in one of its seconds.
        for (float runs : {6.0f, 5.7f, 6.2f}) {
            room.dead_until = room.time + 12;
            room.run(runs);
            room.hold(true);
            room.run(13 - runs);
            const std::string after = at_rate + "a pause that waited in the link, after " + std::to_string(runs) + " s, ";
            expect(room.shown() == room.clock, (after + "is there within a second").c_str());
            expect(room.paused(), (after + "shows in the guest's game").c_str());
            expect(room.same_picture(), (after + "has the host's own cars, rows, weather and track").c_str());
            room.hold(false);
            room.run(6);
        }
    }
    RoomClock room(4);
    room.run(5);
    room.r.l.keep_near(false, 9);
    room.dead_until = room.time + 12;
    room.run(13);
    expect(room.clock - room.shown() > 2 * recording::Puppet::most_late(4), "switched off, a guest catches up without a jump");
    room.r.l.closed(9);
    room.run(1);
    expect(room.clock - room.shown() < recording::Puppet::most_late(4), "until the connection that turned it off is gone");
}

// The room's own call for it, by its name and its words, as it comes over the bridge.
static void puppet_near_call()
{
    using namespace f1m;
    // The core's own Live, on a game that is there until its queue has run.
    Fake p(game);
    CapabilityTable t = table();
    live().start(&p, all_rows(), t, [](std::string_view, const std::string &) {}, [](const std::string &) {}, game.build);
    Core core;
    const auto call = [&](const char *args) {
        std::optional<Status> said;
        CoreCalls::run(core, {1, "swofty.mp", "race.puppet", "keep_near", args, 9},
                       [&](const Status &st, const std::string &) { said = st; });
        return said.value_or(Status::failed("no answer"));
    };
    expect(live().keeps_near(), "a guest stays near the host's race from the start");
    for (const char *args : {"null", "{}", "{\"on\": 0}"})
        expect(call(args).code == Code::refused && live().keeps_near(), "keep_near needs its on");
    expect(call("{\"on\": false}").ok() && !live().keeps_near(), "keep_near turns it off");
    expect(call("{\"on\": true}").ok() && live().keeps_near(), "and on again");
    call("{\"on\": false}");
    live().closed(8);
    expect(!live().keeps_near(), "it stays off when another connection closes");
    live().closed(9);
    expect(live().keeps_near(), "and is on again once the one that turned it off is gone");
    game_queue().drain();
}

static void puppet_stand()
{
    using namespace f1m;
    for (float rate : {1.0f, 2.0f, 4.0f, 8.0f, 16.0f}) {
        const std::string at_rate = "at " + std::to_string(int(rate)) + "x ";
        RoomClock room(rate);
        room.run(6);
        room.fastest = room.back = 0;
        // Five pauses in twelve seconds, the shortest over before its answer can be.
        bool same = true, paused = true, went_on = true;
        for (float hold : {1.5f, 0.05f, 1.2f, 0.9f, 2.0f}) {
            room.hold(true);
            room.run(hold);
            if (hold > 1) {
                same = same && room.same_picture();
                paused = paused && room.paused();
            }
            room.hold(false);
            room.run(1.3f);
            went_on = went_on && !room.paused() && room.shown() > room.clock - 2 - 1.5f * rate;
        }
        expect(room.every, (at_rate + "the guest takes all of it").c_str());
        expect(same, (at_rate + "a guest stops on the host's exact clock, with the same cars, rows, weather and track").c_str());
        expect(paused, (at_rate + "and its game shows the pause").c_str());
        expect(went_on, (at_rate + "it goes on with the host").c_str());
        expect(room.fastest <= rate * 2.01f, (at_rate + "without a jump").c_str());
        expect(room.back <= rate * 0.1f, (at_rate + "and hardly ever a step back").c_str());

        room.hold(true);
        room.run(60);
        same = room.same_picture();
        room.hold(false);
        room.fastest = 0;
        room.run(3);
        expect(same && room.fastest <= rate * 2.01f && !room.paused(), (at_rate + "nor after a long stop").c_str());
    }
    // From the fastest to the slowest and back: what the guest has not shown yet still plays at the rate it was made at.
    RoomClock room(16);
    room.delay = 0.8f;
    room.run(6);
    room.fastest = room.back = 0;
    for (float rate : {1.0f, 16.0f, 2.0f, 8.0f, 1.0f}) {
        room.rate = rate;
        room.run(4);
    }
    expect(room.fastest <= 32.2f && room.back == 0, "a change of speed is no jump");
    expect(room.shown() > room.clock - 3.5f && room.guest_rate == 1, "and the guest is as close as before after it");
    room.hold(true);
    room.run(2);
    expect(room.same_picture() && room.paused(), "and stops where the host does");

    // A red flag holds the session and leaves the world running.
    Answer flag;
    room.r.l.puppet_stand("{\"clock\": " + swofty::json::dump(swofty::json::Value(double(room.clock))) + ", \"paused\": false}",
                          flag.done());
    room.run(1);
    expect(flag.status.ok() && room.same_picture() && !room.paused(), "a session can stand without the pause button");

    // The player's own pauses, and a screen's, while the room runs.
    room.hold(false);
    room.run(1.5f);
    room.r.p.fns[at(room.r.rows, "race.cmd.sim_pause")](0, 1, USER_PAUSE);
    expect(!room.paused() && !room.r.l.on_time_scale_push(PAUSE_PIT_OPTIONS_UI, true, 0),
           "nothing on the guest's side stops its picture alone");
    expect(room.r.l.on_time_scale_push(0, true, 4) && room.r.l.on_time_scale_push(6, false, 0),
           "a change of speed and the red flag's own pause go through");
    room.hold(true);
    room.run(2);
    room.r.p.fns[at(room.r.rows, "race.cmd.sim_pause")](0, 0, USER_PAUSE);
    const float stood = room.shown();
    room.run(0.5f);
    expect(room.paused() && room.shown() == stood, "nor does it go on alone");
    // A game that takes no pause is not asked with every frame.
    auto &press = room.r.p.fns[at(room.r.rows, "race.cmd.sim_pause")];
    const auto takes = press;
    unsigned asked = 0;
    press = [&](uintptr_t, uintptr_t, uintptr_t) {
        asked++;
        return uintptr_t(0);
    };
    room.hold(false);
    room.run(2);
    expect(asked >= 2 && asked < 20, "a pause the game does not take is tried now and then");
    press = takes;
    check::pass_time(300);
    room.run(0.1f);
    expect(!room.paused(), "and ends once the game takes it");
    room.hold(true);
    room.run(1);
    room.r.l.puppet(false);
    room.r.l.on_engine_tick();
    expect(!room.paused(), "the pause ends with the room");
    Answer a;
    expect(room.r.l.puppet_stand("{\"clock\": null}", a.done()).code == Code::refused, "stand needs a begun puppet");
    room.r.l.puppet(true);
    expect(room.r.l.puppet_stand("{}", a.done()).code == Code::refused &&
               room.r.l.puppet_stand("{\"clock\": -1}", a.done()).code == Code::refused,
           "and a clock or null");
}

// A guest that has a screen open as its game starts to follow the host's race: that screen's pause goes, whether it was
// there before the race was shown or came before the host was heard, and the race runs under the open screen.
static void puppet_screen_open_before()
{
    using namespace f1m;
    for (uint8_t layer : SCREEN_LAYERS) {
        const std::string named = "layer " + std::to_string(layer) + ": ";
        const auto runs = [&](RoomClock &room) { return !room.paused() && room.shown() > room.clock - 3.5f && room.every; };
        const auto told = [&](RoomClock &room) {
            return std::ranges::count_if(
                room.r.lines, [&](const std::string &line) { return has(line, "(layer " + std::to_string(layer) + ") is off"); });
        };
        RoomClock before(1);
        before.set(layer, 0, true);
        before.run(8);
        expect(runs(before) && told(before) == 1, (named + "a screen's pause from before the race does not hold it").c_str());
        before.hold(true);
        before.run(2);
        expect(before.same_picture() && before.layers[USER_PAUSE].scale == 0, (named + "the host's pause still does").c_str());
        before.set(layer, 0, true);
        before.run(0.5f);
        expect(before.layers[layer].scale == -1 && before.same_picture(), (named + "and stays as such a screen's goes").c_str());

        RoomClock unheard(1);
        unheard.link.clear();
        unheard.run(4);
        const float shown = unheard.shown();
        unheard.set(layer, 0, true);
        unheard.run(1);
        expect(unheard.paused() && unheard.shown() == shown, (named + "without the host's word a screen pauses as ever").c_str());
        unheard.send_stand();
        unheard.run(8);
        expect(runs(unheard) && told(unheard) == 1, (named + "with it that pause goes").c_str());
    }
    // With nothing of the host's to show the session is still the guest's own.
    RoomClock own(1);
    own.set(PAUSE_PIT_OPTIONS_UI, 0, true);
    for (float to = own.time + 3; own.time < to; own.frame())
        std::erase_if(own.link, [](const RoomClock::Sent &s) { return s.stand.empty(); });
    expect(own.paused() && own.every, "a screen pauses a session that the host's can't be shown in yet");
    own.run(8);
    expect(!own.paused() && own.shown() > own.clock - 3.5f, "until it can");
    // The red flag's own pause on the pit options comes without `on`; a message and a replay end by themselves.
    for (const auto &[layer, on] :
         {std::pair(PAUSE_PIT_OPTIONS_UI, false), {events::MESSAGE_LAYER, true}, {PAUSE_REPLAY, true}}) {
        RoomClock room(1);
        room.run(4);
        room.set(layer, 0, on);
        room.run(1);
        expect(room.paused() && room.layers[layer].scale == 0,
               ("layer " + std::to_string(layer) + " is the game's own to end").c_str());
    }
    // A game that does not take it off is asked now and then.
    RoomClock room(1);
    room.set(PAUSE_PIT_OPTIONS_UI, 0, true);
    unsigned asked = 0;
    auto &press = room.r.p.fns[at(room.r.rows, "race.cmd.sim_pause")];
    const auto takes = press;
    press = [&](uintptr_t, uintptr_t, uintptr_t) {
        asked++;
        return uintptr_t(0);
    };
    room.run(5);
    expect(asked >= 2 && asked <= 21 && room.paused(), "a screen's pause the game does not take off is tried now and then");
    press = takes;
    room.run(1);
    expect(!room.paused(), "and goes once the game takes it");
}

// The game's replays as URaceSimReplayManager has them: a list of clips, a fade, the clock set back, the clip, a fade.
struct Replays {
    static constexpr int32_t CLIPS = 8;
    static constexpr float BEFORE = 3, AFTER = 2, FADE = 0.4f;
    RoomClock &room;
    uintptr_t at = 0, messages = 0;
    std::vector<uint8_t> clips = std::vector<uint8_t>(f1m::replay::STRIDE * CLIPS, 0);
    std::vector<uint8_t> chunk = std::vector<uint8_t>(f1m::ue::ITEM_SIZE, 0);
    uintptr_t chunks = 0;
    float saved = 0, fades = 0;
    std::vector<std::string> told;

    explicit Replays(RoomClock &clock) : room(clock)
    {
        using namespace f1m;
        World &w = room.r.world;
        messages = w.obj(0x600, w.cls("RaceSimNotificationsManager"), "RaceSimNotificationsManager_0");
        at = w.obj(0x300, w.cls("RaceSimReplayManager"), "RaceSimReplayManager_0");
        w.put(w.race_mode + state::SIM_MODE_COMMS, messages);
        w.put(messages + events::MANAGER_SIM, room.guest.at());
        w.put(messages + replay::OF_MESSAGES, at);
        w.put(at + replay::SIM, room.guest.at());
        w.put(at + replay::CLIPS, SimImage::address(clips));
        w.put(at + replay::INDEX, int32_t(-1));
        const uintptr_t takes = w.obj(0x60, w.cls("Function"), "OnRaceSimEventReceived");
        w.put(takes + ue::OBJ_OUTER, w.cls("RaceSimReplayManager"));
        chunks = SimImage::address(chunk);
        std::memcpy(chunk.data(), &takes, sizeof takes);
        w.put(SimImage::address(w.arr) + ue::ARRAY_OBJECTS, reinterpret_cast<uintptr_t>(&chunks));
        w.put(SimImage::address(w.arr) + ue::ARRAY_COUNT, int32_t(1));
        w.allow_all(room.r.p);
        room.r.p.allow(clips.data(), clips.size());
        room.r.p.allow(chunk.data(), chunk.size());
        room.r.p.allow(&chunks, sizeof chunks);
        room.r.p.fns[::at(room.r.rows, "ue.process_event")] = [this, takes](uintptr_t object, uintptr_t function, uintptr_t e) {
            expect(object == at && function == takes, "the game's list of replays takes the event itself");
            std::memcpy(clips.data() + size_t(count()) * replay::STRIDE, reinterpret_cast<const void *>(e), events::EVENT_SIZE);
            put_clip(count(), room.shown(), room.shown() + AFTER);
            put(replay::COUNT, count() + 1);
            return uintptr_t(0);
        };
        room.r.p.fns[::at(room.r.rows, "race.puppet.replay_play")] = [this](uintptr_t object, uintptr_t index, uintptr_t before) {
            expect(object == at && before == replay::PLAIN, "the game's own function starts it, with nothing before it");
            press(static_cast<int32_t>(index));
            return uintptr_t(0);
        };
    }
    template <class T> T get(uintptr_t off) const
    {
        T v{};
        std::memcpy(&v, reinterpret_cast<const void *>(at + off), sizeof v);
        return v;
    }
    template <class T> void put(uintptr_t off, T v) { room.r.world.put(at + off, v); }
    int32_t count() const { return get<int32_t>(f1m::replay::COUNT); }
    uint8_t state() const { return get<uint8_t>(f1m::replay::STATE); }
    void put_clip(int32_t index, float start, float end)
    {
        const uintptr_t clip = SimImage::address(clips) + static_cast<uintptr_t>(index) * f1m::replay::STRIDE;
        room.r.world.put(clip + f1m::replay::START, start);
        room.r.world.put(clip + f1m::replay::END, end);
    }
    float end_of(int32_t index) const
    {
        float v = 0;
        std::memcpy(&v, clips.data() + static_cast<size_t>(index) * f1m::replay::STRIDE + f1m::replay::END, sizeof v);
        return v;
    }
    // Its own banner's button.
    void press(int32_t index)
    {
        put(f1m::replay::INDEX, index);
        put(f1m::replay::STATE, uint8_t(1));
        saved = room.shown();
        fades = FADE;
    }
    void frame()
    {
        using namespace f1m;
        const int32_t index = get<int32_t>(replay::INDEX);
        if (state() == 1 && (fades -= RoomClock::FRAME) <= 0) {
            float start = 0;
            std::memcpy(&start, clips.data() + static_cast<size_t>(index) * replay::STRIDE + replay::START, sizeof start);
            room.guest.put(recording::CLOCK, start - BEFORE);
            put(replay::STATE, uint8_t(3));
            put(replay::RUNS, uint8_t(1));
        } else if (state() == 3 && room.shown() >= end_of(index)) {
            put(replay::STATE, uint8_t(4));
            put(replay::RUNS, uint8_t(0));
            fades = FADE;
        } else if (state() == 4 && (fades -= RoomClock::FRAME) <= 0) {
            room.guest.put(recording::CLOCK, std::max(room.shown(), saved));
            put(replay::STATE, uint8_t(0));
            put(replay::INDEX, int32_t(-1));
        }
        room.frame([this](const std::string &event, const std::string &json) {
            if (event == "race.replay")
                told.push_back(json);
        });
    }
    void run(float seconds)
    {
        for (float to = room.time + seconds; room.time < to;)
            frame();
    }
};

// A guest that jumps is told what still holds of what it missed, and gets no replay of a second it never had.
static void race_messages_after_jump()
{
    using namespace f1m;
    constexpr uint8_t SAFETY_CAR = 0x26, SAFETY_CAR_IN = 0x27, SAFETY_CAR_GONE = 0x29, VIRTUAL = 0x2a, VIRTUAL_OVER = 0x2b,
                      RED = 0x36, RED_OVER = 0x37, SPIN = 0x1a, OUT = 0x47, PUNCTURE = 0x6e, STOPPED = 0x11;
    using Happened = std::vector<std::tuple<unsigned, uint8_t, unsigned>>;
    // What the guest's game is told, and what gets into its list of replays, of what happens in these seconds of a link that
    // stops for 12. Cars 2 and 3 are the guest's own.
    // With `newest`, only the last frame of those 12 seconds gets through, and it brings all of it.
    const auto told_of = [](const Happened &happened, bool newest = false) {
        RoomClock room(1);
        Replays clips(room);
        for (unsigned i = 0; i < 20; i++)
            room.guest.put(sim::CARS + i * sim::CAR_STRIDE + sim::CAR_TEAM, uint8_t(i >> 1));
        room.guest.put(sim::PLAYER_TEAM, uint8_t(1));
        std::string told;
        room.r.p.fns[at(room.r.rows, "race.puppet.events")] = [&](uintptr_t, uintptr_t event, uintptr_t) {
            std::array<uint8_t, events::EVENT_SIZE> e{};
            std::memcpy(e.data(), reinterpret_cast<const void *>(event), e.size());
            told += std::to_string(e[events::TYPE]) + "/" + std::to_string(e[events::CAR]) + " ";
            return uintptr_t(0);
        };
        clips.run(5);
        const unsigned from = room.next;
        unsigned number = 1;
        std::string all;
        for (const auto &[second, type, car] : happened) {
            std::string &list = newest ? all : room.happened[from + second];
            list += std::string(list.empty() ? "" : ",") + "[" + std::to_string(number++) + "," + std::to_string(from + second) +
                    "," + std::to_string(type) + "," + std::to_string(car) + ",255,0,0]";
        }
        room.dead_until = room.time + 12;
        if (newest) {
            clips.run(11.9f);
            room.link.erase(room.link.begin(), std::prev(room.link.end()));
            std::string &frame = room.link.front().frame;
            frame.insert(frame.size() - 1, ",\"events\":{\"run\":7,\"list\":[" + all + "]}");
        }
        clips.run(20);
        expect(room.every && room.clock - room.shown() < recording::Puppet::most_late(1), "the guest jumped to the host's race");
        return std::pair(told, clips.count());
    };
    const auto is = [](std::initializer_list<std::pair<uint8_t, unsigned>> list) {
        std::string s;
        for (const auto &[type, car] : list)
            s += std::to_string(type) + "/" + std::to_string(car) + " ";
        return s;
    };
    Happened many{{0, SAFETY_CAR, 255}, {0, RED, 255}};
    for (unsigned i = 0; i < 90; i++)
        many.push_back({1 + i / 30, SPIN, 4 + i % 16});
    for (const auto &e : Happened{{4, OUT, 2}, {4, OUT, 9}, {4, PUNCTURE, 3}, {7, SPIN, 5}, {11, SPIN, 6}})
        many.push_back(e);
    const auto [told, replays] = told_of(many);
    expect(told == is({{RED, 255}, {OUT, 2}, {PUNCTURE, 3}, {SPIN, 5}, {SPIN, 6}}),
           "after a jump the red flag that is out comes first, then what became of the player's own cars and the last seconds");
    expect(replays == 1, "and only a second that went in gets into the list of replays");
    expect(told_of({{1, RED, 255}, {2, PUNCTURE, 3}, {3, RED_OVER, 255}, {4, STOPPED, 3}, {5, SAFETY_CAR, 255}}).first ==
               is({{SAFETY_CAR, 255}}),
           "a red flag that is over and a puncture that was seen to are not told, the safety car out since is");
    expect(told_of({{1, RED, 255}, {2, OUT, 9}, {3, OUT, 2}, {4, SPIN, 5}}, true).first == is({{RED, 255}, {OUT, 2}}),
           "the same when one frame brings all that happened");
    expect(told_of({{1, SAFETY_CAR, 255}, {3, SAFETY_CAR_IN, 255}}).first == is({{SAFETY_CAR_IN, 255}}),
           "of a safety car only the last word");
    expect(told_of({{1, SAFETY_CAR, 255}, {3, SAFETY_CAR_IN, 255}, {4, SAFETY_CAR_GONE, 255}}).first.empty(),
           "and none once it is gone");
    for (const auto &[start, end] :
         {std::pair{RED, RED_OVER}, std::pair{SAFETY_CAR, SAFETY_CAR_GONE}, std::pair{VIRTUAL, VIRTUAL_OVER}}) {
        const std::string of = "of " + std::to_string(start) + ": ";
        expect(told_of({{2, end, 255}, {3, SPIN, 5}}).first == is({{end, 255}}),
               (of + "that one the guest knew of is over is told").c_str());
        expect(told_of({{1, end, 255}, {2, start, 255}, {3, end, 255}}).first == is({{end, 255}}),
               (of + "once, when another came and went").c_str());
        expect(told_of({{1, end, 255}, {2, start, 255}}).first == is({{start, 255}}),
               (of + "and not when another is out by then").c_str());
    }
    expect(told_of({{1, SAFETY_CAR_IN, 255}, {2, SAFETY_CAR_GONE, 255}}).first == is({{SAFETY_CAR_GONE, 255}}),
           "a safety car that was out comes in and is gone");
    expect(told_of({{1, RED_OVER, 255}, {3, SAFETY_CAR, 255}}).first == is({{RED_OVER, 255}, {SAFETY_CAR, 255}}),
           "after a red flag the race goes on behind the safety car");
}

// A guest watches the host's replay while both sessions stand, and both go on from the same second.
static void race_replays()
{
    using namespace f1m;
    const events::Event spin{1, 6, 0x1a, 5, events::NO_CAR, 0, {}};
    // The host's clip of what this guest has just listed; theirs begin a little apart.
    auto asks = [](RoomClock &room) {
        return "{\"type\": 26, \"car\": 5, \"other\": 255, \"second\": " + std::to_string(room.shown() + 1) + "}";
    };
    auto play = [](RoomClock &room, const std::string &json) {
        Answer a;
        const Status now = room.r.l.replay_play(json, a.done());
        room.r.l.on_engine_tick();
        return a.called ? a.status : now;
    };
    auto stop = [](RoomClock &room) {
        Answer a;
        const Status now = room.r.l.replay_stop(a.done());
        room.r.l.on_engine_tick();
        return a.called ? a.status : now;
    };
    for (float rate : {1.0f, 4.0f}) {
        RoomClock room(rate);
        Replays clips(room);
        room.run(6 / rate + 1);
        room.r.l.list_replay(spin);
        expect(clips.count() == 1 && clips.clips[events::TYPE] == 0x1a && clips.clips[events::CAR] == 5,
               "what happened in the host's race is in the guest's list of replays");
        const std::string ask = asks(room);
        clips.run(2);
        room.hold(true);
        clips.run(1);
        const float stood = room.shown();
        expect(room.paused() && stood == room.clock, "the guest stands with the host, whose game shows the replay");
        expect(play(room, ask).ok() && !room.paused(), "and its game takes the same clip, without the pause");
        expect(play(room, ask).code == Code::refused, "one at a time");
        clips.run(1);
        const float early = room.shown();
        clips.run(0.5f);
        expect(early < stood && room.shown() > early && !room.paused(), "it plays from before the second everyone stands at");
        // The game runs on for a moment as the clip fades in.
        expect(room.guest.get<float>(recording::CLOCK_MAX) >= stood, "and the session's furthest second is not taken back to it");
        clips.run(8);
        expect(clips.state() == 0 && room.paused() && room.shown() == stood && room.same_picture(),
               "then the guest stands at the host's exact second again");
        expect(clips.told.size() == 2 && has(clips.told[0], "\"on\":true") && has(clips.told[0], "\"asked\":true") &&
                   has(clips.told[0], "\"car\":5") && has(clips.told[1], "\"on\":false") && has(clips.told[1], "\"asked\":true"),
               "the room is told when it began and when it was over");
        room.hold(false);
        clips.run(2);
        expect(!room.paused() && room.shown() > stood && room.every, "and goes on with the host");
    }

    RoomClock room(1);
    Replays clips(room);
    room.run(7);
    const std::string ask = asks(room);
    expect(play(room, ask).code == Code::refused && clips.state() == 0, "a clip this game doesn't have is refused");
    room.r.l.list_replay(spin);
    const float end = clips.end_of(0);
    clips.run(2.5f);
    room.hold(true);
    clips.run(1);
    const float stood = room.shown();
    for (float after : {0.1f, 1.5f}) {
        clips.told.clear();
        expect(play(room, ask).ok(), "the clip starts");
        clips.run(after);
        expect(stop(room).ok() && stop(room).ok(), "and is ended for everyone");
        clips.run(1.5f);
        expect(clips.state() == 0 && room.paused() && room.shown() == stood && clips.end_of(0) == end,
               "in its first fade and in the middle alike, and it is whole for the next time");
        expect(clips.told.size() == 2, "which is told as well");
    }
    clips.told.clear();
    clips.press(0);
    clips.run(1);
    expect(!room.paused() && room.shown() < stood && !clips.told.empty() && has(clips.told[0], "\"asked\":false"),
           "a replay the guest starts from its own banner plays too, and is told as the player's own");
    // The host goes on, or is gone, while the clip still plays.
    room.hold(false);
    clips.run(8);
    expect(clips.state() == 0 && !room.paused() && room.shown() > stood, "a race that went on meanwhile is caught up with");
    expect(stop(room).ok(), "ending none is no fault");

    // The room is gone while its replay is up, ended too late or not at all; the next one is told as what it is.
    for (const bool stops : {false, true}) {
        RoomClock left(1);
        Replays up(left);
        left.run(7);
        left.r.l.list_replay(spin);
        const std::string ask = asks(left);
        const float whole = up.end_of(0);
        // The game offers a clip only once the race is past its end.
        up.run(2.5f);
        left.hold(true);
        up.run(1);
        expect(play(left, ask).ok(), "the room's replay starts");
        up.run(1);
        left.r.l.puppet(false);
        up.run(0.1f);
        expect(up.told.size() == 2 && has(up.told[1], "\"on\":false") && has(up.told[1], "\"asked\":true"),
               "a replay is over for the room when the room is over for the game");
        expect(!stops || stop(left).ok(), "it can still be ended");
        up.run(8);
        expect(up.state() == 0 && up.end_of(0) == whole && up.told.size() == 2,
               "and its clip is whole once it is off the screen");
        left.r.l.puppet(true);
        up.run(0.1f);
        up.press(0);
        up.run(0.1f);
        expect(up.told.size() == 3 && has(up.told[2], "\"on\":true") && has(up.told[2], "\"asked\":false"),
               "the player's own replay after that isn't taken for the room's");
    }
    // This guest's clip ends later than the last second the host sent before it stood, then stayed away or left the room.
    for (const bool leaves : {false, true}) {
        RoomClock late(1);
        Replays up(late);
        late.run(7);
        late.r.l.list_replay(spin);
        const std::string ask = asks(late);
        const float whole = up.end_of(0);
        late.hold(true);
        up.run(1);
        const float stood = late.shown();
        expect(whole > late.guest.get<float>(recording::PUBLISHED), "the clip's end is past all this guest has");
        expect(play(late, ask).ok(), "the room's replay starts all the same");
        up.run(1);
        expect(up.state() == 3 && late.shown() < stood, "and plays");
        if (leaves)
            late.r.l.puppet(false);
        up.run(8);
        expect(up.state() == 0 && up.end_of(0) == whole, "a replay whose end never comes doesn't stay on the screen");
        expect(up.told.size() == 2 && has(up.told[1], "\"on\":false"), "which is told once");
        expect(leaves || (late.paused() && late.shown() == stood), "and the guest stands where the host does");
        if (leaves)
            continue;
        late.hold(false);
        up.run(3);
        expect(!late.paused() && late.shown() > stood && late.every, "until the host goes on");
    }
    // A host's own pause would hold the replay as well.
    RoomClock host(1);
    Replays own(host);
    host.run(7);
    host.r.l.list_replay(spin);
    const std::string hosts = asks(host);
    host.r.l.puppet(false);
    host.r.l.on_engine_tick();
    const auto pause = host.r.p.fns[at(host.r.rows, "race.cmd.sim_pause")];
    pause(0, 1, USER_PAUSE);
    expect(host.paused() && play(host, hosts).code == Code::refused && own.state() == 0 && host.paused(),
           "a host whose game is paused keeps its pause and shows no replay");
    pause(0, 0, USER_PAUSE);
    expect(play(host, hosts).ok() && own.state() == 1, "and shows one once it runs");

    // The host stands on the last frame its game has, with its next second not out yet.
    RoomClock edge(1);
    edge.run(6);
    edge.out = 0;
    const float last = float(edge.next - 1) - 1.0f / 30;
    while (edge.clock + RoomClock::FRAME < last)
        edge.frame();
    edge.clock = last;
    edge.hold(true);
    edge.run(2);
    expect(edge.paused() && std::fabs(edge.shown() - last) < 0.001f, "a guest stands with a host at the end of its seconds");
    edge.out = 1.5f;
    edge.hold(false);
    edge.run(3);
    expect(!edge.paused() && edge.shown() > last && edge.every, "and goes on with it");

    expect(room.r.l.replays(false, 9).ok(), "turned off");
    room.r.l.list_replay(spin);
    expect(clips.count() == 1 && play(room, ask).code == Code::refused, "a guest gets no replays");
    room.r.l.closed(9);
    room.r.l.list_replay(spin);
    expect(clips.count() == 2, "until the connection that turned them off is gone");
}

// What a host's core says about its own session.
static void race_standing()
{
    using namespace f1m;
    using namespace f1m::recording;
    PuppetRig r;
    SimImage own(r.p, 20);
    struct {
        uint8_t layer = PAUSE_PIT_OPTIONS_UI;
        float scale = 0;
        uint32_t on = 1;
        int32_t next = -1, bucket = 0;
    } layer;
    r.p.allow(&layer, sizeof layer);
    const uintptr_t layers = r.p.layout.rate - LAYERS_BEFORE_RATE;
    own.put(layers, reinterpret_cast<uintptr_t>(&layer));
    own.put(layers + 0x48, int32_t(1));
    own.put(r.p.layout.rate, 1.0f);
    float clock = 41.25f;
    auto tick = [&](bool moves) {
        clock += moves ? 0.25f : 0;
        own.put(CLOCK, clock);
        own.put(CLOCK_MAX, std::max(own.get<float>(CLOCK_MAX), clock));
        r.ev.got.clear();
        r.tick(own.at());
        for (const auto &[event, json] : r.ev.got)
            if (event == "race.standing")
                return json;
        return std::string();
    };
    own.commit(43, 0, 1);
    own.put(CLOCK_MAX, clock);
    expect(tick(true).empty(), "a game of its own says nothing");
    r.control();
    expect(has(tick(true), "\"on\":false"), "a host's says that its session runs");
    own.put(layers + 0x8, int32_t(1));
    own.put(r.p.layout.rate, 0.0f);
    std::string said = tick(false);
    expect(has(said, "\"on\":true") && has(said, "\"clock\":41.75") && has(said, "\"layers\":[8]") &&
               has(said, "\"replay\":false"),
           "and where it stands, with what holds it");
    expect(tick(false).empty(), "once");
    own.put(layers + 0x8, int32_t(0));
    own.put(r.p.layout.rate, 1.0f);
    expect(has(tick(true), "\"on\":false"), "and that it goes on");
    layer.layer = 5;
    layer.scale = 1;
    own.put(layers + 0x8, int32_t(1));
    const float before = clock;
    clock -= 10;
    said = tick(true);
    expect(has(said, "\"on\":true") && has(said, "\"clock\":42") && has(said, "\"layers\":[5]") && has(said, "\"replay\":true"),
           "a replay runs over a session that stands");
    clock = before;
    own.put(layers + 0x8, int32_t(0));
    expect(has(tick(true), "\"on\":false"), "until its clip is over");
    check::pass_time(550);
    expect(tick(false).empty(), "a stutter of the whole game is no pause");
    said.clear();
    for (int i = 0; i < 60 && said.empty(); i++) {
        check::pass_time(20);
        said = tick(false);
    }
    expect(has(said, "\"on\":true") && has(said, "\"layers\":[]"), "a clock that stops without a cause stands too");
    own.put(sim::SESSION_TYPE, uint8_t(STATE_OVER));
    expect(has(tick(false), "\"on\":false"), "a session that is over does not");
}

// A host's race that is paused before its first second stands as well, but not one that still loads.
static void race_standing_before_start(const Layout &layout)
{
    using namespace f1m;
    using namespace f1m::recording;
    for (uint8_t state : {uint8_t(0), uint8_t(2), uint8_t(1)}) {
        PuppetRig r(layout);
        SimImage own(r.p, 20);
        struct {
            uint8_t layer = 2;
            float scale = 0;
            uint32_t on = 1;
            int32_t next = -1, bucket = 0;
        } layer;
        r.p.allow(&layer, sizeof layer);
        const uintptr_t layers = r.p.layout.rate - LAYERS_BEFORE_RATE;
        own.put(layers, reinterpret_cast<uintptr_t>(&layer));
        own.put(layers + 0x48, int32_t(1));
        own.put(r.p.layout.rate, 1.0f);
        own.put(sim::SESSION_TYPE, state);
        const auto says = [&](bool ticks) {
            r.ev.got.clear();
            if (ticks)
                r.tick(own.at());
            else
                r.l.on_engine_tick();
            std::string said;
            for (const auto &[event, json] : r.ev.got)
                if (event == "race.standing")
                    said = json;
            return said;
        };
        const auto pause = [&](bool on) {
            own.put(layers + 0x8, int32_t(on));
            own.put(r.p.layout.rate, on ? 0.0f : 1.0f);
        };
        r.control();
        r.world.show(own.at());
        pause(true);
        expect(!has(says(false), "\"on\":true"), "a race whose session has not ticked says nothing of a stand");
        pause(false);
        expect(!has(says(true), "\"on\":true"), "nor does one that goes to its lights");
        own.put(r.p.layout.rate, 0.0f);
        expect(!has(says(true), "\"on\":true"), "nor one without a speed that nothing holds");
        pause(true);
        const std::string said = says(true);
        if (!state) {
            expect(!has(said, "\"on\":true"), "one that still loads does not stand");
            continue;
        }
        expect(has(said, "\"on\":true") && has(said, "\"clock\":0") && has(said, "\"layers\":[2]") &&
                   has(said, "\"replay\":false"),
               "a race paused before its first second stands at its start");
        expect(says(true).empty() && says(false).empty(), "and says so once");
        pause(false);
        expect(has(says(true), "\"on\":false"), "and that it goes on");
        check::pass_time(5000);
        expect(says(true).empty(), "the wait for the lights alone is no stand");
    }
}

// A guest and its host, for the fault state shown on car 3.
struct DamageRig {
    PuppetRig r;
    Fake hp;
    SimImage host{hp, 20}, guest{r.p, 20};
    unsigned second = 50;
    static constexpr uintptr_t AT = f1m::cardata::CAR_DATA + f1m::cardata::DAMAGE;

    void join()
    {
        guest.commit(1, 0, 1);
        r.tick(guest.at());
        r.l.puppet(true);
    }
    // The game writes its own value into the car's data, and the core looks after it.
    unsigned updated(uint8_t own)
    {
        guest.actors[3].data()[AT] = own;
        r.l.on_car_updated(SimImage::address(guest.actors[3]));
        return guest.actors[3].data()[AT];
    }
    std::ptrdiff_t logged(const std::string &what) const
    {
        return std::count_if(r.lines.begin(), r.lines.end(), [&](const std::string &s) { return has(s, what); });
    }
    // The host's next second, with `value` for the damage of its car 3, or without the field.
    bool show(const std::string &value)
    {
        // The guest's clock has come to the second before, so the new one goes in at once.
        guest.put(f1m::recording::CLOCK, float(second - 1));
        host.commit(second++, 0, 1);
        host.actors[3].data()[AT] = 4;
        std::string frame = recorded_frame(host);
        const std::string sent = "\"damage\":4";
        const size_t found = frame.find(sent);
        if (found == std::string::npos)
            return false;
        frame.replace(found, sent.size(), value.empty() ? "\"unsent\":4" : "\"damage\":" + value);
        const bool taken = r.apply(frame).ok();
        r.l.on_sim_step(guest.at());
        return taken;
    }
};

static void puppet_guards()
{
    using namespace f1m;
    using namespace f1m::recording;
    {
        PuppetRig r;
        Fake hp;
        SimImage host(hp, 20), guest(r.p, 20, 2);
        guest.commit(1, 0, 1);
        guest.commit(2, 0, 2);
        host.commit(9, 0, 9);
        r.tick(guest.at());
        r.l.puppet(true);
        r.apply(recorded_frame(host));
        const auto before = guest.sim;
        const auto poses = guest.poses;
        expect(r.l.on_sim_step(guest.at()) && guest.sim == before && guest.poses == poses,
               "a second that cannot go in whole writes nothing, and the guest's own race goes on");
        expect(std::any_of(r.lines.begin(), r.lines.end(), [](const std::string &s) { return has(s, "could not grow"); }),
               "and the log says why");
        host.commit(10, 0, 10);
        r.apply(recorded_frame(host));
        r.l.on_sim_step(guest.at());
        expect(std::count_if(r.lines.begin(), r.lines.end(), [](const std::string &s) { return has(s, "could not grow"); }) == 1,
               "once, not for each second");
        std::vector<uint8_t> bigger;
        r.p.fns[at(r.rows, "race.puppet.records_grow")] = [&](uintptr_t array, uintptr_t max, uintptr_t) {
            unsigned car = static_cast<unsigned>((array - guest.at() - RECORDS) / 0x10);
            auto &data = guest.records[car];
            data.resize(max * RECORD_SIZE);
            r.p.allow(data.data(), data.size());
            guest.put(RECORDS + car * 0x10, SimImage::address(data));
            guest.put(RECORDS + car * 0x10 + 0xc, int32_t(max));
            r.grown++;
            return uintptr_t(0);
        };
        host.commit(11, 0, 11);
        r.apply(recorded_frame(host));
        expect(!r.l.on_sim_step(guest.at()) && r.grown == 20 &&
                   !std::memcmp(guest.record_of(329, 4), host.record_of(329, 4), RECORD_SIZE),
               "a full record array grows through the game's own resize");
    }
    {
        PuppetRig r;
        SimImage guest(r.p, 20);
        guest.put(RECORD_ARRAYS, int32_t(24));
        r.runs_on(guest, 1);
        expect(has(r.t.status("race.puppet.writes").reason, "the car record arrays") && r.t.status("race.puppet").ok(),
               "a session whose recording is laid out differently turns race.puppet.writes off");
        r.l.puppet(true);
        expect(r.apply("{}").code == Code::unavailable && r.l.on_sim_step(guest.at()), "and apply, while the game runs on");
    }
    {
        Fake p;
        SimImage own(p, 20);
        own.commit(1, 0, 1);
        const auto sound = own.sim;
        auto problem = [&](auto &&spoil) {
            own.sim = sound;
            spoil();
            return session_problem(p, own.at(), p.layout.rate);
        };
        auto car = [](unsigned i, uintptr_t off) { return sim::CARS + i * sim::CAR_STRIDE + off; };
        expect(problem([] {}).empty(), "a sound session has nothing against it");
        expect(problem([&] { own.put(ORDER_CARS + 3 * 8, uintptr_t(0)); }).empty(), "nor has one with a place not filled yet");
        expect(problem([&] { own.put(car(3, sim::CAR_INDEX), uint8_t(4)); }) == "the block of car 3", "a car that is not itself");
        expect(problem([&] { own.put(LAP_STORE + 2 * LAP_STORE_STRIDE + LAPS + 8, int32_t(9)); }) == "the lap times of car 2",
               "lap times past their array");
        expect(problem([&] { own.put(ORDER_NUM, int32_t(21)); }) == "the race order", "more places than cars");
        expect(problem([&] { own.put(ORDER + 5, uint8_t(20)); }) == "the race order", "a place for no car");
        expect(problem([&] { own.put(ORDER_CARS + 8, car_block(own.at(), 1) + 8); }) == "the cars in race order",
               "a place whose pointer does not lead back to a car");
        expect(problem([&] { own.put(RUNNING, int32_t(-1)); }) == "the count of cars running", "a count below none");
        for (float rate : {-1.0f, 65.0f, std::numeric_limits<float>::quiet_NaN()})
            expect(problem([&] { own.put(p.layout.rate, rate); }) == "the playback rate", "a playback rate out of range");
        own.sim = sound;
        expect(session_problem(p, own.at(), 0) == "the playback rate", "and one whose place is not known");
    }
    {
        PuppetRig r;
        SimImage guest(r.p, 20);
        guest.put(ORDER + 5, uint8_t(20));
        guest.commit(1, 0, 1);
        r.tick(guest.at());
        expect(r.t.status("race.puppet.writes").ok() &&
                   std::any_of(r.lines.begin(), r.lines.end(),
                               [](const std::string &s) { return has(s, "nothing is written yet, the race order"); }),
               "a session that does not fit at first is waited for, and the log says so");
        r.runs_on(guest, 2);
        expect(has(r.t.status("race.puppet.writes").reason, "the race order") &&
                   std::any_of(r.lines.begin(), r.lines.end(),
                               [](const std::string &s) { return has(s, "race.puppet.writes: off, the race order"); }),
               "one that runs on and still does not turns race.puppet.writes off and says which in the log");
    }
    {
        PuppetRig r;
        Fake hp;
        SimImage host(hp, 20), guest(r.p, 20);
        constexpr uintptr_t PACE = sim::DRIVER_COMMANDS + 0x3;
        host.put(PACE, uint8_t(4));
        auto show = [&](unsigned second) {
            host.commit(second, 0, 1);
            return r.apply(recorded_frame(host)).ok();
        };
        r.tick(guest.at());
        r.l.puppet(true);
        const auto unborn = guest.sim;
        expect(show(1) && guest.sim == unborn, "the host's orders do not show in a session that has not been checked");
        guest.task[TASK_PENDING] = 1;
        guest.commit(1, 0, 1);
        r.tick(guest.at());
        expect(show(2) && !guest.get<uint8_t>(PACE), "nor while the sim computes, which is no time to check it");
        guest.task[TASK_PENDING] = 0;
        r.tick(guest.at());
        expect(show(3) && !guest.get<uint8_t>(PACE), "nor before the host's race is on screen");
        expect(!r.l.on_sim_step(guest.at()) && show(4) && guest.get<uint8_t>(PACE) == 4, "once it is they do");
        guest.reset();
        guest.put(PACE, uint8_t(0));
        expect(show(5) && !guest.get<uint8_t>(PACE), "the next session in the same sim is checked anew");
        r.tick(guest.at());
        r.l.puppet(true);
        guest.put(ORDER + 5, uint8_t(20));
        guest.commit(1, 0, 1);
        host.commit(6, 0, 1);
        Answer a;
        const auto spoilt = guest.sim;
        expect(r.l.apply(recorded_frame(host), a.done()).ok(), "an apply is taken before the session's check");
        r.runs_on(guest, 1);
        r.l.on_engine_tick();
        expect(a.called && a.status.code == Code::unavailable && r.t.status("race.puppet.writes").code == Code::unavailable,
               "and refused when the session failed it before the apply ran");
        guest.put(ORDER + 5, uint8_t(5));
        const auto sound = guest.sim;
        expect(r.l.on_sim_step(guest.at()) && guest.sim == sound && sound != spoilt,
               "seconds taken before the failure do not go in later, and the game's own race goes on");
        std::string feed = r.feed();
        expect(has(feed, "\"state\":\"failed\"") && has(feed, "live is off") && has(feed, "the race order"),
               "the feed says that live is off and why");
        r.l.puppet(false);
        feed = r.feed();
        expect(has(feed, "\"state\":\"off\"") && has(feed, "live is off"), "and still does once the room lets go");
    }
    {
        PuppetRig r;
        Fake hp;
        SimImage host(hp, 20), guest(r.p, 20);
        guest.commit(1, 0, 1);
        host.commit(50, 0, 1);
        r.tick(guest.at());
        r.l.puppet(true);
        r.apply(recorded_frame(host));
        r.l.on_sim_step(guest.at());
        expect(guest.get<float>(PUBLISHED) == 50, "the host's race shows");
        // A session of the same sim that starts from a save, later than the one that passed.
        guest.put(PUBLISHED, 70.0f);
        guest.put(ORDER + 5, uint8_t(20));
        r.runs_on(guest, 71);
        expect(r.t.status("race.puppet.writes").code == Code::unavailable,
               "a session that replaces the one shown is checked anew");
    }
    {
        DamageRig g;
        expect(g.updated(2) == 2, "a game that shows no host keeps its own fault state");
        g.join();
        expect(g.show("4") && g.updated(0) == 4 && g.updated(0) == 4, "a guest's car has the host's fault state");
        expect(g.logged("fault state 0 -> 4") == 1, "and the change is logged once");
        expect(g.show("0") && g.updated(2) == 0 && g.logged("fault state 4 -> 0") == 1,
               "none on the host clears one only the guest has");
        expect(g.show("5") && g.updated(0) == 5, "as far as a failed ERS");
        for (const char *bad : {"", "8", "260", "-1", "2.5", "\"4\"", "null"})
            expect(g.show(bad) && g.updated(2) == 2,
                   std::string("the car keeps the game's own value with a frame that has: ") + bad);
        expect(g.show("1") && g.updated(0) == 1 && g.logged("fault state 0 -> 1") == 1, "the next good one is shown again");
        g.r.l.puppet(false);
        expect(g.updated(2) == 2, "and once the room lets go the game's own value stands");
    }
    {
        DamageRig g;
        g.join();
        expect(g.show("4") && g.updated(0) == 4, "a major fault");
        expect(g.show("6") && g.updated(0) == 4 && g.updated(2) == 4,
               "a car the host then has out with its powertrain keeps showing it");
        expect(g.show("7") && g.updated(0) == 4, "and destroyed as well");
        expect(g.logged("host reports state") == 1 && g.logged("car 3: host reports state 6, shown as 4") == 1,
               "which is logged once for the car");
        expect(g.show("0") && g.updated(2) == 0, "a state that can be shown replaces it");
        expect(g.show("6") && g.updated(0) == 4, "but none is not kept: a car out then shows a major mechanical fault");
    }
    {
        DamageRig g;
        g.join();
        expect(g.show("2") && g.updated(0) == 2, "a minor fault");
        g.guest.reset();
        g.r.tick(g.guest.at());
        g.join();
        expect(g.show("6") && g.updated(0) == 4, "a state of the session before is not kept into the next");
    }
    for (const std::string first : {"6", "7"}) {
        DamageRig g;
        g.join();
        expect(g.show(first) && g.updated(0) == 4 && g.updated(2) == 4,
               "a car out before any other state of the host's shows a major mechanical fault");
        expect(g.logged("car 3: host reports state " + first + ", shown as 4") == 1 && g.logged("fault state") == 0,
               "and one line says so");
        expect(g.show("2") && g.updated(0) == 2 && g.show(first) && g.updated(0) == 2,
               "until the host's state can be shown, which then stays");
        g.r.l.puppet(false);
        expect(g.updated(1) == 1, "and the game's own stands once the room lets go");
    }
    {
        PuppetRig r;
        Fake hp;
        SimImage host(hp, 20), guest(r.p, 20);
        host.put(hp.layout.rate, 4.0f);
        host.commit(50, 0, 1);
        const int32_t footer[2] = {20, int32_t(SLOTS)};
        std::memcpy(guest.pose(0, SLOTS), footer, sizeof footer);
        unsigned rates = 0;
        r.p.fns[at(r.rows, "race.cmd.set_playback_rate")] = [&](uintptr_t, uintptr_t, uintptr_t) {
            rates++;
            return uintptr_t(0);
        };
        std::vector<uint8_t> screen(0x100, 0);
        r.p.allow(screen.data(), screen.size());
        const uintptr_t self = guest.at();
        std::memcpy(screen.data() + sim::HANDLER_SIM, &self, sizeof self);
        r.l.on_registrar(SimImage::address(screen));
        r.l.set_doubt_for(300);
        r.tick(guest.at());
        r.l.puppet(true);
        r.apply(recorded_frame(host));
        r.l.on_sim_step(guest.at());
        expect(r.l.puppeted(), "the host's race shows from this game's second 0, before there is a second to check");
        guest.put(ORDER + 5, uint8_t(20));
        float untouched = -5, lap = 0;
        std::memcpy(guest.actors[3].data() + cardata::CAR_DATA + cardata::BEST_LAP, &untouched, 4);
        const auto doubtful = guest.sim;
        auto still = [&] {
            bool stands = !r.l.on_sim_step(guest.at());
            r.l.on_car_updated(SimImage::address(guest.actors[3]));
            r.l.on_engine_tick();
            std::memcpy(&lap, guest.actors[3].data() + cardata::CAR_DATA + cardata::BEST_LAP, 4);
            return stands && guest.sim == doubtful && lap == untouched && !rates;
        };
        guest.task[TASK_PENDING] = 1;
        expect(still(), "nothing goes in while the sim computes the first second there is to check");
        guest.task[TASK_PENDING] = 0;
        host.commit(51, 0, 1);
        expect(still() && r.apply(recorded_frame(host)).ok() && still() && r.t.status("race.puppet.writes").ok(),
               "when that one does not fit it stands still: no second, no lap time and no playback rate go in");
        check::pass_time(400);
        expect(still() && r.t.status("race.puppet.writes").ok(), "a game that hung is given a few more looks");
        for (int i = 0; i < 3; i++) {
            check::pass_time(80);
            r.l.on_sim_step(guest.at());
        }
        expect(still() && r.t.status("race.puppet.writes").code == Code::unavailable && still() &&
                   has(r.feed(), "\"state\":\"failed\""),
               "after a while live is off, and it goes on standing still");
        r.ev.got.clear();
        guest.reset();
        r.tick(guest.at());
        expect(has(r.feed(), "\"state\":\"dropped\"") && r.ev.has(SWOFTY_F1M_EVENT_RACE_PUPPET_FEED, "\"why\":\"live is off") &&
                   r.l.on_sim_step(guest.at()),
               "once the game replaces it the room is told that it is gone and that live is off");
    }
    {
        PuppetRig r;
        Fake hp;
        SimImage host(hp, 20), guest(r.p, 20);
        constexpr uintptr_t PACE = sim::DRIVER_COMMANDS + 0x3;
        guest.commit(1, 0, 1);
        host.commit(50, 0, 1);
        r.tick(guest.at());
        r.l.puppet(true);
        r.apply(recorded_frame(host));
        expect(!r.l.on_sim_step(guest.at()), "the host's race shows");
        host.put(PACE, uint8_t(4));
        r.l.set_doubt_for(0);
        // The game takes the session down: it is no longer the one shown, and its parts go one after the other.
        const auto session = guest.get<uintptr_t>(sim::SESSION);
        guest.put(PUBLISHED, 70.0f);
        guest.put(ORDER_NUM, int32_t(99));
        r.tick(guest.at());
        r.l.puppet(true);
        const auto closing = guest.sim;
        bool waits = true;
        for (unsigned n = 51; n < 61; n++) {
            host.commit(n, 0, 1);
            r.apply(recorded_frame(host));
            waits = waits && r.l.on_sim_step(guest.at());
            r.tick(guest.at());
            waits = waits && guest.sim == closing && r.t.status("race.puppet.writes").ok();
        }
        expect(waits, "a session the game is taking down is not written into, and does not turn live off");
        guest.put(sim::SESSION, uintptr_t(0));
        r.tick(guest.at());
        expect(r.l.on_sim_step(guest.at()) && r.t.status("race.puppet.writes").ok(), "nor when its data is gone");
        guest.put(sim::SESSION, session);
        guest.put(sim::SESSION_TYPE, uint8_t(STATE_OVER));
        r.runs_on(guest, 71);
        expect(r.t.status("race.puppet.writes").ok(), "nor one that is over");
        guest.reset();
        guest.put(sim::SESSION_TYPE, uint8_t(1));
        guest.put(ORDER_NUM, int32_t(20));
        r.tick(guest.at());
        guest.commit(1, 0, 1);
        r.tick(guest.at());
        host.commit(61, 0, 1);
        expect(r.apply(recorded_frame(host)).ok() && !r.l.on_sim_step(guest.at()) && guest.get<float>(PUBLISHED) == 61 &&
                   has(r.feed(), "\"state\":\"showing\""),
               "and the healthy one after it shows the host's race");
        host.commit(62, 0, 1);
        expect(r.apply(recorded_frame(host)).ok() && guest.get<uint8_t>(PACE) == 4, "and the host's orders");
    }
    {
        PuppetRig r;
        Fake hp;
        SimImage host(hp, 20), guest(r.p, 20);
        // A save's race goes into a session the game is still setting up, and takes its clock along.
        guest.put(ORDER_NUM, int32_t(99));
        for (unsigned n : {1u, 70u, 71u}) {
            guest.commit(n, 0, 1);
            for (int i = 0; i < 5; i++)
                r.tick(guest.at());
        }
        expect(r.t.status("race.puppet.writes").ok(), "a clock that jumps is one more second, not many");
        r.l.set_doubt_for(60000);
        r.runs_on(guest, 72);
        r.runs_on(guest, 76);
        expect(r.t.status("race.puppet.writes").ok(), "nor do seconds that pass in no time turn live off");
        guest.put(ORDER_NUM, int32_t(20));
        r.tick(guest.at());
        r.l.puppet(true);
        host.commit(80, 0, 1);
        expect(r.apply(recorded_frame(host)).ok() && !r.l.on_sim_step(guest.at()) && guest.get<float>(PUBLISHED) == 80,
               "and once it fits it shows the host's race");
    }
    for (uint32_t operand : {0u, 0x1000u, 0xa129f9u, 0xa132e0u}) {
        PuppetRig r(game, operand);
        expect(has(r.t.status("race.puppet.writes").reason, "race.puppet.rate") && r.t.status("race.puppet").ok(),
               "race.puppet.writes is off when the playback rate's operand is no offset into the sim");
    }
    {
        PuppetRig r(game, game.rate - 8);
        SimImage guest(r.p, 20);
        guest.put(game.rate, 1000.0f);
        guest.put(game.rate - 8, 2.0f);
        guest.commit(1, 0, 1);
        r.tick(guest.at());
        expect(r.t.status("race.puppet.writes").ok(), "the rate is read where this build's own instruction has it");
    }
    {
        PuppetRig r;
        Fake hp;
        SimImage host(hp, 22), guest(r.p, 22);
        guest.commit(1, 0, 1);
        host.commit(1, 7, 3);
        r.tick(guest.at());
        r.l.puppet(true);
        r.apply(recorded_frame(host, 5));
        expect(!r.l.on_sim_step(guest.at()) && guest.x(0, 21) == host.x(0, 21),
               "outside a race the host shows from its first second");
        SimImage next(r.p, 22);
        next.commit(1, 0, 1);
        r.tick(next.at());
        r.l.puppet(false);
        const auto before = guest.sim;
        r.tick(next.at());
        expect(guest.sim == before && r.l.on_sim_step(next.at()), "a sim that is gone is not written to when the puppet ends");
    }
    {
        PuppetRig r;
        Fake hp;
        SimImage host(hp, 20), guest(r.p, 20);
        guest.commit(1, 0, 1);
        host.commit(50, 0, 1);
        r.tick(guest.at());
        r.l.puppet(true, 4);
        r.apply(recorded_frame(host));
        expect(!r.l.on_sim_step(guest.at()), "the host's race shows");
        r.l.closed(3);
        expect(has(r.feed(), "\"state\":\"showing\""), "another connection's end changes nothing");
        r.l.closed(4);
        const auto held = guest.sim;
        r.tick(guest.at());
        std::string feed = r.feed();
        expect(!r.l.on_sim_step(guest.at()) && guest.sim == held && has(feed, "\"state\":\"holding\"") &&
                   has(feed, "the connection that began it closed") && !has(feed, "\"ms_since_second\":null"),
               "when the connection that began it closes the race holds still, and the feed says so and since when");
        r.l.puppet(true, 5);
        host.commit(51, 0, 2);
        r.apply(recorded_frame(host));
        expect(!r.l.on_sim_step(guest.at()) && guest.get<float>(PUBLISHED) == 51, "a new connection goes on with the same race");
        r.l.puppet(false);

        guest.reset();
        const auto fresh = guest.sim;
        expect(r.l.on_sim_step(guest.at()) && guest.sim == fresh,
               "a session the game starts in the same sim makes its own steps, and nothing of the old one is written to it");
        r.tick(guest.at());
        expect(r.l.on_sim_step(guest.at()) && guest.sim == fresh && has(r.feed(), "\"state\":\"dropped\""),
               "and the end is reported as a drop");
    }
    {
        PuppetRig r;
        Fake hp;
        SimImage host(hp, 20), guest(r.p, 20);
        guest.commit(1, 0, 1);
        host.commit(50, 0, 1);
        r.tick(guest.at());
        r.l.puppet(true);
        r.apply(recorded_frame(host));
        r.l.on_sim_step(guest.at());
        host.reset();
        host.recorder.see(hp, host.at());
        host.commit(1, 0, 9);
        r.apply(recorded_frame(host, 10));
        expect(!r.l.on_sim_step(guest.at()) && guest.get<float>(PUBLISHED) == 50 &&
                   has(r.feed(), "the host is in its next session"),
               "the host's next session is not written into the one that was shown");
        guest.reset();
        expect(r.l.on_sim_step(guest.at()), "it waits for this game's next session");
        guest.commit(1, 0, 3);
        r.tick(guest.at());
        expect(!r.l.on_sim_step(guest.at()) && guest.x(0, 5) == host.x(0, 5) && guest.sim[ROWS + ROW_SECOND] == 9,
               "and shows there");
    }
    {
        PuppetRig r;
        Fake hp;
        SimImage host(hp, 20);
        host.commit(7, 0, 1);
        host.put(sim::CARS + CAR_LAP, int32_t(8));
        host.recorder.see(hp, host.at());
        std::string frame = host.recorder.frame(hp, host.at(), 9, "1.11.0"), bytes, why;
        auto data = swofty::json::parse(frame);
        expect(ws::unbase64(data["seconds"][0]["data"].as_string(), &bytes), "the frame's second is base64");
        auto s = decode(bytes, 20, &why);
        expect(s && s->cars[0].lap == 7, "a second is read as it finishes, not after the next step has moved the cars on");
        host.commit(8, 0, 1);
        frame = host.recorder.frame(hp, host.at(), 9, "1.11.0");
        expect(has(frame, "\"second\":7") && has(frame, "\"second\":8"), "a frame repeats the second before its new one");
        expect(host.recorder.frame(hp, host.at(), 9, "1.11.0").empty(), "with no new second there is nothing to send");
    }
    {
        PuppetRig r;
        SimImage host(r.p, 20);
        host.commit(1, 0, 1);
        r.control();
        r.tick(host.at());
        host.put(sim::SESSION_TYPE, uint8_t(5));
        host.commit(2, 0, 2);
        host.put(NEXT, 2.0f);
        r.ev.got.clear();
        r.tick(host.at());
        expect(r.ev.has(SWOFTY_F1M_EVENT_RACE_TICK, "\"second\":2") && r.ev.has(SWOFTY_F1M_EVENT_RACE_TICK, "\"session_type\":5"),
               "the session's last second goes out although no step follows it");
        r.ev.got.clear();
        r.tick(host.at());
        host.put(NEXT, 3.0f);
        r.tick(host.at());
        expect(!r.ev.has(SWOFTY_F1M_EVENT_RACE_TICK, ""), "and each second goes out once");
    }
}

// The weekend a finish goes into, as the game's own tick leaves it while a session runs.
struct WeekendImage {
    std::vector<uint8_t> data = std::vector<uint8_t>(0x2e900, 0);
    WeekendImage(Fake &p, uintptr_t sim)
    {
        using namespace f1m::recording;
        p.allow(data.data(), data.size());
        std::memcpy(data.data() + WEEKEND_SIM, &sim, 8);
        data[WEEKEND_STATE] = STATE_RUNS;
        data[WEEKEND_PHASE] = PHASE_RUNS;
        data[WEEKEND_SESSION] = SESSION_RUNS;
    }
    uintptr_t at() { return reinterpret_cast<uintptr_t>(data.data()); }
};

static void puppet_finish()
{
    using namespace f1m;
    using namespace f1m::recording;
    struct Rig {
        Fake p;
        SimImage guest{p, 20};
        WeekendImage weekend{p, guest.at()};
        Puppet puppet;
        std::vector<Puppet::Result> cars;
        std::vector<std::vector<uint8_t>> laps;
        Rig()
        {
            guest.commit(1, 0, 1);
            guest.put(CLASSIFIED_NUM, int32_t(20));
            guest.sim[sim::SESSION_TYPE] = 2;
            puppet.set_build("1.11.0");
            puppet.set_rate_at(p.layout.rate);
            // The last car won, the first came last.
            for (unsigned i = 0; i < 20; i++)
                cars.push_back({20 - i, 80.0f + float(20 - i) * 0.25f});
            puppet.ticked(p, guest.at());
            puppet.set_on(true);
        }
        Status finish(std::optional<int64_t> stage = 9, int64_t host = 9, int64_t now = 1000)
        {
            return puppet.finish(p, guest.at(), weekend.at(), stage, host, cars, now);
        }
        std::string state() { return puppet.feed().state; }
        uint8_t over() { return guest.sim[sim::SESSION_TYPE]; }
    };
    auto refused = [](const char *what, auto change, Code code = Code::refused) {
        Rig r;
        std::optional<int64_t> stage = 9;
        change(r, stage);
        const auto before = r.guest.sim;
        expect(r.finish(stage).code == code && r.guest.sim == before, what);
        expect(r.puppet.step(r.p, r.guest.at(), 9), "and the guest's session goes on");
    };
    refused("finish needs begin", [](Rig &r, auto &) { r.puppet.set_on(false); });
    refused("a result of another stage is refused", [](Rig &, auto &stage) { stage = 7; });
    refused("a result is refused when this game's stage is not known", [](Rig &, auto &stage) { stage.reset(); });
    refused("a session that is ending is left alone", [](Rig &r, auto &) { r.weekend.data[WEEKEND_END] = 2; });
    refused("a session that is over is left alone", [](Rig &r, auto &) { r.guest.sim[sim::SESSION_TYPE] = 5; });
    refused("the set-up screen is refused", [](Rig &r, auto &) { r.weekend.data[WEEKEND_SESSION] = 1; });
    refused("a weekend of another sim is refused", [](Rig &r, auto &) { r.weekend.data[WEEKEND_SIM] ^= 1; });
    refused("a place twice is refused", [](Rig &r, auto &) { r.cars[3].place = r.cars[4].place; });
    refused("a place past the field is refused", [](Rig &r, auto &) { r.cars[0].place = 21; });
    refused("a car short is refused", [](Rig &r, auto &) { r.cars.pop_back(); });
    refused("a best lap that is not a number is refused",
            [](Rig &r, auto &) { r.cars[2].best_lap = std::numeric_limits<float>::quiet_NaN(); });
    {
        Rig r;
        r.guest.task[TASK_PENDING] = 1;
        expect(r.finish().code == Code::busy && r.over() == 2, "while the sim computes a second it is busy");
        r.guest.task[TASK_PENDING] = 0;
        Fake hp;
        SimImage host(hp, 20);
        host.commit(50, 0, 1);
        std::string why;
        expect(r.puppet.take(r.p, r.guest.at(), recorded_frame(host), &why).has_value() && r.finish().code == Code::busy,
               "while the host's last second waits it is busy");
        expect(!r.puppet.step(r.p, r.guest.at(), 9) && r.finish().ok(), "once that is in the result goes in");
        expect(r.guest.get<float>(PUBLISHED) == 50 && r.over() == STATE_OVER, "over the host's last second");
    }
    {
        Rig r;
        expect(r.finish().ok() && r.over() == STATE_OVER && r.state() == "ending",
               "with no second shown the result alone leaves the session over");
        bool order = true;
        for (unsigned i = 0; i < 20; i++)
            order = order && r.guest.car<uint8_t>(i, CAR_PLACE) == 19 - i && r.guest.get<uint8_t>(ORDER + i) == 19 - i &&
                    r.guest.get<uintptr_t>(ORDER_CARS + i * 8) == car_block(r.guest.at(), 19 - i);
        expect(order && r.guest.get<int32_t>(CLASSIFIED_NUM) == 0, "in the host's order, which the game classifies anew");
        expect(r.guest.get<int32_t>(LAP_STORE + LAPS + 8) == 0, "a race's lap times are left alone");
        expect(!r.puppet.step(r.p, r.guest.at(), 9), "and the guest's own sim does not go on");
        expect(r.finish().code == Code::refused, "a second finish is refused");
        r.puppet.follow_finish(r.p, r.weekend.at(), 1000 + Puppet::FINISH_MS - 1);
        expect(r.state() == "ending", "until the game acts it is ending");
        r.weekend.data[WEEKEND_END] = 2;
        r.puppet.follow_finish(r.p, r.weekend.at(), 1000 + Puppet::FINISH_MS + 1);
        expect(r.state() == "ended" && r.over() == STATE_OVER, "once the game begins its end it is ended");
        expect(r.finish().code == Code::refused, "and stays finished");
        r.guest.reset();
        expect(r.puppet.step(r.p, r.guest.at(), 9) && r.state() == "dropped", "the next session is the guest's own again");
    }
    {
        Rig r;
        r.finish();
        r.puppet.follow_finish(r.p, r.weekend.at(), 1000 + Puppet::FINISH_MS);
        expect(r.state() == "failed" && r.over() == 2, "an end the game does not begin fails, and cannot come later");
        r.puppet.follow_finish(r.p, r.weekend.at(), 1000 + 9 * Puppet::FINISH_MS);
        expect(r.state() == "failed" && r.finish().code == Code::refused && !r.puppet.step(r.p, r.guest.at(), 9),
               "once: it is not tried again and the guest's own sim stays still");
    }
    {
        Rig r;
        Fake hp;
        SimImage host(hp, 20);
        std::string why;
        auto show = [&](unsigned second, float rate) {
            host.put(hp.layout.rate, rate);
            host.commit(second, 0, 1);
            return r.puppet.take(r.p, r.guest.at(), recorded_frame(host), &why).has_value();
        };
        expect(show(50, 4) && r.puppet.rate_wanted() == 0, "before the host's race shows its playback rate waits");
        r.puppet.step(r.p, r.guest.at(), 9);
        expect(r.puppet.rate_wanted() == 4, "once it shows the rate is the host's");
        r.puppet.rate_set(4);
        expect(show(51, 0) && r.puppet.rate_wanted() == 0, "once, and a host's pause is not taken for a rate");
        expect(show(52, 2) && r.puppet.rate_wanted() == 2, "a new rate is followed");
    }
    {
        Rig r;
        r.finish();
        SimImage next(r.p, 20);
        uintptr_t other = next.at();
        std::memcpy(r.weekend.data.data() + WEEKEND_SIM, &other, sizeof other);
        r.puppet.follow_finish(r.p, r.weekend.at(), 1000 + Puppet::FINISH_MS);
        expect(r.over() == STATE_OVER, "a session the weekend no longer has is not written to");
    }
    {
        Rig r;
        r.finish();
        r.puppet.follow_finish(r.p, 0, 1100);
        expect(r.state() == "ended", "a weekend the game has left is ended");
    }
    {
        Rig r;
        r.laps.resize(20);
        unsigned grown = 0;
        r.p.fns[0x77] = [&](uintptr_t array, uintptr_t, uintptr_t) {
            size_t car = (array - r.guest.at() - LAP_STORE - LAPS) / LAP_STORE_STRIDE;
            r.laps[car].assign(4 * LAP_SIZE, 0);
            r.p.allow(r.laps[car].data(), r.laps[car].size());
            uintptr_t base = LAP_STORE + car * LAP_STORE_STRIDE + LAPS;
            grown += r.guest.get<int32_t>(base + 8) == 1;
            r.guest.put(base, SimImage::address(r.laps[car]));
            r.guest.put(base + 0xc, int32_t(4));
            return uintptr_t(0);
        };
        std::swap(r.cars[0].place, r.cars[1].place);
        expect(r.finish(5, 5).code == Code::refused && !grown, "in qualifying places that do not follow the times are refused");
        std::swap(r.cars[0].place, r.cars[1].place);
        r.cars[0].best_lap = 0;
        r.cars[1].best_lap = r.cars[2].best_lap;
        expect(r.finish(5, 5).code == Code::refused, "and without a way to grow the game's lap times");
        r.puppet.set_grow_laps(0x77);
        expect(r.finish(5, 5).ok() && grown == 19, "in qualifying each car with a time gets the host's");
        auto when = [&](unsigned car) {
            float v;
            std::memcpy(&v, r.laps[car].data(), 4);
            return v;
        };
        uint32_t ms;
        std::memcpy(&ms, r.laps[19].data() + 4, 4);
        expect(ms == 80250 && r.laps[19][8] == 19 && when(19) < 0, "in milliseconds, set before any clock");
        expect(when(2) < when(1), "of two equal times the host's first is the older");
        expect(r.guest.get<int32_t>(LAP_STORE + LAPS + 8) == 0 &&
                   r.guest.get<int32_t>(LAP_STORE + LAP_STORE_STRIDE + LAPS + 8) == 1,
               "and one without a time has none");
    }
    // The second and third qualifying: the game's list has the cars that got through, not in the order they finish in.
    struct Knockout : Rig {
        Knockout(int32_t through)
        {
            // Cars 19 down to 20 - through take part; the rest keep the places they went out in.
            guest.put(ORDER_NUM, through);
            for (int32_t i = 0; i < through; i++)
                guest.put(ORDER + static_cast<size_t>(i), uint8_t(20 - through + i));
            for (auto &c : cars)
                c.best_lap = 0;
        }
    };
    for (int32_t through : {15, 10}) {
        Knockout r(through);
        expect(r.finish(6, 6).ok() && r.over() == STATE_OVER, "a knockout result ends the session of the cars that take part");
        bool order = r.guest.get<int32_t>(ORDER_NUM) == through;
        for (int32_t i = 0; i < 20; i++) {
            const auto at = static_cast<size_t>(i);
            order = order && r.guest.get<uintptr_t>(ORDER_CARS + at * 8) == car_block(r.guest.at(), unsigned(19 - i)) &&
                    r.guest.get<uint8_t>(ORDER + at) == (i < through ? 19 - i : i);
        }
        expect(order, "in the host's order, with every car placed and the list as long as it was");
    }
    {
        Knockout r(15);
        std::swap(r.cars[4].place, r.cars[5].place);
        const auto before = r.guest.sim;
        const auto status = r.finish(6, 6);
        expect(status.code == Code::refused && r.guest.sim == before, "one with an eliminated car among them is refused");
        r.guest.put(ORDER + 1, uint8_t(5));
        std::swap(r.cars[4].place, r.cars[5].place);
        expect(r.finish(6, 6).code == Code::refused, "and so is a list that has a car twice");
    }
    {
        Knockout r(15);
        expect(r.finish(9, 9).code == Code::refused, "outside qualifying every car takes part");
        r.guest.put(ORDER_NUM, int32_t(0));
        expect(r.finish(6, 6).code == Code::refused, "and a list of none has no result");
    }
}

// A second of a real session, from the host's core over what the room makes of its order to the guest's game.
static void real_practice()
{
    using namespace f1m;
    using namespace f1m::recording;
    namespace real = practice_second;
    Fake hp;
    SimImage host(hp, 20);
    host.commit(1, 0, 1);
    for (unsigned i = 0; i < 20; i++) {
        uint8_t *car = host.actors[i].data() + cardata::CAR_DATA;
        std::memcpy(car + cardata::RACE_POS, &real::PLACES[i], 4);
        std::memcpy(car + cardata::BEST_LAP, &real::BEST_LAPS[i], 4);
    }
    const std::string recording =
        "{\"v\": 2, \"build\": \"1.11.0\", \"track\": " + std::to_string(real::TRACK) +
        ", \"segments\": " + std::to_string(real::SEGMENTS) + ", \"stage\": 1, \"clock\": " + std::to_string(real::SECOND - 1) +
        ", \"rate\": 1, \"seconds\": [{\"second\": " + std::to_string(real::SECOND) + ", \"data\": \"" + real::DATA + "\"}]}";
    const std::string frame = frame_json(hp, host.at(), {}, {}, recording);
    swofty::json::Error err;
    const auto read = swofty::json::parse(frame, &err);
    std::vector<Puppet::Result> result(20);
    std::set<int64_t> places;
    for (const auto &c : *read["cars"].if_array()) {
        places.insert(c["position"].as_int());
        result[static_cast<size_t>(c["index"].as_int())] = {static_cast<unsigned>(c["position"].as_int()),
                                                            static_cast<float>(c["times"]["best_lap"].as_double())};
    }
    expect(err.ok() && places.size() == 20 && *places.begin() == 1 && *places.rbegin() == 20 && result[13].place == 1,
           "a frame of a real practice has the places 1 to 20, each once, though one car alone has a time");

    Fake p;
    SimImage guest(p, 20, 400);
    guest.commit(1, 0, 1);
    guest.session[SESSION_TRACK_ID] = real::TRACK;
    guest.segments.assign(size_t(real::SEGMENTS) * 0x98, 0);
    p.allow(guest.segments.data(), guest.segments.size());
    guest.put_track(TRACK_SEGMENTS, SimImage::address(guest.segments));
    guest.put_track(TRACK_SEGMENT_COUNT, real::SEGMENTS);
    guest.put(sim::SESSION_TYPE, uint8_t(1));
    guest.put(CLASSIFIED_NUM, int32_t(20));
    WeekendImage weekend{p, guest.at()};
    Puppet puppet;
    puppet.set_build("1.11.0");
    puppet.set_rate_at(p.layout.rate);
    puppet.ticked(p, guest.at());
    puppet.set_on(true);
    auto in_order = [&] {
        bool same = true;
        for (unsigned i = 0; i < 20; i++) {
            const auto place = static_cast<uint8_t>(real::PLACES[i]);
            same = same && guest.get<uint8_t>(sim::CARS + i * sim::CAR_STRIDE + CAR_PLACE) == place &&
                   guest.sim[ORDER + place] == i && guest.get<uintptr_t>(ORDER_CARS + place * 8u) == car_block(guest.at(), i);
        }
        return same;
    };
    std::string why;
    const int32_t weather = guest.get<int32_t>(WEATHER_NUM);
    expect(puppet.take(p, guest.at(), frame, &why).has_value(), "the guest's game takes the real second");
    expect(!puppet.step(p, guest.at(), 1) && guest.get<float>(PUBLISHED) == float(real::SECOND) && in_order(),
           "and shows its cars in the host's order, the leader too");
    expect(guest.get<int32_t>(WEATHER_NUM) == weather, "with the weather left alone, which an older core does not send");
    for (unsigned i = 0; i < 20; i++)
        guest.put(sim::CARS + i * sim::CAR_STRIDE + CAR_PLACE, uint8_t(0));
    expect(puppet.finish(p, guest.at(), weekend.at(), 1, 1, result, 1000).ok() && in_order() &&
               guest.get<uint8_t>(sim::SESSION_TYPE) == STATE_OVER,
           "the order made from the host's frame ends the guest's practice, with the places the host's game has");
}

// A game of a room in the race of its weekend, with the hooks and the queue its core has there.
struct RoomGame {
    PuppetRig r;
    SimImage own;
    uintptr_t weekend = 0;
    std::vector<uint8_t> screen = std::vector<uint8_t>(0x100, 0);

    explicit RoomGame(const Layout &layout, uint8_t weekend_stage = 9, const char *off = nullptr, int32_t seconds = 200)
        : r(layout, {}, off), own(r.p, 20, seconds)
    {
        using namespace f1m;
        using namespace f1m::recording;
        World &w = r.world;
        weekend = w.obj(0x2eb00, w.cls("RaceWeekendManager"), "RaceWeekendManager_0");
        uintptr_t stages = w.obj(0x40, 0, "stages"), stage = w.obj(0x40, 0, "stage");
        w.put(w.race_mode + state::SIM_MODE_WEEKEND, weekend);
        w.put(weekend + state::WEEKEND_STAGES + state::STAGES_ARRAY, stages);
        w.put(weekend + state::WEEKEND_STAGES + state::STAGES_CURRENT, int32_t{0});
        w.put(stages, stage);
        w.put(stage + state::STAGE_VALUE, weekend_stage);
        w.put(weekend + WEEKEND_SIM, own.at());
        w.put(weekend + WEEKEND_STATE, uint8_t(STATE_RUNS));
        w.put(weekend + WEEKEND_PHASE, uint8_t(PHASE_RUNS));
        w.put(weekend + WEEKEND_SESSION, uint8_t(SESSION_RUNS));
        w.allow_all(r.p);
        own.put(sim::SESSION_TYPE, uint8_t(2));
        own.put(r.p.layout.rate, 1.0f);
        r.p.allow(screen.data(), screen.size());
        const uintptr_t self = own.at();
        std::memcpy(screen.data() + sim::HANDLER_SIM, &self, sizeof self);
        r.p.fns[at(r.rows, "race.cmd.set_playback_rate")] = [this](uintptr_t, uintptr_t, uintptr_t) {
            own.put(r.p.layout.rate, r.p.last_float);
            return uintptr_t(0);
        };
        w.show(self);
        r.l.on_engine_tick();
        r.l.on_registrar(SimImage::address(screen));
    }
    // The event the core has for the room about the second that just finished.
    std::string finished()
    {
        r.ev.got.clear();
        r.tick(own.at());
        for (const auto &[event, json] : r.ev.got)
            if (event == SWOFTY_F1M_EVENT_RACE_TICK)
                return json;
        return {};
    }
    float rate() const { return own.get<float>(r.p.layout.rate); }
};

// What the log says of a press on Continue in the weekend: where the game stands then, and again when no session came of it.
static void session_start(const Layout &layout)
{
    using namespace f1m;
    using namespace f1m::recording;
    RoomGame g(layout, 1);
    World &w = g.r.world;
    const uintptr_t events = w.obj(0x2c0, w.cls("GameEventManager"), "GameEventManager_0"),
                    cinematics = w.obj(0x340, 0, "cinematics");
    w.allow_all(g.r.p);
    std::vector<std::vector<uint8_t>> actors(20, std::vector<uint8_t>(0x980, 0));
    for (unsigned i = 0; i < 20; i++) {
        actors[i][state::ACTOR_LOADED] = state::ACTOR_ALL_LOADED;
        g.r.p.allow(actors[i].data(), actors[i].size());
        g.own.put(cardata::CAR_ACTORS + i * 8, SimImage::address(actors[i]));
    }
    w.put(g.weekend + state::WEEKEND_EVENT_MANAGER, events);
    w.put(g.weekend + state::WEEKEND_CINEMATICS, cinematics);
    w.put(g.weekend + state::WEEKEND_ENTERED, uint8_t{1});
    w.put(g.weekend + state::WEEKEND_VIEW, cinematics);
    w.put(g.weekend + state::WEEKEND_SCREEN, uint8_t{24});
    w.put(g.weekend + state::WEEKEND_STEP, uint8_t{0});
    g.own.put(state::SIM_SESSION_STATE, uint8_t{0});
    auto ask = [&] {
        std::string json;
        swofty::json::Error err;
        return g.r.l.session_start(&json).ok() ? swofty::json::parse(json, &err) : swofty::json::Value();
    };
    auto v = ask();
    expect(v["screen"].as_int() == 24 && !v["pressed"].as_bool() && v["weekend_stage"].as_int() == 1 &&
               v["session_state"].as_int() == 0 && v["waits_for"].is_null() && v["cars_loading"].if_array()->empty(),
           "a game on Session options says so, with nothing that holds it");
    actors[3][state::ACTOR_LOADED] = 0x1f;
    v = ask();
    expect(v["waits_for"].as_string() == "cars" && v["cars_loading"].if_array()->size() == 1 &&
               (*v["cars_loading"].if_array())[0].as_int() == 3,
           "a car that still loads is named");
    w.put(events + state::EVENT_MANAGER_DAYS_LEFT, int32_t{2});
    expect(ask()["waits_for"].as_string() == "days", "days that still pass come before the cars, as in the game's tick");
    w.put(g.weekend + state::WEEKEND_ENTERED, uint8_t{0});
    expect(ask()["waits_for"].as_string() == "not_entered", "a weekend that has not begun comes first");
    w.put(g.weekend + state::WEEKEND_ENTERED, uint8_t{1});
    w.put(events + state::EVENT_MANAGER_DAYS_LEFT, int32_t{0});
    for (auto [playing, is] : {std::pair<uint8_t, bool>{0, false}, {3, true}, {state::CINEMATIC_OVER, false}}) {
        w.put(cinematics + state::CINEMATICS_STATE, playing);
        expect(ask()["cinematic"].as_bool() == is, "a cinematic counts while it plays, not once it is over");
    }
    actors[3][state::ACTOR_LOADED] = state::ACTOR_ALL_LOADED;
    w.put(g.weekend + state::WEEKEND_STEP, state::STEP_AFTER_CINEMATIC);
    expect(ask()["waits_for"].is_null(), "a cinematic that is over holds nothing");
    w.put(cinematics + state::CINEMATICS_STATE, uint8_t{3});
    expect(ask()["waits_for"].as_string() == "cinematic", "a step that waits for the cinematic says so");
    w.put(g.weekend + state::WEEKEND_VIEW, uintptr_t{0});
    expect(ask()["waits_for"].as_string() == "no_view", "a weekend without its view waits for that");
    w.put(g.weekend + state::WEEKEND_CINEMATICS, uintptr_t{0});
    w.put(g.weekend + state::WEEKEND_EVENT_MANAGER, uintptr_t{0});
    v = ask();
    expect(v["cinematic"].is_null() && v["days_left"].is_null(), "what does not read is null, not 0");

    auto lines = [&](const char *what) {
        return std::count_if(g.r.lines.begin(), g.r.lines.end(), [&](const std::string &l) { return has(l, what); });
    };
    const char *PRESS = "race.start: a press to go on", *NOTHING = "race.start: no session yet";
    expect(g.r.l.on_stage_proceed(g.weekend) && lines(PRESS) == 1 && has(g.r.lines.back(), "\"screen\":24"),
           "a press goes through and the log names the page it came from");
    check::pass_time(9'000);
    g.r.l.on_engine_tick();
    expect(lines(NOTHING) == 0, "a start gets its ten seconds");
    check::pass_time(1'500);
    g.r.l.on_engine_tick();
    check::pass_time(20'000);
    g.r.l.on_engine_tick();
    expect(lines(NOTHING) == 1, "then the log says once that no session came of it");
    g.r.l.on_stage_proceed(g.weekend);
    g.own.put(state::SIM_SESSION_STATE, uint8_t{1});
    check::pass_time(11'000);
    g.r.l.on_engine_tick();
    expect(lines(PRESS) == 2 && lines(NOTHING) == 1, "a session that runs by then is worth no line");
}

// What happens in the host's race comes to a guest once, in its second, whatever becomes of a frame.
static void race_events(const Layout &host_build, const Layout &guest_build)
{
    using namespace f1m;
    using namespace f1m::recording;
    using events::Event;
    const std::string who = std::string(host_build.build) + " hosts " + guest_build.build + ": ";
    auto ok = [&](bool good, const char *what) { expect(good, (who + what).c_str()); };
    constexpr uint8_t RED = 0x36, SPIN = 0x1a, WALL = 0x1c, LEAVES = 0x12, TYRE = 0x1e, ERS = 0x4f;
    std::array<uint8_t, 16> raw{};
    RoomGame host(host_build), guest(guest_build);
    for (RoomGame *g : {&host, &guest}) {
        g->own.session[sim::TEAM_COUNT] = 10;
        for (unsigned i = 0; i < 20; i++)
            g->own.put(sim::CARS + i * sim::CAR_STRIDE + sim::CAR_TEAM, uint8_t(i >> 1));
        for (unsigned team = 0; team < 10; team++) {
            const int64_t id = team == 1 ? 4 : 20 + team;
            std::memcpy(g->own.session.data() + sim::TEAMS + team * sim::TEAM_STRIDE, &id, sizeof id);
        }
    }
    host.r.p.allow(raw.data(), raw.size());
    guest.r.p.allow(raw.data(), raw.size());
    const int64_t host_team = 20, guest_team = 4;
    std::memcpy(host.own.session.data() + sim::PLAYER_TEAM_ID, &host_team, sizeof host_team);
    std::memcpy(guest.own.session.data() + sim::PLAYER_TEAM_ID, &guest_team, sizeof guest_team);
    guest.own.put(sim::PLAYER_TEAM, uint8_t(1));
    std::vector<Event> got;
    guest.r.l.on_host_event([&](const Event &e) { got.push_back(e); });
    auto happens = [&](RoomGame &g, uint8_t type, uint8_t car, uint8_t other = 0xff, uint64_t data = 0) {
        std::memcpy(raw.data() + events::DATA, &data, sizeof data);
        raw[events::TYPE] = type;
        raw[events::CAR] = car;
        raw[events::OTHER] = other;
        g.r.l.on_race_event(reinterpret_cast<uintptr_t>(raw.data()));
    };
    // The guest's race plays on to where the host's is: its seconds go in as its clock gets near them.
    auto shows = [&](RoomGame &g) {
        for (float was = -1; was != g.own.get<float>(PUBLISHED);) {
            was = g.own.get<float>(PUBLISHED);
            g.own.put(CLOCK, host.own.get<float>(CLOCK));
            g.r.l.on_sim_step(g.own.at());
            g.r.tick(g.own.at());
        }
        g.r.l.on_engine_tick();
    };
    auto types = [&] {
        std::string s;
        for (const Event &e : std::exchange(got, {}))
            s += std::to_string(e.type) + "@" + std::to_string(e.second) + " ";
        return s;
    };
    auto listed = [](const std::string &frame) {
        swofty::json::Error err;
        const auto f = swofty::json::parse(frame, &err);
        const auto *list = err.ok() ? f["events"]["list"].if_array() : nullptr;
        return list ? list->size() : size_t(0);
    };
    auto run_of = [](const std::string &frame) {
        swofty::json::Error err;
        const auto run = swofty::json::parse(frame, &err)["events"]["run"];
        return run.is_int() ? run.as_int() : int64_t(0);
    };
    host.own.commit(1, 900000, 1);
    host.r.tick(host.own.at());
    happens(host, RED, 0xff);
    host.r.control(4);
    guest.r.l.puppet(true, 4);
    guest.own.commit(1, 900000, 1);
    guest.r.tick(guest.own.at());
    unsigned n = 2;
    auto second = [&] {
        host.own.commit(n, 0, uint8_t(n), 40000);
        n++;
        return host.finished();
    };

    std::string frame = second();
    ok(!has(frame, "\"events\""), "a frame without anything new has no field, nor is what came before the room in it");
    ok(guest.r.apply(frame).ok(), "the guest takes it");
    shows(guest);
    happens(host, SPIN, 2, 0xff, 0x1122334455667788);
    happens(host, ERS, 0);
    happens(host, 0xf0, 0);
    frame = second();
    ok(listed(frame) == 1, "an event of the list goes with the next frame, one that is not on it does not");
    ok(guest.r.apply(frame).ok() && guest.r.apply(frame).ok(), "the same frame may come twice");
    shows(guest);
    shows(guest);
    ok(got.size() == 1 && got[0].type == SPIN && got[0].car == 2 && got[0].other == 0xff && got[0].data == 0x1122334455667788,
       "the event is handed out once, whole");
    got.clear();

    happens(host, RED, 200, 77);
    second();
    frame = second();
    ok(guest.r.apply(frame).ok(), "a frame was lost");
    shows(guest);
    ok(got.size() == 1 && got[0].type == RED && got[0].car == 0xff && got[0].other == 0xff,
       "the next one still brings its event, without a car that is not there");
    got.clear();
    for (unsigned i = 0; i < 6; i++) {
        frame = second();
        if (i < 5 && guest.r.apply(frame).ok())
            shows(guest);
    }
    ok(got.empty() && !has(frame, "\"events\""), "after some seconds the host stops repeating it");
    ok(guest.r.apply(frame).ok(), "the guest goes on");
    shows(guest);

    happens(host, TYRE, 2);
    happens(host, TYRE, 4);
    ok(guest.r.apply(second()).ok(), "damage to two teams' tyres");
    shows(guest);
    ok(got.size() == 1 && got[0].car == 2, "only the car's own player is told");
    got.clear();
    for (unsigned i = 0; i < 6; i++) {
        guest.r.apply(second());
        shows(guest);
    }
    for (uint8_t type : {uint8_t(0x49), uint8_t(0x4a)})
        for (uint8_t car = 0; car < 20; car++)
            happens(host, type, car, 0xff, 0x402);
    frame = second();
    ok(listed(frame) == 4, "wear goes out for the guest's two cars alone");
    ok(guest.r.apply(frame).ok(), "worn parts and tyres");
    shows(guest);
    ok(got.size() == 4 && got[0].type == 0x49 && got[0].car == 2 && got[1].car == 3 && got[3].type == 0x4a && got[3].car == 3 &&
           got[0].data == 0x402,
       "are the guest's to know");
    got.clear();

    // The guest leaves and is back in the same room at once.
    happens(host, WALL, 4);
    frame = second();
    ok(guest.r.apply(frame).ok(), "a crash");
    shows(guest);
    ok(types() == std::to_string(WALL) + "@" + std::to_string(n - 2) + " ", "is handed out");
    guest.r.l.puppet(false, 4);
    guest.r.l.puppet(true, 5);
    guest.r.l.on_engine_tick();
    ok(guest.r.apply(frame).ok() && guest.r.apply(second()).ok(), "back in the room");
    shows(guest);
    ok(got.empty(), "the crash does not come again");

    // The chassis (part 7) and the engine cover (part 4) of car 2.
    host.own.put(sim::CARS + 2 * sim::CAR_STRIDE + events::CAR_LEVELS, uint8_t(2));
    host.own.put(sim::CARS + 2 * sim::CAR_STRIDE + events::CAR_LEVELS + 3, uint8_t(3));
    happens(host, events::BODY_DAMAGE, 2, 0xff, 0x3207);
    happens(host, events::BODY_DAMAGE, 2, 0xff, 0x3204);
    ok(guest.r.apply(second()).ok(), "damage to the body");
    shows(guest);
    ok(got.size() == 2 && got[0].level == uint8_t(2) && got[1].level == uint8_t(3), "comes with the level the host's car has");
    got.clear();
    host.own.put(sim::CARS + 2 * sim::CAR_STRIDE + events::CAR_LEVELS, uint8_t(9));
    happens(host, events::BODY_DAMAGE, 2, 0xff, 0x3207);
    happens(host, events::BODY_DAMAGE, 0xff, 0xff, 0x3207);
    ok(guest.r.apply(second()).ok(), "a level that isn't one");
    shows(guest);
    ok(got.empty(), "or no car: nothing is sent");
    for (unsigned i = 0; i < 6; i++) {
        ok(guest.r.apply(second()).ok(), "the race goes on");
        shows(guest);
    }

    // Many at once.
    for (unsigned i = 0; i < 100; i++)
        happens(host, LEAVES, uint8_t(i % 20));
    happens(host, WALL, 2);
    happens(host, RED, 0xff);
    for (unsigned i = 0; i < 100; i++)
        happens(host, SPIN, uint8_t(4 + i % 16));
    frame = second();
    ok(listed(frame) == events::MAX_EVENTS && has(frame, "," + std::to_string(WALL) + ",2,") &&
           has(frame, "," + std::to_string(RED) + ",255,"),
       "of too many the host keeps the red flag and the crash of a player's car");
    ok(guest.r.apply(frame).ok(), "the second goes in");
    shows(guest);
    ok(got.size() == events::MAX_EVENTS, "the guest gets those");
    for (const uint8_t type : {0x15, 0x24, 0x25, 0x67})
        ok(events::rank(type, true) > events::rank(WALL, false), "what only makes a replay goes before any message");
    got.clear();
    ok(guest.r.apply(second()).ok(), "and");
    shows(guest);
    ok(got.empty(), "none of them twice");

    // Nothing of the guest's own goes anywhere.
    happens(guest, RED, 0xff);
    ok(!has(guest.finished(), "\"events\"") && got.empty(), "a guest sends none of its own");

    // The host's game starts again, in the same second.
    const int64_t before = run_of(frame);
    events::Sender other;
    std::memset(raw.data(), 0xff, raw.size());
    raw[events::TYPE] = RED;
    other.saw(host.r.p, host.own.at(), reinterpret_cast<uintptr_t>(raw.data()), [](uint8_t) { return false; });
    std::string again = "{\"events\":" + other.due(host.r.p, host.own.at()) + "}";
    ok(before > 0 && run_of(again) > before && has(again, "\"list\":[[1,"), "a host's game that was started again counts anew");
    events::Receiver in;
    std::string why;
    in.take(guest.r.p, guest.own.at(), frame, n, &why);
    in.reached(n);
    in.take(guest.r.p, guest.own.at(), again, n, &why);
    ok(why.empty() && in.reached(n).size() == 1, "and the guest takes its events at once");

    // Those that waited for this game's race, or for its return to the room.
    const auto waits = [&](const std::vector<std::pair<int64_t, uint8_t>> &list) {
        events::Receiver r;
        int64_t number = 1;
        for (const auto &[at_second, type] : list) {
            const std::string one = "{\"events\":{\"run\":1,\"list\":[[" + std::to_string(number++) + "," +
                                    std::to_string(at_second) + "," + std::to_string(type) + ",255,255,0,0]]}}";
            r.take(guest.r.p, guest.own.at(), one, 0, &why);
        }
        return r;
    };
    std::vector<std::pair<int64_t, uint8_t>> list{{1, RED}};
    for (int64_t s = 2; s <= 60; s++)
        list.push_back({s, SPIN});
    auto late = waits(list);
    const auto first = late.reached(60);
    ok(why.empty() && first.size() == 6 && first[0].event.second == 55 && first[0].told && first[0].shown && !late.waiting(),
       "a guest that comes into the race is told of the last five seconds, not of all that waited");
    list.assign({{59, RED}});
    for (unsigned i = 0; i < 80; i++)
        list.push_back({60, SPIN});
    const auto crowd = waits(list).reached(60);
    ok(crowd.size() == events::MAX_WAITING && crowd[0].event.type == RED && crowd[0].told &&
           static_cast<unsigned>(std::ranges::count_if(crowd, [](const events::Reached &r) { return r.told; })) ==
               events::MAX_MESSAGES &&
           crowd.back().told && !crowd[1].told,
       "of more messages than there is room for, the red flag is told, and the newest of the rest");
    list.insert(list.begin(), {2, RED});
    const auto after = waits(list).reached(60, events::Jump{1, 60}, 1);
    ok(!after.empty() && after[0].event.second == 59 && after[0].told && !after[0].shown && after.back().shown &&
           !after.back().told,
       "after a jump as well, once, and it is not one for the replays");

    auto give = [&](const std::string &field) {
        for (unsigned i = 0; i < 6; i++) {
            frame = second();
            if (i < 5 && guest.r.apply(frame).ok())
                shows(guest);
        }
        ok(!has(frame, "\"events\""), "none is due");
        frame.insert(frame.size() - 1, ",\"events\":" + field);
        const bool in = guest.r.apply(frame).ok();
        shows(guest);
        return in;
    };
    const std::string far = "[100,1,54,255,255,0,0]";
    for (const std::string &bad :
         {std::string("3"), std::string("{}"), "{\"run\":0,\"list\":[" + far + "]}", "{\"run\":\"1\",\"list\":[" + far + "]}",
          "[" + far + "]", std::string("{\"run\":7,\"list\":[[1,2,54,255,255,0]]}"),
          std::string("{\"run\":7,\"list\":[[1,2,54,255,255,0,0,0]]}"),
          std::string("{\"run\":7,\"list\":[[1,2,300,255,255,0,0]]}"), std::string("{\"run\":7,\"list\":[[1,2,54,30,255,0,0]]}"),
          std::string("{\"run\":7,\"list\":[[1,2,54,255,-1,0,0]]}"), std::string("{\"run\":7,\"list\":[[1,2.5,54,255,255,0,0]]}"),
          std::string("{\"run\":7,\"list\":[[1,2,54,255,255,4294967296,0]]}"),
          std::string("{\"run\":7,\"list\":[[1,2,32,2,255,7,0]]}"), std::string("{\"run\":7,\"list\":[[1,2,32,2,255,7,0,4]]}"),
          std::string("{\"run\":7,\"list\":[[1,2,32,255,255,7,0,1]]}")})
        ok(give(bad) && got.empty(), "events that are not laid out as expected are left out, and the second still goes in");
    // One good event with a bad one after it.
    auto at = [&](int64_t number, int64_t second_of, unsigned type) {
        return "[" + std::to_string(number) + "," + std::to_string(second_of) + "," + std::to_string(type) + ",2,255,0,0]";
    };
    const int64_t soon = n + 5;
    ok(give("{\"run\":7,\"list\":[" + at(1, soon, SPIN) + ",[2,1]]}") && got.empty(), "all of them or none");
    ok(give("{\"run\":7,\"list\":[" + at(2, n + 5, SPIN) + "," + at(1, n + 5, RED) + "]}") && got.empty(), "and in their order");
    ok(give("{\"run\":7,\"list\":[" + at(1, n + 5, ERS) + "," + at(2, n + 5, 0xf0) + "," + at(3, n + 5, RED) + "]}") &&
           got.size() == 1 && got[0].type == RED,
       "a type this core does not hand out is passed over, as from a newer host");
    got.clear();
    ok(give("{\"run\":7,\"list\":[" + at(3, n + 5, SPIN) + "]}") && got.empty(), "a number that was there is not taken again");
    ok(give("{\"run\":7,\"list\":[" + at(4, n - 2, SPIN) + "]}") && got.empty(), "one that comes too late is not shown");
    ok(give("{\"run\":7,\"list\":[" + at(5, n + 9, SPIN) + "]}") && got.empty(), "one ahead of the race on screen waits");
    for (unsigned i = 0; i < 3; i++) {
        ok(guest.r.apply(second()).ok(), "the race goes on");
        shows(guest);
    }
    ok(got.empty(), "and goes on waiting");
    ok(guest.r.apply(second()).ok(), "until its second");
    shows(guest);
    ok(got.size() == 1 && got[0].second == int64_t(n - 1), "which is when it is handed out");
    got.clear();
    ok(give("{\"run\":" + std::to_string(before) + ",\"list\":[" + at(9000, n + 5, RED) + "]}") && got.empty(),
       "nothing comes of a run that was left behind");
}

// A guest's session stands before its lights, or runs, in the seconds the host's does.
static void race_state(const Layout &layout)
{
    using namespace f1m;
    using namespace f1m::recording;
    RoomGame host(layout), guest(layout);
    unsigned n = 1;
    auto second = [&](uint8_t state) {
        host.own.put(sim::SESSION_TYPE, state);
        host.own.commit(n, 0, uint8_t(n));
        n++;
        return host.finished();
    };
    auto state_at = [&](float clock) {
        guest.own.put(sim::CLOCK, clock);
        guest.r.tick(guest.own.at());
        return int(guest.own.get<uint8_t>(sim::SESSION_TYPE));
    };
    host.r.control(4);
    guest.own.commit(1, 0, 1);
    guest.r.tick(guest.own.at());
    guest.r.l.puppet(true, 4);
    bool all = true;
    for (uint8_t state : {2, 2, 2, 1, 1, 2, 2, 1, 3, 3})
        all = guest.r.apply(second(state)).ok() && all;
    expect(all && state_at(0) == 2, "before the host's race is on screen the guest's session has its own state");
    guest.r.l.on_sim_step(guest.own.at());
    // Only the last two went in, and what the host's state was before them is known all the same.
    guest.own.put(sim::SESSION_TYPE, uint8_t(2));
    expect(state_at(3.2f) == 1, "the lights are out in the host's second");
    expect(state_at(4.9f) == 1 && state_at(5.1f) == 2, "a restart waits for its lights again");
    guest.r.l.host_state(false, 9);
    expect(state_at(7.5f) == 2, "off, the state stays");
    guest.r.l.closed(9);
    expect(state_at(7.6f) == 1, "until the connection that turned it off is gone");
    expect(state_at(9.5f) == 1, "the end of the host's race is not taken over");
    guest.own.put(sim::SESSION_TYPE, uint8_t(STATE_OVER));
    expect(state_at(9.6f) == int(STATE_OVER), "nor is a session that is over opened again");
}

// A guest's own race stands before its lights until the host's runs.
static void race_start_hold(const Layout &layout)
{
    using namespace f1m;
    using namespace f1m::recording;
    enum class Ends { host, runs, told, gone, left, late };
    for (Ends ends : {Ends::host, Ends::runs, Ends::told, Ends::gone, Ends::left, Ends::late}) {
        RoomGame host(layout), guest(layout);
        const uintptr_t at = guest.own.at();
        const auto lines = [&](std::string_view what) {
            return std::count_if(guest.r.lines.begin(), guest.r.lines.end(),
                                 [&](const std::string &l) { return l.find(what) != std::string::npos; });
        };
        const auto stands = [&] { return guest.r.l.race_delta(at, 0.02f) == 0; };
        unsigned n = 1;
        auto second = [&] {
            host.own.commit(n, 0, uint8_t(n), 100);
            n++;
            return host.finished();
        };
        host.r.control(4);
        guest.own.commit(1, 0, 1);
        guest.r.tick(at);
        guest.r.l.puppet(true, 4);
        expect(!stands(), "a guest's own start runs as ever");
        guest.r.l.hold_start(true, 9);
        guest.own.put(sim::SESSION_TYPE, uint8_t(0));
        expect(!stands(), "a race that is not at its lights yet is not held");
        int64_t held_ms = 0;
        const auto poll = [&] {
            check::pass_time(500);
            guest.r.l.on_engine_tick();
        };
        poll();
        guest.r.ev.got.clear();
        guest.own.put(sim::SESSION_TYPE, STATE_LIGHTS);
        expect(stands(), "its first step at the lights is held");
        for (int i = 0; i < 3; i++, held_ms += 500)
            poll();
        expect(std::count_if(guest.r.ev.got.begin(), guest.r.ev.got.end(),
                             [](const auto &e) {
                                 return e.first == SWOFTY_F1M_EVENT_STATE_CHANGED &&
                                        e.second.find("\"session_state\":2") != std::string::npos;
                             }) == 1,
               "held, it still says once that it is at its lights: the host waits for that");
        unsigned pauses = 0;
        guest.r.p.fns[::at(guest.r.rows, "race.cmd.sim_pause")] = [&](uintptr_t, uintptr_t, uintptr_t) {
            pauses++;
            return uintptr_t(0);
        };
        Answer stand;
        expect(guest.r.l.puppet_stand("{\"clock\": 0, \"why\": \"loading\"}", stand.done()).ok(), "the host stands as well");
        guest.r.l.on_engine_tick();
        expect(stand.called && stand.status.ok() && pauses == 0 && stands(), "which leaves a held guest as it is");
        expect(stands() && stands() && lines("waits at the lights") == 1, "it stands at its lights, and the log says so once");
        expect(guest.r.apply(second()).ok() && guest.r.apply(second()).ok() && stands(), "a host that has only begun holds it");
        if (ends == Ends::host)
            expect(guest.r.apply(second()).ok(), "the host's race runs");
        if (ends == Ends::runs) {
            RoomGame qualifying(layout, 7);
            qualifying.r.control(4);
            qualifying.own.put(sim::SESSION_TYPE, STATE_RACES);
            qualifying.own.commit(2, 0, 2, 100);
            expect(guest.r.apply(qualifying.finished()).ok() && stands(), "a session that is no race lets nobody go");
            RoomGame started(layout);
            started.r.control(4);
            started.own.put(sim::SESSION_TYPE, STATE_RACES);
            started.own.commit(1, 0, 1, 100);
            expect(guest.r.apply(started.finished()).ok(), "the first second of a race that runs");
        }
        if (ends == Ends::told)
            guest.r.l.hold_start(false, 9);
        // The launcher's one connection, which began the puppet as well.
        if (ends == Ends::gone) {
            guest.r.l.closed(9);
            guest.r.l.closed(4);
        }
        if (ends == Ends::left)
            guest.r.l.puppet(false, 4);
        if (ends == Ends::late) {
            check::pass_time(300000);
            expect(stands(), "with the host gone it stands as long as whoever asked for it wants, as with the host's pause");
            check::pass_time(Puppet::HOLD_START_MS - 1 - held_ms - 300000);
            expect(stands(), "just under its limit");
            check::pass_time(1);
        }
        expect(!stands() && !stands() && lines("this game's start goes on") == 1, "then it goes on, with one line");
        const bool again = ends == Ends::told || ends == Ends::gone || ends == Ends::left;
        if (ends == Ends::gone || ends == Ends::left) {
            guest.r.l.hold_start(true, 9);
            expect(!stands(), "a hold without the puppet does nothing");
            guest.r.l.puppet(true, 4);
            expect(!stands(), "nor does one from before a begin of another connection");
        }
        guest.r.l.hold_start(true, 9);
        expect(stands() == again, "one that was let go is held again by a launcher that is back, one that started is not");
        if (again) {
            check::pass_time(Puppet::HOLD_START_MS - 1);
            expect(stands(), "with its whole limit");
            host.own.put(sim::SESSION_TYPE, STATE_RACES);
            expect(guest.r.apply(second()).ok() && !stands(), "until the host's race runs");
            guest.r.l.hold_start(false, 9);
            guest.r.l.hold_start(true, 9);
            expect(!stands(), "and that start is over");
        }
        guest.own.put(sim::SESSION_TYPE, STATE_RACES);
        expect(!stands(), "nor while it races");
    }
}

// A guest whose game comes to the race late, as after a restart of it: nothing of the host's went in before.
struct LateJoin {
    static constexpr unsigned AT = 4000;
    static constexpr uint8_t OWN_CAR = 2;
    RoomGame host, guest;
    unsigned next = AT - 1;
    // Type and car of each message the guest's game was given.
    std::vector<std::pair<uint8_t, uint8_t>> told;
    explicit LateJoin(const Layout &layout) : host(layout), guest(layout)
    {
        using namespace f1m;
        for (unsigned i = 0; i < 20; i++)
            guest.own.put(sim::CARS + i * sim::CAR_STRIDE + sim::CAR_TEAM, uint8_t(i >> 1));
        guest.own.put(sim::PLAYER_TEAM, uint8_t(OWN_CAR >> 1));
        World &w = guest.r.world;
        const uintptr_t manager = w.obj(0x600, w.cls("RaceSimNotificationsManager"), "RaceSimNotificationsManager_0");
        w.put(w.race_mode + state::SIM_MODE_COMMS, manager);
        w.put(manager + events::MANAGER_SIM, guest.own.at());
        w.allow_all(guest.r.p);
        guest.r.p.fns[at(guest.r.rows, "race.puppet.events")] = [this](uintptr_t, uintptr_t event, uintptr_t) {
            std::array<uint8_t, events::EVENT_SIZE> e{};
            std::memcpy(e.data(), reinterpret_cast<const void *>(event), e.size());
            told.emplace_back(e[events::TYPE], e[events::CAR]);
            return uintptr_t(0);
        };
        guest.r.p.fns[at(guest.r.rows, "race.cmd.sim_pause")] = [](uintptr_t, uintptr_t, uintptr_t) { return uintptr_t(0); };
        host.r.control(4);
        host.own.put(sim::SESSION_TYPE, recording::STATE_RACES);
        guest.own.put(sim::SESSION_TYPE, recording::STATE_RACES);
        guest.own.commit(1, 0, 1);
        guest.r.tick(guest.own.at());
        guest.r.l.puppet(true, 4, true);
    }
    // The host's next second. Its cars drive near 0, where a float still tells centimetres apart.
    std::string second(const std::string &happened = {})
    {
        host.own.commit(next, -10.0f * float(f1m::recording::FPS * (AT - 1)), uint8_t(next), 400);
        next++;
        return with(host.finished(), happened);
    }
    static std::string with(std::string frame, const std::string &happened)
    {
        if (!happened.empty())
            frame.insert(frame.size() - 1, ",\"events\":{\"run\":7,\"list\":[" + happened + "]}");
        return frame;
    }
    bool steps()
    {
        const bool own = guest.r.l.on_sim_step(guest.own.at());
        guest.r.tick(guest.own.at());
        guest.r.l.on_engine_tick();
        return own;
    }
    // Two of the host's seconds come and the guest's game asks for its next one.
    bool joins(const std::string &happened = {})
    {
        return guest.r.apply(second()).ok() && guest.r.apply(second(happened)).ok() && !steps() && attached() &&
               shown() == float(next - 1);
    }
    // Whether the host's race is on screen: puppeted() is true as soon as the guest is told to show one.
    bool attached() { return has(guest.r.feed(), "\"attached\":true"); }
    float shown() const { return guest.own.get<float>(f1m::recording::PUBLISHED); }
    float clock() const { return guest.own.get<float>(f1m::recording::CLOCK); }
    // The game's own Tick, a frame at a time.
    void plays(float seconds)
    {
        using namespace f1m::recording;
        for (float t = 0; t < seconds; t += 0.02f) {
            const float delta = guest.r.l.race_delta(guest.own.at(), 0.02f);
            if (delta > 0)
                guest.own.put(CLOCK, std::min(clock() + delta, shown() - 1.0f / 30));
            if (guest.own.get<float>(NEXT) - clock() < 0.5f)
                guest.r.l.on_sim_step(guest.own.at());
            guest.r.tick(guest.own.at());
            guest.r.l.on_engine_tick();
        }
    }
    bool stand(const std::string &clock)
    {
        Answer a;
        guest.r.l.puppet_stand("{\"clock\": " + clock + "}", a.done());
        guest.r.l.on_engine_tick();
        return a.status.ok();
    }
};

// Such a guest shows the host's race from its newest second on, whatever state that race is in.
static void race_joined_late(const Layout &layout)
{
    using namespace f1m;
    using namespace f1m::recording;
    constexpr unsigned AT = LateJoin::AT;
    {
        LateJoin g(layout);
        SimImage &host = g.host.own, &guest = g.guest.own;
        host.rain = 0.75f;
        const std::string before = g.second(), newest = g.second();
        expect(g.guest.r.apply(before).ok() && g.guest.r.apply(newest).ok(), "a guest that comes late takes the host's seconds");
        Fake &p = g.guest.r.p;
        p.writes = p.written = 0;
        const auto from = std::chrono::steady_clock::now();
        const bool own = g.guest.r.l.on_sim_step(guest.at());
        const std::chrono::duration<double, std::milli> took = std::chrono::steady_clock::now() - from;
        std::printf("a first join at second %u: %zu bytes in %zu writes, %.1f ms on this machine with the test's memory\n", AT,
                    p.written, p.writes, took.count());
        expect(!own && g.shown() == float(AT) && guest.get<float>(NEXT) == float(AT) && g.clock() == float(AT - 2),
               "its first second is the host's, however late, and its clock is there at once");
        expect(guest.get<int32_t>(ROW_NUM) == int32_t(AT + 1) && guest.get<int32_t>(TIMELINE_NUM) == int32_t(AT + 1) &&
                   guest.get<int32_t>(WEATHER_NUM) == int32_t(AT + 1),
               "every count is the host's");
        const auto same = [&](unsigned n, unsigned of) {
            return !std::memcmp(&guest.sim[ROWS + n * ROW_SECOND], &host.sim[ROWS + of * ROW_SECOND], 20 * ROW_STRIDE) &&
                   guest.sim[TIMELINE + n * TIMELINE_STRIDE] == host.sim[TIMELINE + of * TIMELINE_STRIDE] &&
                   !std::memcmp(&guest.sim[WEATHER + n * WEATHER_STRIDE], &host.sim[WEATHER + of * WEATHER_STRIDE],
                                WEATHER_STRIDE);
        };
        bool filled = same(AT, AT);
        for (unsigned n = 2; n < AT; n++)
            filled = filled && same(n, AT - 1);
        expect(filled, "all the seconds it missed have a row, those of the first one shown");
        const auto none = [&](uintptr_t at, size_t n) {
            return std::all_of(guest.sim.begin() + long(at), guest.sim.begin() + long(at + n), [](uint8_t b) { return !b; });
        };
        expect(guest.sim[ROWS + ROW_SECOND] == 1 && none(ROWS + (AT + 1) * ROW_SECOND, ROW_SECOND) &&
                   none(TIMELINE + (AT + 1) * TIMELINE_STRIDE, TIMELINE_STRIDE) &&
                   none(WEATHER + (AT + 1) * WEATHER_STRIDE, WEATHER_STRIDE),
               "its own second before them and what lies past the newest stay as they were");
        bool drawn = true;
        for (unsigned f = (AT - 2) * FPS; f < AT * FPS; f++)
            for (unsigned i = 0; i < 20; i++)
                drawn = drawn && std::fabs(guest.x(f, i) - host.x(f, i)) < 0.1f;
        expect(drawn, "the cars are where the host has them");
        bool every = true;
        for (int i = 0; i < 10; i++) {
            every = g.guest.r.apply(g.second()).ok() && every;
            const float was = g.clock();
            g.plays(1);
            every = every && g.clock() > was && g.clock() < was + 2.1f;
        }
        expect(every && g.shown() > float(AT + 7) && float(g.next - 1) - g.clock() < Puppet::most_late(1),
               "and its race runs on with the host's, without a jump");
        expect(g.attached() && has(g.guest.r.feed(), "\"showing\""), "which the feed says");
    }
    {
        LateJoin g(layout);
        g.host.own.put(sim::SESSION_TYPE, STATE_LIGHTS);
        expect(g.joins() && g.guest.own.get<uint8_t>(sim::SESSION_TYPE) == STATE_LIGHTS,
               "a guest that comes while a red flag has the race back at its lights stands at them too");
        g.guest.r.apply(g.second());
        g.plays(1);
        g.host.own.put(sim::SESSION_TYPE, STATE_RACES);
        for (int i = 0; i < 4; i++) {
            g.guest.r.apply(g.second());
            g.plays(1);
        }
        expect(g.guest.own.get<uint8_t>(sim::SESSION_TYPE) == STATE_RACES && g.shown() > float(AT + 2), "and races on with it");
    }
    for (bool has_safety : {true, false}) {
        LateJoin g(layout);
        SimImage &host = g.host.own, &guest = g.guest.own;
        const float at[7] = {0, 0, 0, 1, 777, 5, 6};
        for (unsigned f = 0; f < SimImage::FRAMES; f++)
            std::memcpy(host.safety.data() + f * POSE_STRIDE, at, sizeof at);
        if (!has_safety)
            guest.put(SAFETY_POSES, uintptr_t(0));
        const auto untouched = guest.safety;
        expect(g.joins() && guest.get<uint32_t>(sim::FLAGS) == uint8_t(AT),
               "a guest that comes behind the safety car has the session's flags");
        bool there = true;
        for (unsigned f = (AT - 2) * FPS; f < AT * FPS; f++) {
            float x = 0;
            std::memcpy(&x, guest.safety.data() + (f % SimImage::FRAMES) * POSE_STRIDE + POSE_POSITION, sizeof x);
            there = there && std::fabs(x - 777) < 0.1f;
        }
        expect(has_safety ? there : guest.safety == untouched,
               has_safety ? "and the safety car where the host has it" : "a session without one takes the rest all the same");
    }
    {
        LateJoin g(layout);
        SimImage &host = g.host.own, &guest = g.guest.own;
        const std::array<unsigned, 3> out{0, 4, 5};
        for (unsigned car : {4u, 5u})
            host.pits[car] = 3;
        for (unsigned i = 0; i < 20; i++)
            guest.put(sim::CARS + i * sim::CAR_STRIDE + CAR_RUN, uint8_t(1));
        guest.put(RUNNING, int32_t(20));
        bool same = g.joins();
        for (unsigned i = 0; i < 20; i++) {
            const uint8_t run = guest.car<uint8_t>(i, CAR_RUN);
            same = same && run == host.car<uint8_t>(i, CAR_RUN) &&
                   (run > 1) == (std::find(out.begin(), out.end(), i) != out.end()) &&
                   guest.car<uint8_t>(i, CAR_PLACE) == 19 - i && guest.sim[ORDER + i] == 19 - i;
        }
        expect(same && guest.get<int32_t>(RUNNING) == 17,
               "cars that retired before it came are out, and not among those running");
        g.guest.r.apply(g.second());
        g.plays(2);
        expect(guest.car<uint8_t>(4, CAR_RUN) == 3 && guest.get<int32_t>(RUNNING) == 17, "and stay so");
    }
    constexpr uint8_t RED = 0x36, SAFETY_CAR = 0x26, OUT = 0x47;
    for (const auto &[type, car, what] :
         {std::tuple{RED, events::NO_CAR, "the red flag"}, std::tuple{SAFETY_CAR, events::NO_CAR, "the safety car"},
          std::tuple{OUT, LateJoin::OWN_CAR, "its own car that is out"}}) {
        const std::string named = std::to_string(type) + "," + std::to_string(car);
        const auto event = [&named](unsigned second) { return "[1," + std::to_string(second) + "," + named + ",255,0,0]"; };
        LateJoin old(layout), again(layout);
        // Known gap: only a jump of a game that is in the race already says what still holds of older ones.
        expect(old.joins(event(AT - 100)) && old.told.empty(),
               (std::string("known gap: ") + what + " from before a guest came is not told, though it still holds").c_str());
        expect(again.joins(event(AT)) && again.told == std::vector{std::pair{type, car}},
               (std::string(what) + " is told when it comes with the second the guest joins at").c_str());
        // The room takes the host's seconds as soon as there is a session, which can be long before its first step.
        for (bool waits : {false, true}) {
            LateJoin g(layout);
            const auto frame = [&](bool with) { return g.second(with ? event(g.next) : std::string()); };
            bool taken = true;
            std::string newest;
            for (int i = 0; i < 8; i++) {
                newest = frame(!waits);
                taken = g.guest.r.apply(newest).ok() && taken;
            }
            expect(taken && !g.attached() && !g.steps() && g.attached(), "a guest that has the host's seconds for 8 s joins");
            if (waits) {
                std::string answer;
                expect(g.guest.r.apply(LateJoin::with(newest, event(g.next - 1)), &answer).ok() && has(answer, "\"seconds\":0") &&
                           g.told.empty(),
                       "a frame with no new second brings no message, and its answer says so");
            }
            for (int i = 0; i < 3; i++) {
                taken = g.guest.r.apply(frame(true)).ok() && taken;
                g.plays(1);
            }
            if (waits)
                expect(taken && g.told == std::vector{std::pair{type, car}},
                       (std::string(what) + " that first comes once the guest is attached is told, and once").c_str());
            else
                expect(taken && g.told.empty(),
                       (std::string("known gap: ") + what + " that came 8 s before that is not told, nor under its number again")
                           .c_str());
        }
    }
    for (bool sent_again : {false, true}) {
        LateJoin g(layout);
        g.second();
        // The newest second the host made before it paused. A paused host makes no other.
        const std::string newest = g.second();
        const float stood = float(AT) - 0.75f;
        const auto runs = [&] { return g.guest.r.l.race_delta(g.guest.own.at(), 0.02f) > 0; };
        g.guest.own.put(sim::SESSION_TYPE, STATE_LIGHTS);
        g.guest.r.l.hold_start(true, 4);
        expect(g.stand("3999.25") && !runs(), "a guest that comes to a paused host and is held stands at its lights");
        g.guest.r.l.hold_start(false, 4);
        g.guest.own.put(sim::SESSION_TYPE, STATE_RACES);
        expect(runs() && g.steps() && !g.attached(),
               "known gap: one that is not held drives its own race, for it has nothing of the paused host's to show");
        if (sent_again) {
            expect(g.guest.r.apply(newest).ok() && !g.steps() && g.attached(),
                   "the host's newest frame, sent again, is all it needs to show the host's race");
            g.plays(4);
            expect(std::fabs(g.clock() - stood) < 0.001f && !runs(), "and it stands where the host does");
        }
        expect(g.stand("null"), "the host goes on");
        for (int i = 0; i < 3; i++) {
            g.guest.r.apply(g.second());
            g.steps();
            g.plays(1);
        }
        expect(g.attached() && g.clock() > stood + 1 && float(g.next - 1) - g.clock() < Puppet::most_late(1),
               "and the guest with it");
    }
}

// The game's side of a restart's camera: its handler's code and its views.
struct RestartRig {
    static constexpr uintptr_t VIEWS_AT = 0x5f, VIEW_AT = 0x6c, FAR = 0x100000, WORLD = 0x7000, VIEWS = 0x7100;
    RoomGame &g;
    unsigned looks = 0, views = 0;

    uintptr_t code(uintptr_t off) const { return reinterpret_cast<uintptr_t>(g.r.restart_code.data()) + off; }
    void state(uint8_t s) { g.own.put(f1m::sim::SESSION_TYPE, s); }
    void fn(uintptr_t at, uintptr_t target, Fn does)
    {
        const auto rel = static_cast<int32_t>(target - at - 5);
        g.r.restart_code[at] = 0xe8;
        std::memcpy(g.r.restart_code.data() + at + 1, &rel, sizeof rel);
        g.r.p.fns[code(target)] = std::move(does);
    }
    explicit RestartRig(RoomGame &game_) : g(game_)
    {
        g.r.p.allow(g.r.restart_code.data(), g.r.restart_code.size());
        fn(VIEWS_AT, FAR, [this](uintptr_t w, uintptr_t, uintptr_t) {
            looks++;
            return w == WORLD ? VIEWS : uintptr_t(0);
        });
        fn(VIEW_AT, FAR * 2, [this](uintptr_t v, uintptr_t which, uintptr_t again) {
            expect(v == VIEWS && which == f1m::restart::RESTART_VIEW && !again, "the camera takes the view of a restart");
            views++;
            return uintptr_t(1);
        });
        g.own.put(f1m::restart::WORLD, uintptr_t(WORLD));
        g.own.put(f1m::restart::KIND, f1m::restart::KIND_RACE);
    }
    // The guest shows a race of the host's that runs.
    void joins(RoomGame &host)
    {
        host.r.control(4);
        g.own.commit(1, 0, 1);
        g.r.tick(g.own.at());
        g.r.l.puppet(true, 4);
        for (unsigned n = 1; n <= 3; n++) {
            host.own.put(f1m::sim::SESSION_TYPE, f1m::recording::STATE_RACES);
            host.own.commit(n, 0, uint8_t(n), 400);
            expect(g.r.apply(host.finished()).ok(), "the host's seconds come");
        }
        g.r.l.on_sim_step(g.own.at());
        state(f1m::recording::STATE_RACES);
        g.r.l.on_engine_tick();
    }
    // How often the view is set in a restart.
    unsigned restarts()
    {
        const unsigned before = views;
        for (uint8_t s : {f1m::recording::STATE_RACES, f1m::recording::STATE_LIGHTS, f1m::recording::STATE_LIGHTS}) {
            state(s);
            g.r.l.on_engine_tick();
        }
        return views - before;
    }
    long lines(std::string_view what) const
    {
        return std::count_if(g.r.lines.begin(), g.r.lines.end(),
                             [&](const std::string &l) { return l.find(what) != std::string::npos; });
    }
};

// A guest takes the camera view of a restart after a red flag, and nothing else of it.
static void race_restart(const Layout &layout)
{
    using namespace f1m;
    using namespace f1m::recording;
    using namespace f1m::restart;
    {
        RoomGame host(layout), guest(layout);
        RestartRig rig(guest);
        rig.joins(host);
        expect(rig.restarts() == 0 && rig.looks == 0, "nobody asked for it, so nothing of the game is called");
        guest.r.l.restart_camera(true, 9);
        guest.r.l.on_engine_tick();
        expect(rig.views == 0, "turned on at the lights it does not begin in the middle");
        const int page = *reinterpret_cast<const uint8_t *>(guest.weekend + WEEKEND_STATE);
        expect(rig.restarts() == 1, "the view is set once");
        expect(*reinterpret_cast<const uint8_t *>(guest.weekend + WEEKEND_STATE) == page &&
                   guest.own.get<uint8_t>(sim::SESSION_TYPE) == STATE_LIGHTS,
               "the page and the session's state stay");
        expect(rig.restarts() == 1 && rig.lines("restart camera is set") == 2, "the next restart has it as well");
        guest.own.put(KIND, uint8_t(3));
        expect(rig.restarts() == 0, "qualifying has none");
        guest.own.put(KIND, KIND_SPRINT);
        expect(rig.restarts() == 1, "a sprint has it");
        rig.state(STATE_RACES);
        guest.r.l.on_engine_tick();
        guest.r.l.restart_camera(false, 9);
        rig.state(STATE_LIGHTS);
        guest.r.l.on_engine_tick();
        guest.r.l.restart_camera(true, 9);
        guest.r.l.on_engine_tick();
        expect(rig.views == 3 && rig.restarts() == 1, "nor does one that came while it was off");
        guest.r.l.closed(9);
        expect(rig.restarts() == 0, "off with the connection that asked for it");
        guest.r.l.restart_camera(true, 9);
        rig.state(STATE_RACES);
        guest.r.l.on_engine_tick();
        guest.r.l.puppet(false, 4);
        expect(rig.restarts() == 0, "a session closed in the middle has none");
        expect(rig.lines("off for this session") == 0, "none of it is an error");
    }
    for (uintptr_t fault : {RestartRig::FAR, RestartRig::FAR * 2}) {
        RoomGame host(layout), guest(layout);
        RestartRig rig(guest);
        rig.joins(host);
        guest.r.l.restart_camera(true, 9);
        const Fn works = std::exchange(guest.r.p.fns[rig.code(fault)], {});
        guest.r.p.fns.erase(rig.code(fault));
        expect(rig.restarts() == 0 && rig.lines("off for this session") == 1, "a fault turns it off");
        guest.r.p.fns[rig.code(fault)] = works;
        expect(rig.restarts() == 0 && rig.lines("off for this session") == 1, "for the rest of the session");
    }
    RoomGame host(layout), guest(layout);
    RestartRig rig(guest);
    rig.joins(host);
    guest.r.l.restart_camera(true, 9);
    guest.r.restart_code[RestartRig::VIEW_AT] = 0x90;
    expect(rig.restarts() == 0 && rig.looks == 0 && rig.lines("not laid out as expected") == 1,
           "code that is another is not called");
}

// A launcher that hangs keeps its connection: a hold it has to renew ends soon after it last did.
static void race_start_hold_renewed(const Layout &layout)
{
    using namespace f1m;
    using namespace f1m::recording;
    for (bool renews : {true, false}) {
        RoomGame guest(layout);
        const uintptr_t at = guest.own.at();
        const auto stands = [&] { return guest.r.l.race_delta(at, 0.02f) == 0; };
        const auto lines = [&](std::string_view what) {
            return std::count_if(guest.r.lines.begin(), guest.r.lines.end(),
                                 [&](const std::string &l) { return l.find(what) != std::string::npos; });
        };
        guest.own.commit(1, 0, 1);
        guest.r.tick(at);
        guest.own.put(sim::SESSION_TYPE, STATE_LIGHTS);
        guest.r.l.puppet(true, 4);
        guest.r.l.hold_start(true, 4, renews);
        expect(stands(), "it stands at its lights");
        for (int i = 0; i < 60; i++) {
            check::pass_time(3000);
            if (renews)
                guest.r.l.hold_start(true, 4, true);
            expect(stands(), "for as long as its launcher says so");
        }
        check::pass_time(Puppet::HOLD_RENEW_MS - 1);
        expect(stands(), "a launcher that is late lets nobody go");
        check::pass_time(1);
        expect(stands() == !renews, "one that hangs does, and one that never renews keeps its long limit");
        expect(!renews || (!stands() && lines("this game's start goes on: its launcher no longer asks for it") == 1),
               "with one line that says why");
        guest.r.l.hold_start(true, 4, renews);
        expect(stands() == !renews, "a launcher that wakes up again does not stop a start that goes on");
    }
    // The race is there only after the launcher hung.
    RoomGame guest(layout);
    const uintptr_t at = guest.own.at();
    guest.own.commit(1, 0, 1);
    guest.r.tick(at);
    guest.r.l.puppet(true, 4);
    guest.r.l.hold_start(true, 4, true);
    check::pass_time(Puppet::HOLD_RENEW_MS);
    guest.own.put(sim::SESSION_TYPE, STATE_LIGHTS);
    expect(guest.r.l.race_delta(at, 0.02f) != 0, "a hold that ran out before the lights holds nothing at them");
}

// Only the module that shows the session now can hold its start, whatever the one before it asked for.
static void race_start_hold_swap(const Layout &layout)
{
    using namespace f1m;
    using namespace f1m::recording;
    enum class Old { never, closes_first, closes_later };
    for (Old old : {Old::never, Old::closes_first, Old::closes_later})
        for (bool knows : {false, true}) {
            RoomGame guest(layout);
            const uintptr_t at = guest.own.at();
            const auto stands = [&] { return guest.r.l.race_delta(at, 0.02f) == 0; };
            guest.own.commit(1, 0, 1);
            guest.r.tick(at);
            guest.own.put(sim::SESSION_TYPE, STATE_LIGHTS);
            guest.r.l.puppet(true, 4);
            expect(!stands(), "a module that never asks holds nothing");
            if (old != Old::never) {
                guest.r.l.hold_start(true, 4);
                expect(stands(), "one that asks holds it");
            }
            if (old == Old::closes_first) {
                guest.r.l.closed(4);
                expect(!stands(), "its end lets the start go");
            }
            guest.r.l.puppet(true, 5);
            expect(!stands(), "the hold of the module before does not go on");
            if (knows) {
                guest.r.l.hold_start(true, 5);
                expect(stands(), "the next one asks for itself");
                guest.r.l.puppet(true, 5);
                expect(stands(), "and keeps it when it begins again");
            }
            guest.r.l.closed(4);
            expect(stands() == knows, "the late end of the one before changes nothing");
            guest.r.l.closed(5);
            expect(!stands(), "and with the last one it is over");
        }
}

// A host that pauses before its race is on the guest's screen holds the guest's own start as well.
static void race_stand_before_shown(const Layout &layout)
{
    using namespace f1m;
    using namespace f1m::recording;
    enum class Ends { drives, ended, gone, swapped, crossed };
    for (auto [ends, loads] : {std::pair(Ends::drives, false),
                               {Ends::drives, true},
                               {Ends::ended, true},
                               {Ends::gone, true},
                               {Ends::swapped, true},
                               {Ends::crossed, true}}) {
        RoomGame host(layout), guest(layout);
        const uintptr_t at = guest.own.at();
        unsigned n = 1;
        float clock = 0;
        const auto near = [](float a, float b) { return std::fabs(a - b) < 0.05f; };
        const auto second = [&](float metres) {
            host.own.commit(n, 0, uint8_t(n), metres);
            n++;
            return host.finished();
        };
        // What the game's own Tick does with the time it gets.
        const auto runs = [&](float seconds) {
            const float from = clock;
            for (float t = 0; t < seconds; t += 0.02f) {
                clock += guest.r.l.race_delta(at, 0.02f);
                guest.own.put(sim::CLOCK, clock);
                guest.r.l.on_sim_step(at);
            }
            return clock - from;
        };
        const auto stand = [&](const char *json) {
            Answer a;
            guest.r.l.puppet_stand(json, a.done());
            guest.r.l.on_engine_tick();
            return a.status.ok();
        };
        host.r.control(4);
        guest.own.commit(1, 0, 1);
        guest.r.tick(at);
        guest.own.put(sim::SESSION_TYPE, STATE_LIGHTS);
        guest.r.l.puppet(true, 4, true);
        // A game that still loads the race has no cars, and takes none of the host's seconds.
        const uint8_t cars = guest.own.session[sim::COUNT];
        if (loads)
            guest.own.session[sim::COUNT] = 0;
        bool taken = true;
        for (int i = 0; i < 7; i++)
            taken = guest.r.apply(second(100)).ok() == !loads && taken;
        expect(taken && stand("{\"clock\": 7.5}"), "the host pauses at second 7, which the guest's game takes");
        // The guest's race is there only now.
        guest.own.session[sim::COUNT] = cars;
        guest.own.put(sim::CLOCK, 9.0f);
        clock = 9;
        expect(near(runs(1), 1), "a guest that is not through its lights yet goes on to them");
        guest.own.put(sim::SESSION_TYPE, STATE_RACES);
        clock = 0;
        guest.own.put(sim::CLOCK, clock);
        expect(near(runs(15), 7.5f), "the guest's own start goes as far as the host's race");
        expect(runs(9) == 0, "and stands there while nothing comes, as with a lost link");
        expect(stand("{\"clock\": 7.5}") && runs(1) == 0, "nor does hearing of the pause again start it");
        if (ends == Ends::drives) {
            expect(stand("{\"clock\": null}") && near(runs(1), 1), "it goes on with the host");
            expect(stand("{\"clock\": 8}") && runs(1) == 0 && near(clock, 8.5f), "one ahead of the host stands where it is");
            expect(stand("{\"clock\": null}") && guest.r.apply(second(400)).ok() && !guest.r.l.on_sim_step(at),
                   "past the start it shows the host's race");
        }
        if (ends == Ends::ended)
            guest.r.l.puppet(false, 4);
        if (ends == Ends::gone)
            guest.r.l.closed(4);
        // An older module takes over, after the newer one closed its connection or before.
        if (ends == Ends::swapped)
            guest.r.l.closed(4);
        if (ends == Ends::swapped || ends == Ends::crossed)
            guest.r.l.puppet(true, 5);
        if (ends == Ends::crossed)
            guest.r.l.closed(4);
        if (ends != Ends::drives)
            expect(near(runs(1), 1), "a guest whose room is over, or whose module can't free it, has its race back");
        if (ends == Ends::swapped || ends == Ends::crossed) {
            expect(guest.r.apply(second(100)).ok() && stand("{\"clock\": 7.5}") && near(runs(1), 1),
                   "an older module's pause holds no race of its own");
            guest.r.l.closed(5);
            guest.r.l.puppet(true, 6, true);
            expect(guest.r.apply(second(100)).ok() && stand("{\"clock\": 7.5}") && runs(1) == 0, "and a newer one's does again");
        }
    }
    // An older module never says that it frees its guest.
    {
        RoomGame host(layout), guest(layout);
        host.r.control(4);
        guest.own.commit(1, 0, 1);
        guest.r.tick(guest.own.at());
        guest.r.l.puppet(true, 4);
        host.own.commit(1, 0, 1, 100);
        Answer a;
        expect(guest.r.apply(host.finished()).ok(), "a guest of an older module takes the host's race");
        guest.r.l.puppet_stand("{\"clock\": 1}", a.done());
        guest.own.put(sim::SESSION_TYPE, STATE_RACES);
        guest.own.put(sim::CLOCK, 5.0f);
        guest.r.l.on_engine_tick();
        guest.r.l.on_sim_step(guest.own.at());
        expect(a.status.ok() && guest.r.l.race_delta(guest.own.at(), 0.02f) == 0.02f, "and its own start goes on as before");
    }
    // Another session than the host's is the guest's own affair.
    RoomGame host(layout), guest(layout, 7);
    host.r.control(4);
    guest.own.commit(1, 0, 1);
    guest.r.tick(guest.own.at());
    guest.r.l.puppet(true, 4, true);
    host.own.commit(1, 0, 1, 100);
    Answer a;
    expect(guest.r.apply(host.finished()).ok(), "a guest in qualifying hears of the host's race");
    guest.r.l.puppet_stand("{\"clock\": 1}", a.done());
    guest.own.put(sim::SESSION_TYPE, STATE_RACES);
    guest.own.put(sim::CLOCK, 5.0f);
    guest.r.l.on_engine_tick();
    guest.r.l.on_sim_step(guest.own.at());
    expect(a.status.ok() && guest.r.l.race_delta(guest.own.at(), 0.02f) == 0.02f, "and its own session goes on");
}

// The weather a game made for its session and the race page that shows it.
struct SkyRig {
    static constexpr int32_t STEPS = 60;
    SimImage &sim;
    std::vector<uint8_t> plan = std::vector<uint8_t>(STEPS * f1m::weather::PLAN_STRIDE, 0), page = std::vector<uint8_t>(0x200, 0),
                         team = std::vector<uint8_t>(0x700, 0);
    std::vector<uintptr_t> teams = std::vector<uintptr_t>(10, 0);

    explicit SkyRig(SimImage &of) : sim(of)
    {
        using namespace f1m;
        using namespace f1m::weather;
        for (auto *v : {&plan, &page, &team})
            sim.p.allow(v->data(), v->size());
        sim.p.allow(teams.data(), teams.size() * sizeof teams[0]);
        for (int32_t i = 0; i < STEPS; i++)
            plan[size_t(i) * PLAN_STRIDE] = i < 2 ? 1 : 0x10;
        sim.put(SKY + PLAN, SimImage::address(plan));
        sim.put(SKY + PLAN_COUNT, STEPS);
        sim.put(SKY + SEED, uint32_t(0x12345678));
        sim.put(SKY + NUMBER, uint8_t(2));
        sim.put(SKY + LENGTH, 3600.0f);
        sim.put(PAGE, SimImage::address(page));
        sim.session[f1m::sim::TEAM_COUNT] = 10;
        teams[3] = SimImage::address(team);
        const uintptr_t methods = 0x1000;
        std::memcpy(team.data(), &methods, sizeof methods);
        page_put(OF_SIM, sim.at());
        page_put(OF_SESSION, SimImage::address(sim.session));
        page_put(OF_SKY, sim.at() + SKY);
        page_put(TEAMS, reinterpret_cast<uintptr_t>(teams.data()));
        page[OWN] = 3;
    }
    void page_put(uintptr_t off, uintptr_t v) { std::memcpy(page.data() + off, &v, sizeof v); }
};

// A guest's page follows the weather of the host's race, and both games say which weather they made.
static void race_weather(const Layout &layout)
{
    using namespace f1m;
    using namespace f1m::recording;
    RoomGame host(layout), guest(layout);
    SkyRig hosts(host.own), own(guest.own);
    const std::vector<std::string> &said = guest.r.lines, &host_said = host.r.lines;
    auto lines = [](const std::vector<std::string> &all, std::string_view what) {
        return std::count_if(all.begin(), all.end(), [&](const std::string &l) { return l.find(what) != std::string::npos; });
    };
    unsigned calls = 0;
    uint8_t drawn = 0xff;
    float rain = -1;
    const uintptr_t show = at(guest.r.rows, "race.puppet.weather");
    guest.r.p.fns[show] = [&](uintptr_t page, uintptr_t, uintptr_t) {
        expect(page == SimImage::address(own.page), "the game's function gets the race page");
        calls++;
        drawn = guest.own.get<uint8_t>(weather::SKY + weather::NOW + WEATHER_STATE);
        rain = guest.own.get<float>(weather::SKY + weather::NOW);
        return uintptr_t(0);
    };
    unsigned n = 1;
    auto second = [&] {
        host.own.commit(n, 0, uint8_t(n));
        n++;
        return host.finished();
    };
    auto shows = [&](float clock) {
        guest.own.put(sim::CLOCK, clock);
        check::pass_time(1000);
        guest.r.l.on_engine_tick();
    };
    host.r.control(4);
    guest.own.commit(1, 0, 1);
    guest.r.tick(guest.own.at());
    guest.r.l.puppet(true, 4);
    shows(0);
    expect(calls == 0 && lines(said, "the weather") == 0, "before the host's race is on screen its page is left alone");
    second();
    expect(guest.r.apply(second()).ok() && guest.r.apply(second()).ok(), "the host's seconds come");
    guest.r.l.on_sim_step(guest.own.at());
    shows(1);
    host.r.l.on_engine_tick();
    expect(calls == 1 && drawn == 1 && rain == 0, "the page shows the host's weather once that is on screen");
    const std::string sum = weather::plan(guest.r.p, guest.own.at());
    expect(sum.starts_with("session 2, seed ") && sum.find("3600 s, 60 steps ") != std::string::npos &&
               sum == weather::plan(host.r.p, host.own.at()) && sum.find("305419896") == std::string::npos &&
               sum.find("12345678") == std::string::npos,
           "two games with the same weather say the same, and the seed itself is not in it");
    expect(lines(said, "as a guest: " + sum) == 1 && lines(host_said, "as the host: " + sum) == 1, "each game's log has it");
    for (float clock : {1.2f, 1.5f, 1.9f, 2.0f})
        shows(clock);
    expect(calls == 1 && lines(said, "as a guest: ") == 1 && lines(host_said, "as the host: ") == 1,
           "nothing is shown or said again while the weather stays");

    host.own.rain = 0.5f;
    expect(guest.r.apply(second()).ok() && guest.r.apply(second()).ok(), "rain in the host's race");
    guest.r.l.on_sim_step(guest.own.at());
    shows(2.5f);
    expect(calls == 1, "is not shown before its second");
    shows(4.2f);
    expect(calls == 2 && drawn == 0x10 && rain == 0.5f, "and is in its second");
    shows(4.4f);
    expect(calls == 2, "once");
    shows(64.3f);
    expect(calls == 3, "the forecast is made again after a minute");
    shows(95);
    expect(calls == 4, "and when the plan comes to other weather");

    guest.r.l.weather(false, 9);
    shows(200);
    expect(calls == 4, "off, the page is left alone");
    guest.r.l.closed(9);
    shows(201);
    expect(calls == 5, "until the connection that turned it off is gone");

    own.plan[size_t(40) * weather::PLAN_STRIDE] = 4;
    expect(weather::plan(guest.r.p, guest.own.at()) != sum, "other weather has another sum");
    guest.own.put(weather::SKY + weather::SEED, uint32_t(0x12345679));
    expect(weather::plan(guest.r.p, guest.own.at()).substr(0, 20) != sum.substr(0, 20), "and another seed");

    const auto works = std::exchange(guest.r.p.fns[show], nullptr);
    guest.r.p.fns.erase(show);
    shows(300);
    guest.r.p.fns[show] = works;
    shows(400);
    expect(calls == 5 && lines(said, "stays as the session began: the game's function for it faulted") == 1,
           "one fault ends it for the session, with one line");

    weather::Page page;
    const uintptr_t sim_at = guest.own.at();
    auto refused = [&](const char *what, std::string_view why) {
        page.reset();
        calls = 0;
        const auto before = guest.own.sim;
        expect(page.follow(guest.r.p, sim_at, show) == why && page.follow(guest.r.p, sim_at, show).empty() && calls == 0 &&
                   guest.own.sim == before,
               what);
    };
    own.page_put(weather::OF_SIM, 0x1234);
    refused("another sim's page is not touched", "the race's page is not laid out as expected");
    own.page_put(weather::OF_SIM, sim_at);
    own.page[weather::OWN] = 10;
    refused("nor one without the player's team", "the page has no forecast for the player's team");
    own.page[weather::OWN] = 3;
    guest.own.put(weather::PAGE, uintptr_t(0));
    refused("nor is anything done without a page", "the race has no page");
    guest.own.put(weather::PAGE, SimImage::address(own.page));
    guest.own.put(weather::SKY + weather::PLAN_COUNT, int32_t(0));
    refused("a game that made no weather keeps what it has", "this session has no weather of its own");
    expect(weather::plan(guest.r.p, sim_at).empty(), "and says none");
    guest.own.put(weather::SKY + weather::PLAN_COUNT, SkyRig::STEPS);
    page.reset();
    expect(page.follow(guest.r.p, sim_at, show).empty() && calls == 1, "with all of it right it goes on");
}

// The game's page of the tyres of a practice or qualifying, as it draws one (rva 0x22f8dd0 and 0x22ff740): with each car
// that leaves its garage or comes back to it, it takes the compound the car has on in that moment.
struct TyreHistory {
    // By car: whether it came in, and the compound.
    std::vector<std::vector<std::pair<bool, uint8_t>>> stints = std::vector<std::vector<std::pair<bool, uint8_t>>>(20);
    std::array<bool, 20> in{};
    TyreHistory() { in.fill(true); }
    void look(const SimImage &game)
    {
        using namespace f1m::recording;
        for (unsigned i = 0; i < in.size(); i++)
            if (const bool now = game.car<uint8_t>(i, CAR_RUN) >= 2; now != in[i]) {
                in[i] = now;
                stints[i].emplace_back(now, game.car<uint8_t>(i, CAR_TYRE_TYPE));
            }
    }
};

// A guest's page of the tyre history has each car on the compound it is on in the host's game.
static void tyre_history(const Layout &layout)
{
    using namespace f1m;
    using namespace f1m::recording;
    for (uint8_t stage : {uint8_t(1), uint8_t(5)}) {
        RoomGame host(layout, stage), guest(layout, stage), without(layout, stage, "race.puppet.tyres"), late(layout, stage);
        TyreHistory host_page, page, without_page, late_page;
        const uintptr_t set = sim::CARS + 4 * sim::CAR_STRIDE + laps::TYRE_SET;
        guest.own.put(set, uint8_t(9));
        host.r.control(4);
        host.own.tyres.assign(20, 0);
        for (unsigned i = 1; i < 20; i++)
            host.own.pits[i] = orders::IN_GARAGE;
        for (RoomGame *g : {&guest, &without, &late}) {
            g->own.commit(1, 0, 1);
            for (unsigned i = 0; i < 20; i++)
                g->own.put(sim::CARS + i * sim::CAR_STRIDE + CAR_RUN, orders::IN_GARAGE);
            g->r.tick(g->own.at());
            g->r.l.puppet(true, 4);
        }
        const auto shows = [](RoomGame &g, TyreHistory &p, const std::string &frame) {
            const bool taken = g.r.apply(frame).ok();
            g.r.l.on_sim_step(g.own.at());
            p.look(g.own);
            return taken;
        };
        unsigned n = 1;
        bool taken = true;
        const auto seconds = [&](unsigned count, bool to_late) {
            for (unsigned k = 0; k < count; k++, n++) {
                host.own.commit(n, 0, uint8_t(n));
                host_page.look(host.own);
                const std::string frame = host.finished();
                if (n < 3)
                    continue;
                taken = shows(guest, page, frame) && shows(without, without_page, frame) && taken;
                if (to_late)
                    taken = shows(late, late_page, frame) && taken;
            }
        };
        const auto out = [&](unsigned car, uint8_t tyre) {
            host.own.tyres[car] = tyre;
            host.own.pits.erase(car);
        };
        seconds(5, false);
        // Every compound the game has: hard, medium, soft, intermediate and wet, whichever of them is 0.
        for (unsigned i = 1; i < 20; i++)
            out(i, uint8_t(i % 5));
        seconds(3, false);
        // Two come in, and go out again on others; the rest stay out.
        host.own.pits[4] = host.own.pits[6] = orders::IN_GARAGE;
        seconds(3, false);
        out(4, 1);
        out(6, 3);
        seconds(3, true);
        host.own.pits[4] = orders::IN_GARAGE;
        seconds(2, true);

        expect(taken && guest.r.l.puppeted() && late.r.l.puppeted(), "the guests show the host's session");
        expect(host_page.stints[4] == std::vector<std::pair<bool, uint8_t>>({{false, 4}, {true, 4}, {false, 1}, {true, 1}}),
               "the host's own page has each stint on the compound the car was on");
        expect(page.stints == host_page.stints, "and a guest's page has the same for every car");
        expect(late_page.stints[4] == std::vector<std::pair<bool, uint8_t>>({{false, 1}, {true, 1}}) &&
                   late_page.stints[7] == std::vector<std::pair<bool, uint8_t>>({{false, 2}}),
               "one that came later has the compounds from then on");
        expect(guest.own.get<uint8_t>(set) == 9, "the car's set, which a save takes, stays the guest's own");
        bool hard = true;
        for (const auto &car : without_page.stints)
            for (const auto &[in, tyre] : car)
                hard = hard && tyre == 0;
        expect(without.r.l.puppeted() && hard && without_page.stints[4].size() == 4,
               "a game without the place it is read from is followed as before, its compounds left alone");

        const uintptr_t type = sim::CARS + 7 * sim::CAR_STRIDE + CAR_TYRE_TYPE;
        guest.r.l.tyres(false, 9);
        host.own.tyres[7] = 3;
        seconds(2, false);
        expect(guest.own.get<uint8_t>(type) == 2, "switched off, no compound is written");
        guest.r.l.closed(8);
        seconds(1, false);
        expect(guest.own.get<uint8_t>(type) == 2, "also when another connection closes");
        guest.r.l.closed(9);
        seconds(2, false);
        expect(taken && guest.own.get<uint8_t>(type) == 3, "until the connection that did it is gone");
    }
}

// The game's tyre history page as the core's rows find it: the function that draws a stint (rva 0x22ff740), the look at each
// car in practice and qualifying (0x22f8dd0) and the finished lap of a race (0x22fa980).
struct StintPage {
    struct Bar {
        int32_t lap = 0, end_lap = 0;
        float from = 0, to = 0;
        uint8_t type = 0;
        bool operator==(const Bar &) const = default;
    };
    RoomGame g;
    std::vector<uint8_t> view = std::vector<uint8_t>(0x1000, 0);
    std::map<std::pair<unsigned, unsigned>, Bar> bars;
    std::array<uint8_t, 20> sets{};
    unsigned calls = 0;
    bool works = true;

    StintPage(const Layout &layout, bool race, const char *off = nullptr) : g(layout, race ? 9 : 1, off)
    {
        using namespace f1m;
        g.r.p.allow(view.data(), view.size());
        g.own.session[car_setup::STAGE] = race ? car_setup::RACE : uint8_t(1);
        g.own.put(stints::VIEW, SimImage::address(view));
        const uintptr_t self = g.own.at();
        std::memcpy(view.data() + stints::VIEW_SIM, &self, sizeof self);
        g.r.p.fns[at(g.r.rows, "race.puppet.stints")] = [this](uintptr_t screens, uintptr_t car, uintptr_t ends) {
            expect(screens == SimImage::address(view) && car < 20 && ends < 2, "the game's function gets the page and a car");
            calls++;
            if (works)
                draw(unsigned(car), ends);
            return uintptr_t(0);
        };
    }
    uint8_t *entry(unsigned car) { return view.data() + f1m::stints::ENTRIES + car * f1m::stints::ENTRY_SIZE; }
    void draw(unsigned car, bool ends)
    {
        using namespace f1m::recording;
        uint8_t *e = entry(car);
        const auto lap = static_cast<int8_t>(g.own.car<int32_t>(car, CAR_LAP) + 1);
        const auto clock = g.own.get<float>(CLOCK);
        Bar b{lap, lap, clock, clock, g.own.car<uint8_t>(car, CAR_TYRE_TYPE)};
        if (ends) {
            b.lap = static_cast<int8_t>(e[0x27]);
            std::memcpy(&b.from, e + 0x28, sizeof b.from);
        }
        bars[{car, e[0x24]}] = b;
        const float none = 0;
        if (ends)
            e[0x24]++;
        e[0x27] = ends ? 0xff : uint8_t(lap);
        std::memcpy(e + 0x28, ends ? &none : &clock, sizeof clock);
    }
    void begins_race()
    {
        for (unsigned i = 0; i < 20; i++) {
            bars[{i, 0}] = {1, 1, 0, 0, g.own.car<uint8_t>(i, f1m::recording::CAR_TYRE_TYPE)};
            sets[i] = g.own.car<uint8_t>(i, f1m::laps::TYRE_SET);
        }
    }
    // The page's own tick.
    void look()
    {
        for (unsigned i = 0; i < 20; i++) {
            uint8_t *e = entry(i);
            e[0x20] = g.own.car<uint8_t>(i, f1m::recording::CAR_RUN) < 2;
            if (e[0x20] != e[0x21])
                draw(i, !e[0x20]);
            e[0x21] = e[0x20];
        }
    }
    void finish_lap(unsigned car)
    {
        using namespace f1m::recording;
        const int32_t lap = g.own.car<int32_t>(car, CAR_LAP) + 1;
        uint8_t &n = entry(car)[0x24];
        bars[{car, n}].end_lap = lap;
        if (const auto set = g.own.car<uint8_t>(car, f1m::laps::TYRE_SET); set != sets[car]) {
            bars[{car, ++n}] = {lap, lap, 0, 0, g.own.car<uint8_t>(car, CAR_TYRE_TYPE)};
            sets[car] = set;
        }
    }
    // Laps and compounds, without the times a race's page does not have.
    std::map<std::pair<unsigned, unsigned>, Bar> laps() const
    {
        auto out = bars;
        for (auto &[key, b] : out)
            b.from = b.to = 0;
        return out;
    }
};

// Every car's stints on a guest's tyre history page are the host's, also the ones from before it came and those of a race.
static void stint_history(const Layout &host_build, const Layout &guest_build)
{
    using namespace f1m;
    using namespace f1m::recording;
    const auto block = [](unsigned car) { return sim::CARS + car * sim::CAR_STRIDE; };
    const auto shows = [](StintPage &page, const std::string &frame, bool race) {
        const bool taken = page.g.r.apply(frame).ok();
        page.g.r.l.on_sim_step(page.g.own.at());
        page.g.r.tick(page.g.own.at());
        if (!race)
            page.look();
        return taken;
    };
    for (const bool race : {false, true}) {
        StintPage host(host_build, race), guest(guest_build, race), late(guest_build, race),
            without(guest_build, race, "race.puppet.stints");
        SimImage &own = host.g.own;
        host.g.r.control(4);
        own.tyres.assign(20, 2);
        std::array<int32_t, 20> laps{};
        for (unsigned i = 0; i < 20 && !race; i++)
            own.pits[i] = orders::IN_GARAGE;
        for (StintPage *page : {&guest, &late, &without}) {
            page->g.own.tyres.assign(20, 1);
            page->g.own.commit(1, 0, 1);
            for (unsigned i = 0; i < 20; i++) {
                page->g.own.put(block(i) + CAR_RUN, uint8_t(race ? 1 : orders::IN_GARAGE));
                page->g.own.put(block(i) + laps::TYRE_SET, uint8_t(9));
            }
            if (race)
                page->begins_race();
            page->g.r.tick(page->g.own.at());
            page->g.r.l.puppet(true, 4);
        }
        unsigned n = 1;
        bool taken = true, told = true;
        const auto seconds = [&](unsigned count, bool with_late, const std::vector<unsigned> &finish = {}) {
            for (unsigned k = 0; k < count; k++, n++) {
                own.commit(n, 0, uint8_t(n));
                for (const unsigned car : finish)
                    laps[car] += k == 0;
                for (unsigned i = 0; i < 20; i++)
                    own.put(block(i) + CAR_LAP, laps[i]);
                if (race && n == 1)
                    host.begins_race();
                for (const unsigned car : finish)
                    if (race && k == 0)
                        host.finish_lap(car);
                if (!race)
                    host.look();
                const std::string frame = host.g.finished();
                told = told && has(frame, "\"stints\":{\"stage\":");
                if (n < 3)
                    continue;
                taken = shows(guest, frame, race) && shows(without, frame, race) && taken;
                if (with_late)
                    taken = shows(late, frame, race) && taken;
            }
        };
        const auto fits = [&](unsigned car, uint8_t set, uint8_t type) {
            own.put(block(car) + laps::TYRE_SET, set);
            own.tyres[car] = type;
        };
        std::vector<unsigned> all(20);
        for (unsigned i = 0; i < 20; i++)
            all[i] = i;
        seconds(4, false);
        if (race) {
            seconds(3, false, all);
            // Tyres that go on in the box count from the next lap the car finishes.
            fits(4, 3, 0);
            fits(5, 4, 3);
            seconds(2, false);
            seconds(3, false, all);
            fits(4, 5, 4);
            seconds(3, false, {4, 7});
        } else {
            for (unsigned i = 0; i < 20; i++) {
                fits(i, uint8_t(i), uint8_t(i % 5));
                if (i != 9)
                    own.pits.erase(i);
            }
            own.pits[0] = 1;
            seconds(3, false);
            seconds(3, false, all);
            own.pits[4] = own.pits[6] = orders::IN_GARAGE;
            seconds(3, false, {7});
            fits(4, 3, 1);
            own.pits.erase(4);
            seconds(2, false);
            own.pits[4] = orders::IN_GARAGE;
            seconds(2, false, {4});
        }
        expect(told, "each of the host's frames has stints");
        expect(late.calls == 0 && guest.g.r.l.puppeted(), "one guest sees the session from its start, one comes later");
        seconds(25, true);
        expect(taken, "the frames are taken");
        const auto same = [&](const StintPage &page) { return race ? page.laps() == host.laps() : page.bars == host.bars; };
        expect(host.bars.size() == (race ? 23u : 20u) && host.bars.at({4, 1}).type == (race ? 0 : 1),
               "the host's own page has every stint");
        expect(same(guest), "a guest's has the same ones, from the same laps on the same compounds");
        expect(same(late), "and so has the one that came later, with the stints from before");
        const unsigned drawn = late.calls;
        seconds(21, true);
        expect(late.calls == drawn && same(late), "nothing is drawn again while no stint changes");
        if (race) {
            seconds(2, true, {4});
        } else {
            own.pits.erase(4);
            seconds(3, true);
        }
        expect(same(guest) && same(late) && late.calls > drawn, "and the page goes on with the session");
        bool kept = true;
        for (const StintPage *page : {&guest, &late})
            for (unsigned i = 0; i < 20; i++)
                kept = kept && page->g.own.car<int32_t>(i, CAR_LAP) == laps[i] &&
                       page->g.own.car<uint8_t>(i, CAR_TYRE_TYPE) == own.tyres[i] &&
                       page->g.own.car<uint8_t>(i, laps::TYRE_SET) == 9;
        expect(kept && late.g.own.get<float>(CLOCK) <= late.g.own.get<float>(PUBLISHED),
               "the lap, compound and clock are as they were, and the car's set is never written");
        expect(without.calls == 0 && without.g.r.l.puppeted(), "a game without the function is followed as before");

        guest.g.r.l.stints(false, 9);
        host.g.r.l.stints(false, 9);
        const unsigned before = guest.calls;
        own.commit(n, 0, uint8_t(n));
        for (unsigned i = 0; i < 20; i++)
            own.put(block(i) + CAR_LAP, laps[i]);
        n++;
        std::string frame = host.g.finished();
        expect(!has(frame, "\"stints\"") && shows(guest, frame, race) && guest.calls == before, "off, none are sent or drawn");
        guest.g.r.l.closed(9);
        host.g.r.l.closed(9);
    }

    // One that joins its own game's session late, or a host whose core did, knows only a part of it.
    StintPage begun(host_build, false);
    begun.g.r.control(4);
    begun.g.own.commit(40, 0, 1);
    expect(!has(begun.g.finished(), "\"stints\""), "a host that did not see the session's start sends no stints");

    const auto fault = [&](const std::string &cars, bool works) {
        StintPage page(guest_build, false);
        page.g.own.commit(1, 0, 1);
        page.g.own.put(block(1) + CAR_RUN, orders::IN_GARAGE);
        page.g.r.tick(page.g.own.at());
        page.g.r.l.puppet(true, 4);
        page.works = works;
        if (!works)
            page.g.r.p.fns.erase(at(page.g.r.rows, "race.puppet.stints"));
        StintPage from(host_build, false);
        from.g.r.control(4);
        std::string said;
        for (unsigned second : {39u, 40u, 41u, 42u}) {
            from.g.own.commit(second, 0, 1);
            std::string frame = from.g.finished();
            frame.insert(frame.size() - 1,
                         ",\"stints\":{\"stage\":1,\"second\":" + std::to_string(second) + ",\"cars\":" + cars + "}");
            shows(page, frame, false);
        }
        unsigned lines = 0;
        for (const auto &line : page.g.r.lines)
            lines += has(line, "stints of the tyre history are not shown");
        return std::pair(page.calls, lines);
    };
    expect(fault("[[1,1,[2,3,10,4,11]]]", true) == std::pair(2u, 0u), "a list as a host sends it is drawn, once");
    for (const char *bad : {"{}", "[[1]]", "[[32,0]]", "[[1,1]]", "[[1,2,[2,3,10,4,11]]]", "[[1,1,[5,3,10,4,11]]]",
                            "[[1,1,[2,0,10,4,11]]]", "[[1,1,[2,3,10,2,11]]]", "[[1,1,[2,3,10,4,9]]]", "[[1,1,[2,3,10,4,99]]]",
                            "[[1,1,[2,3,10,4]]]", "[[1,0,[2,3,10,4,11],[2,3,10,4,11]]]"})
        expect(fault(bad, true) == std::pair(0u, 1u),
               (std::string("one the game cannot have is not, with one line: ") + bad).c_str());
    expect(fault("[[1,1,[2,3,10,4,11]]]", false).second == 1, "a function that fails ends it, with one line");
}

// The guest's game tells what happens in the host's race, and no message of it holds the guest's race.
static void race_messages(const Layout &layout)
{
    using namespace f1m;
    using namespace f1m::recording;
    RoomGame host(layout), guest(layout);
    World &w = guest.r.world;
    const uintptr_t manager = w.obj(0x600, w.cls("RaceSimNotificationsManager"), "RaceSimNotificationsManager_0");
    w.put(w.race_mode + state::SIM_MODE_COMMS, manager);
    w.put(manager + events::MANAGER_SIM, guest.own.at());
    w.allow_all(guest.r.p);
    std::vector<std::array<uint8_t, 16>> told;
    const uintptr_t row = at(guest.r.rows, "race.puppet.events");
    guest.r.p.fns[row] = [&](uintptr_t m, uintptr_t event, uintptr_t) {
        std::array<uint8_t, 16> e{};
        std::memcpy(e.data(), reinterpret_cast<const void *>(event), e.size());
        expect(m == manager, "the game's own message manager gets it");
        told.push_back(e);
        // As a question of the engineer's does.
        expect(!guest.r.l.on_time_scale_push(events::MESSAGE_LAYER, true, 0) &&
                   !guest.r.l.on_time_scale_push(events::MESSAGE_LAYER, true, 1),
               "a message neither holds nor slows the guest's race");
        expect(!guest.r.l.on_time_scale_push(PAUSE_PIT_OPTIONS_UI, true, 0), "nor do the pit options it can open");
        return uintptr_t(0);
    };
    std::array<uint8_t, 16> raw{};
    host.r.p.allow(raw.data(), raw.size());
    auto happens = [&](uint8_t type) {
        const uint64_t data = 0x1122334455667788;
        std::memcpy(raw.data(), &data, sizeof data);
        raw[events::TYPE] = type;
        raw[events::CAR] = 5;
        raw[events::OTHER] = 0xff;
        host.r.l.on_race_event(reinterpret_cast<uintptr_t>(raw.data()));
    };
    // The game's time-scale map with the message's layer, or nothing.
    struct {
        uint8_t layer = events::MESSAGE_LAYER;
        float scale = 0;
        uint32_t on = 1;
        int32_t next = -1, bucket = 0;
    } held;
    static_assert(sizeof held == 0x14);
    guest.r.p.allow(&held, sizeof held);
    const uintptr_t layers = guest.r.p.layout.rate - LAYERS_BEFORE_RATE;
    guest.own.put(layers, reinterpret_cast<uintptr_t>(&held));
    guest.own.put(layers + 0x48, int32_t(1));
    expect(guest.r.l.on_time_scale_push(events::MESSAGE_LAYER, true, 0) &&
               guest.r.l.on_time_scale_push(PAUSE_PIT_OPTIONS_UI, true, 0),
           "the player's own race before the room pauses as ever");
    expect(!guest.r.l.keeps_answers(), "and an answer to its radio is told");
    host.r.control(4);
    guest.r.l.puppet(true, 4);
    expect(guest.r.l.keeps_answers() && !host.r.l.keeps_answers(), "a guest's answer goes no further than its own game");
    host.own.commit(1, 900000, 1);
    host.r.tick(host.own.at());
    guest.own.commit(1, 900000, 1);
    guest.r.tick(guest.own.at());
    unsigned n = 2;
    auto second = [&] {
        host.own.commit(n, 0, uint8_t(n), 40000);
        n++;
        const bool in = guest.r.apply(host.finished()).ok();
        guest.r.l.on_sim_step(guest.own.at());
        guest.r.tick(guest.own.at());
        guest.r.l.on_engine_tick();
        return in;
    };
    expect(second() && told.empty(), "nothing happened yet");
    expect(!guest.r.l.on_time_scale_push(events::MESSAGE_LAYER, true, 1),
           "a message that held the game before the room and is gone keeps no later one at normal speed");
    guest.own.put(layers + 0x8, int32_t(1));
    expect(guest.r.l.on_time_scale_push(events::MESSAGE_LAYER, true, 1), "one that still holds it lets go");
    guest.own.put(layers + 0x8, int32_t(0));
    happens(0x1a);
    expect(second() && second() && told.size() == 1 && told[0] == raw,
           "the guest's game is given the host's event, once and whole");
    told.clear();
    happens(0x4d);
    expect(second() && told.empty(), "the session's start it has told itself");
    guest.r.l.messages(false, 9);
    happens(0x1a);
    expect(second() && told.empty(), "a page can turn the messages off");
    guest.r.l.closed(9);
    happens(0x1a);
    expect(second() && told.size() == 1, "and they are back when it is gone, without the one from before");
    told.clear();
    guest.r.l.allow_messages(false);
    guest.r.l.messages(true, 9);
    happens(0x1a);
    expect(second() && told.empty(), "a game that may have none has none, whatever the room says");
    guest.r.l.allow_messages(true);
    happens(0x1a);
    expect(second() && told.size() == 1, "and has them when it may");
    told.clear();
    const uintptr_t chassis = sim::CARS + 5 * sim::CAR_STRIDE + events::CAR_LEVELS;
    host.own.put(chassis, uint8_t(3));
    guest.own.put(chassis, uint8_t(1));
    uint8_t during = 0;
    const auto tells = guest.r.p.fns[row];
    guest.r.p.fns[row] = [&](uintptr_t m, uintptr_t event, uintptr_t c) {
        during = guest.own.get<uint8_t>(chassis);
        return tells(m, event, c);
    };
    happens(events::BODY_DAMAGE);
    expect(second() && told.size() == 1 && during == 3 && guest.own.get<uint8_t>(chassis) == 1,
           "body damage is told with the host's level, and the guest's car keeps its own");
    told.clear();
    w.put(manager + events::MANAGER_SIM, host.own.at());
    happens(0x1a);
    expect(second() && told.empty(), "a manager of another session is left alone");
    w.put(manager + events::MANAGER_SIM, guest.own.at());
    guest.r.p.fns.erase(row);
    happens(0x1a);
    expect(second(), "a function that faults does no harm to the second");
    guest.r.p.fns[row] = tells;
    for (size_t i = 0; i < events::MAX_EVENTS; i++)
        happens(0x1a);
    expect(second() && !told.empty() && told.size() <= events::MAX_MESSAGES, "no host can flood a guest with messages");
}

// A guest whose core has the field turned off, or a frame of a core without it: all else stays as it was.
static void race_events_off()
{
    using namespace f1m;
    RoomGame host(game);
    host.r.t.set_unavailable("race.puppet.events", "no match");
    host.r.control(4);
    std::array<uint8_t, 16> raw{};
    raw.fill(0xff);
    raw[events::TYPE] = 0x36;
    host.r.p.allow(raw.data(), raw.size());
    host.own.commit(1, 900000, 1);
    host.r.tick(host.own.at());
    host.r.l.on_race_event(reinterpret_cast<uintptr_t>(raw.data()));
    host.own.commit(2, 0, 2, 40000);
    const std::string frame = host.finished();
    expect(has(frame, "\"recording\":{") && !has(frame, "\"events\""),
           "a build without the row sends its seconds as before, and no events");
}

// The host's result comes while the session stands: the pause that came from the host goes, and one the game makes as its
// session ends stays.
static void puppet_stand_ends()
{
    using namespace f1m;
    using namespace f1m::recording;
    RoomGame guest(game);
    Fake hp;
    SimImage host(hp, 20, 200);
    struct {
        uint8_t layer = USER_PAUSE;
        float scale = 0;
        uint32_t on = 1;
        int32_t next = -1, bucket = 0;
    } layer;
    guest.r.p.allow(&layer, sizeof layer);
    const uintptr_t layers = guest.r.p.layout.rate - LAYERS_BEFORE_RATE;
    guest.own.put(layers, reinterpret_cast<uintptr_t>(&layer));
    guest.own.put(layers + 0x48, int32_t(1));
    auto press = [&](bool on) {
        if (!on || guest.r.l.on_time_scale_push(USER_PAUSE, true, 0))
            guest.own.put(layers + 0x8, int32_t(on));
    };
    guest.r.p.fns[at(guest.r.rows, "race.cmd.sim_pause")] = [&](uintptr_t, uintptr_t on, uintptr_t) {
        press(on != 0);
        return uintptr_t(0);
    };
    auto paused = [&] { return guest.own.get<int32_t>(layers + 0x8) != 0; };
    guest.own.commit(1, 0, 1);
    guest.r.tick(guest.own.at());
    guest.r.l.puppet(true);
    host.commit(50, 0, 1);
    expect(guest.r.apply(recorded_frame(host)).ok() && !guest.r.l.on_sim_step(guest.own.at()), "the guest shows the host's race");
    guest.r.tick(guest.own.at());
    guest.r.l.on_engine_tick();
    Answer stand, end;
    const double clock = guest.own.get<float>(CLOCK);
    guest.r.l.puppet_stand("{\"clock\": " + swofty::json::dump(swofty::json::Value(clock)) + "}", stand.done());
    guest.r.l.on_engine_tick();
    expect(stand.status.ok() && paused(), "and stands with it");
    press(false);
    guest.r.l.on_engine_tick();
    expect(paused(), "also when its player goes on");
    std::string result = "{\"stage\": 9, \"cars\": [";
    for (unsigned i = 0; i < 20; i++)
        result += std::string(i ? ", " : "") + "{\"car\": " + std::to_string(i) + ", \"place\": " + std::to_string(20 - i) +
                  ", \"best_lap\": 80.5}";
    guest.r.l.puppet_finish(result + "]}", end.done());
    guest.r.l.on_engine_tick();
    guest.r.l.on_engine_tick();
    expect(end.status.ok() && !paused(), "the host's result takes that pause off");
    press(true);
    for (int i = 0; i < 3; i++)
        guest.r.l.on_engine_tick();
    expect(paused(), "and leaves one that the game makes after it");
    layer.layer = PAUSE_PIT_OPTIONS_UI;
    for (int i = 0; i < 3; i++)
        guest.r.l.on_engine_tick();
    expect(paused(), "a screen's too");
}

// The log has the battery of each player's car once a lap, on both PCs, and none outside a room.
static void battery_log()
{
    using namespace f1m;
    RoomGame host(game), guest(game);
    auto set = [](RoomGame &g, unsigned car, int32_t lap, int32_t percent) {
        uint8_t *data = g.own.actors[car].data() + cardata::CAR_DATA;
        std::memcpy(data + cardata::LAP_COUNT, &lap, sizeof lap);
        std::memcpy(data + cardata::ERS_PERCENT, &percent, sizeof percent);
    };
    // Cars 0 and 1 are the host's, 2 and 3 the guest's and the others the game's.
    for (RoomGame *g : {&host, &guest}) {
        g->own.session[sim::TEAM_COUNT] = 10;
        for (unsigned i = 0; i < 20; i++) {
            g->own.put(sim::CARS + i * sim::CAR_STRIDE + sim::CAR_TEAM, uint8_t(i >> 1));
            set(*g, i, 1, int32_t(80 - i * 5));
        }
        for (unsigned team = 0; team < 10; team++) {
            const int64_t id = team == 1 ? 4 : 20 + team;
            std::memcpy(g->own.session.data() + sim::TEAMS + team * sim::TEAM_STRIDE, &id, sizeof id);
        }
        g->own.put(sim::DRIVER_COMMANDS + 2 * sim::COMMAND_STRIDE + 0x5, uint8_t(2));
    }
    const int64_t host_team = 20, guest_team = 4;
    std::memcpy(host.own.session.data() + sim::PLAYER_TEAM_ID, &host_team, sizeof host_team);
    std::memcpy(guest.own.session.data() + sim::PLAYER_TEAM_ID, &guest_team, sizeof guest_team);
    guest.own.put(sim::PLAYER_TEAM, uint8_t(1));
    auto told = [](RoomGame &g, float second) {
        g.r.lines.clear();
        g.own.put(sim::SECOND, second);
        g.r.l.on_engine_tick();
        std::vector<std::string> out;
        for (const auto &line : g.r.lines)
            if (line.starts_with("race.battery: "))
                out.push_back(line.substr(14));
        return out;
    };
    using Lines = std::vector<std::string>;
    expect(told(host, 1).empty() && told(guest, 1).empty(), "a race outside a room has no battery in the log");
    host.r.control(4);
    guest.r.l.puppet(true, 4);
    expect(told(host, 2) ==
               Lines{"host, second 2, car 0, own, lap 1: 80 %, lowest since the last line 80 %, ers mode 0",
                     "host, second 2, car 1, own, lap 1: 75 %, lowest since the last line 75 %, ers mode 0",
                     "host, second 2, car 2, another player's, lap 1: 70 %, lowest since the last line 70 %, ers mode 2",
                     "host, second 2, car 3, another player's, lap 1: 65 %, lowest since the last line 65 %, ers mode 0"},
           "the host's log has every player's cars, and none of the game's");
    expect(told(guest, 2) == Lines{"guest, second 2, car 2, own, lap 1: 70 %, lowest since the last line 70 %, ers mode 2",
                                   "guest, second 2, car 3, own, lap 1: 65 %, lowest since the last line 65 %, ers mode 0"},
           "a guest's has its own two");
    set(guest, 2, 1, 0);
    expect(told(guest, 3).empty(), "nothing more in the same lap");
    set(guest, 2, 2, 40);
    expect(told(guest, 4) == Lines{"guest, second 4, car 2, own, lap 2: 40 %, lowest since the last line 0 %, ers mode 2"},
           "the next lap says how low it was in between");
    expect(told(guest, 5).empty() && told(guest, 1).size() == 2, "another session starts over");
}

// Two games in one room, from the start of the race to the host's result and into the next session. Each may be of
// another build.
static void whole_session(const Layout &host_build, const Layout &guest_build)
{
    using namespace f1m;
    using namespace f1m::recording;
    const std::string who = std::string(host_build.build) + " hosts " + guest_build.build + ": ";
    auto ok = [&](bool good, const char *what) { expect(good, (who + what).c_str()); };
    RoomGame host(host_build), guest(guest_build);
    constexpr uintptr_t PACE = sim::DRIVER_COMMANDS + 0x3;
    host.r.control(4);
    guest.r.l.puppet(true, 4);
    guest.own.commit(1, 900000, 1);
    guest.r.tick(guest.own.at());

    auto second = [&](unsigned n) {
        host.own.commit(n, 0, uint8_t(n), 40000);
        const std::string frame = host.finished();
        if (!has(frame, "\"recording\":{") || !guest.r.apply(frame).ok())
            return false;
        bool own_step = guest.r.l.on_sim_step(guest.own.at());
        guest.r.tick(guest.own.at());
        guest.r.l.on_engine_tick();
        const unsigned f = (n - 1) * FPS + 15;
        return !own_step && guest.own.get<float>(PUBLISHED) == float(n) &&
               std::fabs(guest.own.x(f, 7) - host.own.x(f, 7)) < 0.2f &&
               !std::memcmp(&guest.own.sim[ROWS + n * ROW_SECOND], &host.own.sim[ROWS + n * ROW_SECOND], 20 * ROW_STRIDE);
    };
    bool shown = true;
    for (unsigned n = 2; n <= 40; n++) {
        if (n == 10)
            host.own.put(host_build.rate, 4.0f);
        if (n == 20)
            host.own.put(PACE, uint8_t(4));
        if (n == 30)
            host.own.put(host_build.rate, 2.0f);
        shown = shown && second(n);
        if (n == 9)
            ok(guest.rate() == 1, "the guest's game starts at the normal rate");
        if (n == 12)
            ok(guest.rate() == 4, "the host's playback rate is read and followed");
        if (n == 22)
            ok(guest.own.get<uint8_t>(PACE) == 4, "the host's order shows on the guest's screen");
    }
    ok(shown, "every second of the host's race shows on the guest's screen");
    ok(guest.rate() == 2, "a later rate too");
    ok(host.r.t.status("race.puppet.writes").ok() && guest.r.t.status("race.puppet.writes").ok(),
       "both sessions pass their check to the end");

    host.own.put(sim::SESSION_TYPE, uint8_t(STATE_OVER));
    ok(second(41) && has(guest.r.feed(), "\"state\":\"finished\""), "the host's last second goes in, and its session is over");
    std::string result = "{\"stage\": 9, \"cars\": [";
    for (unsigned i = 0; i < 20; i++)
        result += std::string(i ? ", " : "") + "{\"car\": " + std::to_string(i) + ", \"place\": " + std::to_string(20 - i) +
                  ", \"best_lap\": 80.5}";
    Answer a;
    ok(guest.r.l.puppet_finish(result + "]}", a.done()).ok(), "the host's result is taken");
    guest.r.l.on_engine_tick();
    ok(a.called && a.status.ok() && guest.own.get<uint8_t>(sim::SESSION_TYPE) == STATE_OVER &&
           guest.own.car<uint8_t>(19, CAR_PLACE) == 0 && guest.own.car<uint8_t>(0, CAR_PLACE) == 19,
       "it goes into the guest's session, which is over in the host's order");
    guest.r.world.put(guest.weekend + WEEKEND_END, uint8_t(2));
    guest.r.l.on_engine_tick();
    ok(has(guest.r.feed(), "\"state\":\"ended\""), "the guest's game ends its session with it");

    for (RoomGame *g : {&host, &guest}) {
        g->own.reset();
        g->own.put(sim::SESSION_TYPE, uint8_t(2));
        g->own.put(g->r.p.layout.rate, 1.0f);
        g->r.world.put(g->weekend + WEEKEND_END, uint8_t(0));
        g->r.tick(g->own.at());
    }
    guest.r.l.puppet(true, 4);
    guest.own.commit(1, 900000, 1);
    guest.r.tick(guest.own.at());
    bool again = true;
    for (unsigned n = 1; n <= 5; n++)
        again = again && second(n);
    ok(again, "the next session shows too");
}

// What practice taught the cars, from the host's game to the guest's. Cars 2 and 3 are the guest's.
static void practice_knowledge(const Layout &host_build, const Layout &guest_build)
{
    using namespace f1m;
    using namespace f1m::recording;
    const std::string who = std::string(host_build.build) + " hosts " + guest_build.build + ": ";
    auto ok = [&](bool good, const char *what) { expect(good, (who + what).c_str()); };
    std::array<uint8_t, 0x40> asset{};
    const float weights[2] = {0.25f, 0.5f};
    std::memcpy(asset.data() + knowledge::TRACK_WEIGHT, weights, sizeof weights);
    RoomGame host(host_build), guest(guest_build), apart(guest_build, 1), late(guest_build);
    auto block = [](const RoomGame &g, unsigned car) { return setup::block(g.weekend, car) - setup::IN_BLOCK; };
    auto team_of = [](const RoomGame &g, unsigned car) { return g.weekend + setup::BLOCK - 8 + (car >> 1) * setup::TEAM_STRIDE; };
    auto teach = [&](RoomGame &g, unsigned car, float track, float part, float confidence = 0.5f) {
        g.r.world.put(block(g, car) + knowledge::CONFIDENCE, confidence);
        g.r.world.put(block(g, car) + knowledge::TRACK, track);
        for (size_t i = 0; i < knowledge::PART_COUNT; i++)
            g.r.world.put(block(g, car) + knowledge::PARTS + i * knowledge::PART_STRIDE, part * float(i + 1));
    };
    auto value = [&](const RoomGame &g, unsigned car, uintptr_t off) {
        float v = -1;
        std::memcpy(&v, reinterpret_cast<const void *>(block(g, car) + off), sizeof v);
        return v;
    };
    auto changed = [&](unsigned car) { return *reinterpret_cast<uint8_t *>(block(guest, car) + knowledge::CHANGED); };
    // As the game does it when a car gets a driver: the track's value comes from the driver's own place in the team.
    auto place = [&](const RoomGame &g, unsigned car, unsigned n) { return team_of(g, car) + knowledge::DRIVER_TRACK + n * 4; };
    auto kept = [&](unsigned car, unsigned n) { return *reinterpret_cast<const float *>(place(guest, car, n)); };
    auto drives = [&](RoomGame &g, unsigned car, uint32_t driver, unsigned n) {
        g.r.world.put(block(g, car) + knowledge::DRIVER, driver);
        g.r.world.put(block(g, car) + knowledge::RESERVE, uint8_t(driver >= knowledge::RESERVES_FROM));
        g.r.world.put(block(g, car) + knowledge::TRACK, *reinterpret_cast<const float *>(place(g, car, n)));
    };
    auto near = [](float a, float b) { return std::fabs(a - b) < 0.0001f; };
    auto shows = [&](unsigned car, float track, float part) {
        bool same = near(value(guest, car, knowledge::TRACK), track);
        for (size_t i = 0; i < knowledge::PART_COUNT; i++)
            same = same && near(value(guest, car, knowledge::PARTS + i * knowledge::PART_STRIDE), part * float(i + 1));
        return same;
    };
    for (RoomGame *g : {&host, &guest, &apart, &late}) {
        g->r.p.allow(asset.data(), asset.size());
        std::memcpy(g->screen.data() + setup::WEEKEND, &g->weekend, sizeof g->weekend);
        g->own.session[sim::TEAM_COUNT] = 10;
        for (unsigned i = 0; i < 20; i++) {
            g->own.put(sim::CARS + i * sim::CAR_STRIDE + sim::CAR_TEAM, uint8_t(i >> 1));
            g->r.world.put(block(*g, i) + knowledge::DATA, reinterpret_cast<uintptr_t>(asset.data()));
            g->r.world.put(block(*g, i) + knowledge::TEAM, team_of(*g, i));
            g->r.world.put(block(*g, i) + knowledge::DRIVER, uint32_t(i));
        }
        for (unsigned team = 0; team < 10; team++) {
            const int64_t id = team == 1 ? 4 : 20 + team;
            std::memcpy(g->own.session.data() + sim::TEAMS + team * sim::TEAM_STRIDE, &id, sizeof id);
        }
    }
    const int64_t host_team = 20, guest_team = 4;
    std::memcpy(host.own.session.data() + sim::PLAYER_TEAM_ID, &host_team, sizeof host_team);
    std::memcpy(guest.own.session.data() + sim::PLAYER_TEAM_ID, &guest_team, sizeof guest_team);
    guest.own.put(sim::PLAYER_TEAM, uint8_t(1));
    host.r.control(4);
    guest.r.l.puppet(true, 4);
    guest.own.commit(1, 900000, 1);
    guest.r.tick(guest.own.at());
    teach(host, 0, 0.9f, 0.1f);
    teach(host, 2, 0.42f, 0.1f);
    teach(host, 3, 1.0f, 0.05f);
    teach(host, 4, 0.8f, 0.1f);

    auto second = [&](unsigned n) {
        host.own.commit(n, 0, uint8_t(n), 40000);
        return host.finished();
    };
    const std::string first = second(2);
    swofty::json::Error err;
    const auto sent = swofty::json::parse(first, &err)["knowledge"];
    ok(err.ok() && sent.if_array() && sent.if_array()->size() == 2 && (*sent.if_array())[0]["car"].as_int() == 2 &&
           (*sent.if_array())[1]["car"].as_int() == 3 && (*sent.if_array())[0]["track"].as_int() == 4200 &&
           (*sent.if_array())[0]["driver"].as_int() == 2 && (*sent.if_array())[0]["confidence"].as_int() == 5000,
       "the host sends what practice taught the other players' cars, and no other car");
    ok(swofty::json::dump(sent).size() < 240, "in under 120 bytes a car");
    ok(!has(second(3), "\"knowledge\"") && !has(second(4), "\"knowledge\""), "not with every second");

    ok(guest.r.apply(first).ok() && value(guest, 2, knowledge::TRACK) == 0 && kept(2, 0) == 0 && changed(2) == 0,
       "nothing is written before the host's race is on the guest's screen");
    guest.r.l.on_sim_step(guest.own.at());
    guest.r.tick(guest.own.at());
    ok(shows(2, 0.42f, 0.1f) && shows(3, 1.0f, 0.05f) && changed(2) == 1,
       "the guest's game shows it for its own two cars, and fills their screen again");
    ok(near(value(guest, 2, knowledge::TRACK_SHARE), 0.105f) && near(value(guest, 2, knowledge::PARTS_SHARE), 0.175f),
       "with the shares of the set-up confidence the game would work out");
    ok(near(value(guest, 2, knowledge::CONFIDENCE), 0.5f) && near(kept(2, 0), 0.42f) && near(kept(2, 1), 1.0f),
       "with the driver's confidence, and the track's value in his own place too");
    ok(value(guest, 0, knowledge::TRACK) == 0 && value(guest, 4, knowledge::TRACK) == 0, "no other car is written");

    unsigned n = 5;
    auto give = [&](const std::string &known) {
        std::string frame = second(n++);
        ok(!has(frame, "\"knowledge\""), "none is due yet");
        if (!known.empty())
            frame.insert(frame.size() - 1, ",\"knowledge\":" + known);
        return guest.r.apply(frame).ok();
    };
    auto one = [](const std::string &car, const std::string &track, const std::string &last) {
        return "[{\"car\":" + car + ",\"driver\":" + car + ",\"track\":" + track + ",\"confidence\":5000,\"parts\":[1,2,3,4,5," +
               last + "]}]";
    };
    ok(give("") && shows(2, 0.42f, 0.1f), "a host with an older core sends none, and what is there stays");
    auto refused = [&](const std::string &values) {
        const auto shown = knowledge::show(guest.r.p, guest.own.at(), reinterpret_cast<uintptr_t>(guest.screen.data()),
                                           "{\"knowledge\":" + values + "}", false);
        return !shown.bad.empty() && shown.changed == 0;
    };
    auto after_good = [&](const std::string &bad) {
        return one("3", "7", "6").substr(0, one("3", "7", "6").size() - 1) + "," + bad.substr(1);
    };
    for (const std::string &bad :
         {one("2", "10001", "6"), one("2", "-1", "6"), one("2", "0.5", "6"), one("2", "\"1\"", "6"), one("2", "null", "6"),
          one("2", "1", "10001"), one("2", "1", "null"), one("2", "1", "6,7"), one("20", "1", "6"), one("-1", "1", "6"),
          one("4", "10001", "6"), one("3", "1", "6"), std::string("[3]")})
        ok(refused(after_good(bad)) && shows(2, 0.42f, 0.1f) && shows(3, 1.0f, 0.05f),
           "a value out of range, a part too many or a car that is not there is bad, and the good car before it gets nothing");
    ok(refused("{}"), "no list is bad too");
    ok(give(one("4", "1", "6")) && value(guest, 4, knowledge::TRACK) == 0, "another player's car is left alone");
    const float nan = std::numeric_limits<float>::quiet_NaN();
    guest.r.world.put(block(guest, 3) + knowledge::TRACK, nan);
    ok(refused(one("3", "5", "6")) && std::isnan(value(guest, 3, knowledge::TRACK)),
       "a game whose own values are not what is expected there is left alone");
    guest.r.world.put(block(guest, 3) + knowledge::TRACK, 1.0f);
    guest.r.world.put(block(guest, 2) + knowledge::DATA, uintptr_t(0));
    ok(refused(one("2", "5", "6")) && shows(2, 0.42f, 0.1f), "nor is one without the weights written by half");
    guest.r.world.put(block(guest, 2) + knowledge::DATA, reinterpret_cast<uintptr_t>(asset.data()));
    guest.own.put(sim::SESSION_TYPE, uint8_t(0));
    ok(give(one("2", "5", "6")) && shows(2, 0.42f, 0.1f), "nothing is written before a session");
    guest.own.put(sim::SESSION_TYPE, uint8_t(2));
    guest.r.world.put(guest.weekend + WEEKEND_SIM, uintptr_t(0));
    ok(give(one("2", "5", "6")) && shows(2, 0.42f, 0.1f), "or into the weekend of another session");
    guest.r.world.put(guest.weekend + WEEKEND_SIM, guest.own.at());

    auto known = [](unsigned driver, unsigned track, unsigned confidence, unsigned part = 1000) {
        std::string s = "[{\"car\":2,\"driver\":" + std::to_string(driver) + ",\"track\":" + std::to_string(track) +
                        ",\"confidence\":" + std::to_string(confidence) + ",\"parts\":[";
        for (unsigned i = 1; i <= knowledge::PART_COUNT; i++)
            s += std::to_string(part * i) + (i < knowledge::PART_COUNT ? "," : "]}]");
        return s;
    };
    auto fills = [&](const std::string &values) {
        guest.r.world.put(block(guest, 2) + knowledge::CHANGED, uint8_t(0));
        return give(values) && changed(2) == 1;
    };
    ok(!fills(known(2, 4210, 5010)) && near(value(guest, 2, knowledge::TRACK), 0.421f) && near(kept(2, 0), 0.421f),
       "a value that moved by less than the screen shows goes in and leaves the screen alone");
    ok(fills(known(2, 4260, 5010)) && fills(known(2, 4260, 5060)) && fills(known(2, 4260, 5060, 1100)) &&
           fills(known(2, 4200, 5000)),
       "the next whole percent of the track, the confidence or the parts fills it again, up or down");
    ok(refused(known(2, 4200, 10001)) && near(value(guest, 2, knowledge::CONFIDENCE), 0.5f),
       "a confidence out of range does not");
    const uintptr_t waits = orders::block(0, 2) + car_setup::SUBMITTED;
    guest.r.l.session_setup(true, 4);
    guest.own.put(waits, uint8_t(1));
    ok(give(known(2, 4300, 9000)) && near(value(guest, 2, knowledge::TRACK), 0.43f) &&
           near(value(guest, 2, knowledge::CONFIDENCE), 0.5f),
       "while a set-up waits for the host's answer the car keeps its own confidence, and the rest goes on");
    guest.own.put(waits, uint8_t(0));
    ok(give(known(2, 4300, 9000)) && near(value(guest, 2, knowledge::CONFIDENCE), 0.9f), "and has the host's again after it");
    guest.r.l.session_setup(false, 4);
    guest.own.put(waits, uint8_t(1));
    ok(give(known(2, 4200, 5000)) && near(value(guest, 2, knowledge::CONFIDENCE), 0.5f),
       "a host that sets up no car of another's never answers, so its value counts at once");
    guest.own.put(waits, uint8_t(0));

    // The team's seventh place is its fifth reserve driver's.
    drives(guest, 2, 36, 6);
    ok(value(guest, 2, knowledge::TRACK) == 0 && give(known(2, 9000, 5000)) && value(guest, 2, knowledge::TRACK) == 0 &&
           near(kept(2, 0), 0.42f) && kept(2, 6) == 0,
       "another driver in the car: what the host still sends of the one before is not his");
    ok(give(known(36, 3000, 5000)) && near(value(guest, 2, knowledge::TRACK), 0.3f) && near(kept(2, 6), 0.3f) &&
           near(kept(2, 0), 0.42f),
       "his own goes in and to his own place");
    drives(guest, 2, 2, 0);
    ok(near(value(guest, 2, knowledge::TRACK), 0.42f), "the first driver is back and still knows what he knew");
    drives(guest, 2, 36, 6);
    ok(near(value(guest, 2, knowledge::TRACK), 0.3f), "and so does the reserve driver");
    guest.r.world.put(place(guest, 2, 6), 0.1f);
    ok(give(known(36, 3000, 5000)) && near(kept(2, 6), 0.3f), "a driver's own place that fell behind is put right by itself");
    guest.r.world.put(block(guest, 2) + knowledge::RESERVE, uint8_t(0));
    ok(refused(known(36, 3100, 5000)) && near(value(guest, 2, knowledge::TRACK), 0.3f) && near(kept(2, 6), 0.3f),
       "nothing is written when the game counts the driver among the others");
    drives(guest, 2, 2, 0);
    guest.r.world.put(block(guest, 2) + knowledge::TEAM, team_of(guest, 4));
    ok(refused(known(2, 5000, 5000)) && shows(2, 0.42f, 0.1f) && kept(4, 0) == 0,
       "or when the car's team is not the one it is in");
    guest.r.world.put(block(guest, 2) + knowledge::TEAM, team_of(guest, 2));

    guest.r.l.knowledge(false, 4);
    ok(give(one("2", "5", "6")) && shows(2, 0.42f, 0.1f), "turned off, a guest's game takes none");
    guest.r.l.knowledge(true, 4);
    ok(give(one("2", "5", "6")) && near(value(guest, 2, knowledge::TRACK), 0.0005f), "and turned on again it does");

    guest.own.put(sim::SESSION_TYPE, uint8_t(0));
    ok(give(known(2, 5000, 5000)) && near(value(guest, 2, knowledge::TRACK), 0.0005f), "before a session it takes none");
    guest.own.put(sim::SESSION_TYPE, uint8_t(STATE_OVER));
    ok(give(known(2, 5000, 5000)) && near(value(guest, 2, knowledge::TRACK), 0.5f) && near(kept(2, 0), 0.5f),
       "what the host counted last goes in although the guest's session is over already");

    host.own.put(sim::SESSION_TYPE, uint8_t(STATE_OVER));
    const std::string last = second(n++);
    ok(has(last, "\"knowledge\":[{\"car\":2,"), "the last second has them at once");
    host.r.l.knowledge(false, 9);
    ok(!has(second(n++), "\"knowledge\""), "turned off, a host sends none");
    host.r.l.closed(9);
    ok(has(second(n++), "\"knowledge\""), "until the connection that turned it off is gone");

    host.r.l.knowledge(false, 4);
    host.own.put(sim::SESSION_TYPE, uint8_t(2));
    auto teaches = [&](std::string frame) {
        ok(!has(frame, "\"knowledge\""), "the test's own values are the only ones");
        return frame.insert(frame.size() - 1, ",\"knowledge\":" + known(2, 9000, 9000));
    };
    // A guest in the same room whose own practice goes on while the host is in another session.
    for (RoomGame *g : {&apart, &late}) {
        std::memcpy(g->own.session.data() + sim::PLAYER_TEAM_ID, &guest_team, sizeof guest_team);
        g->own.put(sim::PLAYER_TEAM, uint8_t(1));
    }
    apart.r.l.puppet(true, 4);
    apart.r.l.on_engine_tick();
    apart.own.commit(1, 900000, 1);
    apart.r.tick(apart.own.at());
    teach(apart, 2, 0.2f, 0.1f);
    bool own_goes_on = true;
    for (unsigned i = 0; i < 4; i++) {
        own_goes_on = apart.r.apply(teaches(second(n++))).ok() && apart.r.l.on_sim_step(apart.own.at()) && own_goes_on;
        apart.r.tick(apart.own.at());
    }
    ok(own_goes_on && near(value(apart, 2, knowledge::TRACK), 0.2f) && near(value(apart, 2, knowledge::CONFIDENCE), 0.5f),
       "a practice of the guest's own takes nothing from a host in another session");

    // The host is in its next session, and the guest's game still shows the last one.
    RoomGame next(host_build);
    next.r.control(4);
    next.own.commit(1, 900000, 1);
    next.r.tick(next.own.at());
    next.own.commit(2, 0, 2, 40000);
    const std::string begun = next.finished();
    ok(guest.r.apply(teaches(begun)).ok() && near(value(guest, 2, knowledge::TRACK), 0.5f),
       "what comes of the host's next session waits");
    guest.own.commit(1, 900000, 1);
    guest.r.tick(guest.own.at());
    guest.r.tick(guest.own.at());
    ok(near(value(guest, 2, knowledge::TRACK), 0.5f), "and goes with the session it waited in");

    // The host's session ends before the guest's game shows any of it.
    late.r.l.puppet(true, 4);
    late.own.commit(1, 900000, 1);
    late.r.tick(late.own.at());
    ok(late.r.apply(teaches(second(n++))).ok() && late.r.apply(begun).ok() && !late.r.l.on_sim_step(late.own.at()),
       "the next one is shown");
    late.r.tick(late.own.at());
    ok(value(late, 2, knowledge::TRACK) == 0, "without what came for the one before");

    // One bad value ends it for both cars until the next session, on either side.
    auto told = [](const RoomGame &g, const char *what) {
        return std::count_if(g.r.lines.begin(), g.r.lines.end(), [&](const std::string &l) { return has(l, what); });
    };
    const char *not_shown = "is not shown for the rest of this session", *not_sent = "is not sent for the rest of this session";
    unsigned m = 3;
    auto next_gives = [&](RoomGame &from, const std::string &values) {
        from.own.commit(m, 0, uint8_t(m), 40000);
        m++;
        std::string frame = from.finished();
        frame.insert(frame.size() - 1, ",\"knowledge\":" + values);
        const bool applied = late.r.apply(frame).ok();
        late.r.tick(late.own.at());
        return applied;
    };
    ok(next_gives(next, known(2, 3000, 5000)) && near(value(late, 2, knowledge::TRACK), 0.3f), "what comes for this one goes in");
    ok(next_gives(next, known(2, 10001, 5000)) && near(value(late, 2, knowledge::TRACK), 0.3f) && told(late, not_shown) == 1,
       "a bad value does not, its second still does, and the log says so");
    ok(next_gives(next, known(2, 3500, 5000)) && next_gives(next, known(2, 10001, 5000)) &&
           near(value(late, 2, knowledge::TRACK), 0.3f) && told(late, not_shown) == 1,
       "nothing more is shown in this session, and the log says it once");
    late.r.l.knowledge(false, 4);
    late.r.l.knowledge(true, 4);
    ok(next_gives(next, known(2, 3500, 5000)) && near(value(late, 2, knowledge::TRACK), 0.3f), "not even when turned off and on");
    RoomGame third(host_build);
    third.r.control(4);
    third.own.commit(1, 900000, 1);
    third.r.tick(third.own.at());
    m = 2;
    ok(next_gives(third, known(2, 4000, 5000)) && near(value(late, 2, knowledge::TRACK), 0.3f), "the host's next session waits");
    late.own.commit(1, 900000, 1);
    late.r.tick(late.own.at());
    ok(next_gives(third, known(2, 4000, 5000)) && !late.r.l.on_sim_step(late.own.at()), "until it is on screen here");
    late.r.tick(late.own.at());
    ok(near(value(late, 2, knowledge::TRACK), 0.4f), "and then it is shown again");

    host.r.l.closed(4);
    host.r.control(4);
    host.own.put(sim::SESSION_TYPE, uint8_t(STATE_OVER));
    ok(has(second(n++), "\"knowledge\"") && told(host, not_sent) == 0, "a host sends as long as all reads");
    teach(host, 3, nan, 0.1f);
    ok(!has(second(n++), "\"knowledge\"") && told(host, not_sent) == 1, "one car that does not read ends it for every car");
    teach(host, 3, 0.5f, 0.1f);
    ok(!has(second(n++), "\"knowledge\"") && told(host, not_sent) == 1, "for the rest of the session, said once");
    host.own.commit(1, 900000, 1);
    host.r.tick(host.own.at());
    ok(has(second(2), "\"knowledge\""), "the next session is sent again");
}

// What the drivers say of their set-ups, from the host's game to the guest's. Cars 2 and 3 are the guest's.
static void driver_feedback(const Layout &host_build, const Layout &guest_build)
{
    using namespace f1m;
    using namespace f1m::recording;
    using Five = std::array<float, feedback::EFFECTS>;
    using Order = std::array<uint8_t, feedback::EFFECTS>;
    const std::string who = std::string(host_build.build) + " hosts " + guest_build.build + ": ";
    auto ok = [&](bool good, const char *what) { expect(good, (who + what).c_str()); };
    std::array<uint8_t, 0x40> asset{};
    const float weights[3] = {0.4f, 0.25f, 0.5f};
    std::memcpy(asset.data() + feedback::WEIGHT, weights, sizeof weights);
    std::vector<uint8_t> heap(feedback::RECORD_SIZE * 40);
    RoomGame host(host_build), guest(guest_build);
    auto block = [](const RoomGame &g, unsigned car) { return setup::block(g.weekend, car) - setup::IN_BLOCK; };
    auto read = [&](const RoomGame &g, unsigned car, uintptr_t off, auto v) {
        std::memcpy(&v, reinterpret_cast<const void *>(block(g, car) + off), sizeof v);
        return v;
    };
    auto put = [&](RoomGame &g, unsigned car, uintptr_t off, auto v) { g.r.world.put(block(g, car) + off, v); };
    auto record = [](int32_t i) { return feedback::RECORDS + uintptr_t(i) * feedback::RECORD_SIZE; };
    // As the game does it for a set-up it has not had yet (rva 0x224fc90): a new record, and all five effects open again.
    const Order orders[2] = {{3, 0, 4, 1, 2}, {0, 1, 2, 3, 4}};
    auto confirm = [&](RoomGame &g, unsigned car, float setup) {
        const int32_t i = read(g, car, feedback::COUNT, int32_t{});
        put(g, car, feedback::COUNT, i + 1);
        put(g, car, feedback::CURRENT, i);
        put(g, car, record(i), Five{setup, 0.25f, 0.5f, 0.75f, 1.0f});
        put(g, car, feedback::ORDER, orders[&g == &guest]);
        put(g, car, feedback::NEXT, uint8_t(0));
        put(g, car, feedback::LEFT, uint8_t(5));
    };
    // The host's game after the driver has spoken of `spoken` effects, with the scores its own set-up has.
    const Five scores{0.10f, 0.20f, 0.304f, 0.40f, 0.50f}, least{0.1f, 0.2f, 0.3f, 0.4f, 0.5f},
        most{0.6f, 0.7f, 0.8f, 0.9f, 1.0f};
    auto speaks = [&](unsigned car, uint8_t spoken, float total) {
        const int32_t i = read(host, car, feedback::CURRENT, int32_t{});
        put(host, car, feedback::LEFT, uint8_t(5 - spoken));
        put(host, car, feedback::NEXT, std::min<uint8_t>(spoken, 4));
        put(host, car, record(i) + feedback::SCORES, scores);
        put(host, car, feedback::LEAST, least);
        put(host, car, feedback::MOST, most);
        put(host, car, record(i) + feedback::TOTAL, spoken == 5 ? total : 0.0f);
        if (spoken == 5)
            put(host, car, feedback::BEST, i);
    };
    auto near = [](float a, float b) { return std::fabs(a - b) < 0.0001f; };
    auto all_near = [&](const Five &a, const Five &b) { return std::equal(a.begin(), a.end(), b.begin(), near); };
    auto scored = [&](unsigned car, int32_t i) { return read(guest, car, record(i) + feedback::SCORES, Five{}); };
    auto left = [&](unsigned car) { return read(guest, car, feedback::LEFT, uint8_t{}); };
    for (RoomGame *g : {&host, &guest}) {
        g->r.p.allow(asset.data(), asset.size());
        g->r.p.allow(heap.data(), heap.size());
        std::memcpy(g->screen.data() + setup::WEEKEND, &g->weekend, sizeof g->weekend);
        g->own.session[sim::TEAM_COUNT] = 10;
        for (unsigned i = 0; i < 20; i++) {
            g->own.put(sim::CARS + i * sim::CAR_STRIDE + sim::CAR_TEAM, uint8_t(i >> 1));
            put(*g, i, knowledge::DATA, reinterpret_cast<uintptr_t>(asset.data()));
            put(*g, i, knowledge::TEAM, g->weekend + setup::BLOCK - 8 + (i >> 1) * setup::TEAM_STRIDE);
            put(*g, i, knowledge::DRIVER, uint32_t(i));
            put(*g, i, feedback::ORDER_COUNT, int32_t(5));
            put(*g, i, feedback::BEST, int32_t(-1));
            put(*g, i, feedback::MOST, Five{1, 1, 1, 1, 1});
            confirm(*g, i, 0.5f);
        }
        for (unsigned team = 0; team < 10; team++) {
            const int64_t id = team == 1 ? 4 : 20 + team;
            std::memcpy(g->own.session.data() + sim::TEAMS + team * sim::TEAM_STRIDE, &id, sizeof id);
        }
    }
    // What the driver looks for: the game keeps it beside the zones, and it stays in the host's game.
    const uintptr_t perfect = 0xbd4;
    put(host, 2, perfect, Five{0.1357f, 0.1357f, 0.1357f, 0.1357f, 0.1357f});
    put(guest, 2, perfect, Five{0.2468f, 0.2468f, 0.2468f, 0.2468f, 0.2468f});
    const int64_t host_team = 20, guest_team = 4;
    std::memcpy(host.own.session.data() + sim::PLAYER_TEAM_ID, &host_team, sizeof host_team);
    std::memcpy(guest.own.session.data() + sim::PLAYER_TEAM_ID, &guest_team, sizeof guest_team);
    guest.own.put(sim::PLAYER_TEAM, uint8_t(1));
    host.r.control(4);
    guest.r.l.puppet(true, 4);
    guest.own.commit(1, 900000, 1);
    guest.r.tick(guest.own.at());

    unsigned n = 2;
    auto second = [&] {
        host.own.commit(n, 0, uint8_t(n), 40000);
        n++;
        return host.finished();
    };
    auto list = [](const std::string &json) {
        swofty::json::Error err;
        return swofty::json::parse(json, &err);
    };
    const std::map<uint8_t, Controller> driving = {
        {0, Controller::player}, {2, Controller::remote}, {3, Controller::remote}, {4, Controller::ai}};
    auto sent = [&] {
        feedback::Sender sender;
        return list(sender.due(host.r.p, host.own.at(), reinterpret_cast<uintptr_t>(host.screen.data()), driving, 0));
    };
    auto give = [&](const swofty::json::Value &feedback) {
        const auto shown = feedback::show(guest.r.p, guest.own.at(), reinterpret_cast<uintptr_t>(guest.screen.data()),
                                          "{\"feedback\":" + swofty::json::dump(feedback) + "}");
        return shown;
    };

    speaks(2, 2, 0);
    const std::string first = second();
    auto cars = list(first)["feedback"];
    ok(cars.if_array() && cars.if_array()->size() == 2 && cars[0]["car"].as_int() == 2 && cars[1]["car"].as_int() == 3,
       "the host sends what the other players' drivers say, and no other car's");
    ok(swofty::json::dump(cars[0]["scores"]) == "[10,0,0,40,0]" && cars[0]["left"].as_int() == 3 &&
           cars[0]["total"].as_int() == 0 && cars[0]["best"].is_null(),
       "with the scores of the two effects he has spoken of, and nothing of the other three");
    ok(!has(swofty::json::dump(cars), "1357"), "and never the set-up he looks for");
    ok(swofty::json::dump(cars[0]).size() < 260, "in under 260 bytes a car");

    ok(guest.r.apply(first).ok() && left(2) == 5, "nothing is written before the host's race is on the guest's screen");
    guest.r.l.on_sim_step(guest.own.at());
    guest.r.tick(guest.own.at());
    ok(left(2) == 3 && left(3) == 5 && read(guest, 2, feedback::NEXT, uint8_t{}) == 2 &&
           read(guest, 2, feedback::ORDER, Order{}) == orders[0],
       "the guest's game counts two of five, in the host's order");
    ok(all_near(scored(2, 0), {0.1f, 0, 0, 0.4f, 0}) && all_near(read(guest, 2, feedback::LEAST, Five{}), least) &&
           all_near(read(guest, 2, feedback::MOST, Five{}), most),
       "with their scores and the zones");
    ok(near(read(guest, 2, record(0) + feedback::MEAN, 0.0f), 0.1f) && near(read(guest, 2, feedback::SHARE, 0.0f), 0.04f) &&
           read(guest, 2, record(0) + feedback::TOTAL, 0.0f) == 0 && read(guest, 2, knowledge::CHANGED, uint8_t{}) == 1,
       "their share of the confidence, no total yet, and the screen filled again");
    ok(all_near(read(guest, 2, perfect, Five{}), {0.2468f, 0.2468f, 0.2468f, 0.2468f, 0.2468f}) &&
           all_near(read(guest, 2, record(0), Five{}), {0.5f, 0.25f, 0.5f, 0.75f, 1.0f}),
       "the guest's own set-up and what its game keeps as perfect are not touched");
    ok(left(0) == 5 && left(4) == 5, "no other car is written");
    put(guest, 2, knowledge::CHANGED, uint8_t(0));
    ok(give(cars).changed == 0 && read(guest, 2, knowledge::CHANGED, uint8_t{}) == 0, "the same again changes nothing");

    speaks(2, 5, 0.3f);
    cars = sent();
    ok(swofty::json::dump(cars[0]["scores"]) == "[10,20,30,40,50]" && cars[0]["total"].as_int() == 30 &&
           cars[0]["best"]["total"].as_int() == 30 && give(cars).changed == 1,
       "with all five the total comes too, in the whole percent the screen has");
    ok(left(2) == 0 && read(guest, 2, feedback::NEXT, uint8_t{}) == 4 && read(guest, 2, feedback::BEST, int32_t{}) == 0 &&
           near(read(guest, 2, record(0) + feedback::TOTAL, 0.0f), 0.3f),
       "and the set-up is the guest's best");

    // The guest confirms another set-up, which the host's crew has not fitted yet.
    confirm(guest, 2, 0.6f);
    ok(give(cars).changed == 0 && left(2) == 5 && all_near(scored(2, 1), {}) && near(scored(2, 0)[4], 0.5f),
       "what he said of the set-up before does not count for the one just confirmed");
    ok(has(give(cars).why, "car 2 has another set-up here"), "and the log says why nothing is shown");
    confirm(host, 2, 0.6f + 0.00004f);
    speaks(2, 1, 0);
    cars = sent();
    ok(give(cars).changed == 1 && left(2) == 4 && all_near(scored(2, 1), {0, 0, 0, 0.4f, 0}) &&
           read(guest, 2, feedback::BEST, int32_t{}) == 0 && near(read(guest, 2, record(1), 0.0f), 0.6f),
       "with the host's car on it too he starts anew, and the best one stays");
    put(host, 2, feedback::CURRENT, int32_t(0));
    put(host, 2, feedback::LEFT, uint8_t(0));
    ok(give(sent()).changed == 0, "a set-up taken back at the host's alone waits for the guest's");
    put(guest, 2, feedback::CURRENT, int32_t(0));
    ok(give(sent()).changed == 1 && left(2) == 0 && near(scored(2, 0)[4], 0.5f), "and is complete at once with it");

    // A guest who comes back has no record of the best one.
    put(host, 2, feedback::CURRENT, int32_t(1));
    speaks(2, 3, 0);
    put(guest, 2, feedback::COUNT, int32_t(1));
    put(guest, 2, feedback::BEST, int32_t(-1));
    put(guest, 2, record(0), Five{0.6f, 0.25f, 0.5f, 0.75f, 1.0f});
    ok(give(sent()).changed == 1 && left(2) == 2 && read(guest, 2, feedback::BEST, int32_t{}) == -1,
       "without the host's best set-up here the rest still goes in");
    // More set-ups than the block holds are on the heap.
    std::memcpy(heap.data() + 35 * feedback::RECORD_SIZE, Five{0.6f, 0.25f, 0.5f, 0.75f, 1.0f}.data(), sizeof(Five));
    put(guest, 2, feedback::HEAP, reinterpret_cast<uintptr_t>(heap.data()));
    put(guest, 2, feedback::COUNT, int32_t(36));
    put(guest, 2, feedback::CURRENT, int32_t(35));
    speaks(2, 4, 0);
    cars = sent();
    float spoken = 0;
    ok(give(cars).changed == 1, "a car with more set-ups than its block holds takes it as well");
    std::memcpy(&spoken, heap.data() + 35 * feedback::RECORD_SIZE + feedback::SCORES, sizeof spoken);
    ok(near(spoken, 0.1f) && near(scored(2, 0)[1], 0), "in the record on the heap");

    put(guest, 2, knowledge::DRIVER, uint32_t(36));
    speaks(2, 5, 0.3f);
    const auto last = sent();
    ok(give(last).changed == 0 && !give(last).why.empty() && left(2) == 1, "what another driver said is not his");
    put(guest, 2, knowledge::DRIVER, uint32_t(2));

    // One bad value and nothing of the frame goes in, not even the good car before it.
    speaks(3, 5, 0.3f);
    const auto good = sent();
    auto refused = [&](const char *key, swofty::json::Value v) {
        auto bad = good;
        bad[1][key] = std::move(v);
        const auto shown = give(bad);
        return !shown.bad.empty() && shown.changed == 0 && left(2) == 1 && left(3) == 5;
    };
    auto five = [](int64_t a, int64_t b, int64_t c, int64_t d, int64_t e) { return swofty::json::Value::array({a, b, c, d, e}); };
    ok(refused("left", 6) && refused("left", -1) && refused("left", "1") && refused("left", nullptr), "a count out of range");
    ok(refused("order", five(0, 1, 2, 3, 3)) && refused("order", five(0, 1, 2, 3, 5)) &&
           refused("order", swofty::json::Value::array({0})),
       "an order that is none");
    ok(refused("scores", five(0, 0, 0, 0, 101)) && refused("total", 101) && refused("least", five(0, 0, 0, 0, 10001)) &&
           refused("most", five(0, 0, 0, 0, -1)) && refused("setup", five(0, 0, 0, 0, 10001)) && refused("best", 3) &&
           refused("driver", 256) && refused("car", 2) && refused("car", 20),
       "or a score, zone, set-up, driver or car that can't be is bad");
    const std::pair<uintptr_t, int32_t> wrong[] = {
        {feedback::COUNT, 33}, {feedback::CURRENT, 1}, {feedback::BEST, 7}, {feedback::ORDER_COUNT, 4}};
    for (const auto &[off, value] : wrong) {
        const auto was = read(guest, 3, off, int32_t{});
        put(guest, 3, off, value);
        const auto shown = give(good);
        ok(!shown.bad.empty() && shown.changed == 0 && left(2) == 1,
           "a list of this game's own that is not as expected is left alone");
        put(guest, 3, off, was);
    }
    put(guest, 3, feedback::COUNT, int32_t(0));
    ok(give(good).bad.empty() && left(3) == 5 && left(2) == 0,
       "a car without a set-up yet takes none, and the other one its own");
    put(guest, 3, feedback::COUNT, int32_t(1));
    guest.own.put(sim::SESSION_TYPE, uint8_t(0));
    ok(give(good).changed == 0, "nothing is written before a session");
    guest.own.put(sim::SESSION_TYPE, uint8_t(2));

    // Through the frames: its own switch, the one of what practice taught, and its own end on a bad value.
    auto told = [](const RoomGame &g, const char *what) {
        return std::count_if(g.r.lines.begin(), g.r.lines.end(), [&](const std::string &l) { return has(l, what); });
    };
    auto applies = [&](const swofty::json::Value &feedback, const char *also = "") {
        std::string f = second();
        f.insert(f.size() - 1, ",\"feedback\":" + swofty::json::dump(feedback) + also);
        const bool applied = guest.r.apply(f).ok();
        guest.r.tick(guest.own.at());
        return applied;
    };
    host.r.l.feedback(false, 9);
    guest.r.l.feedback(false, 4);
    ok(applies(good) && left(3) == 5, "turned off, a guest's game takes none");
    guest.r.l.feedback(true, 4);
    guest.r.l.knowledge(false, 4);
    ok(applies(good) && left(3) == 5, "nor with what practice taught turned off");
    guest.r.l.knowledge(true, 4);
    ok(applies(good) && left(3) == 0, "and turned on again it does");
    auto bad = good;
    bad[0]["left"] = 9;
    confirm(guest, 3, 0.5f);
    const char *not_shown = "of the player's own cars is not shown for the rest of this session: car 2, a value of the host's";
    ok(applies(bad) && applies(good) && left(3) == 5 && told(guest, not_shown) == 1,
       "after a bad value nothing more is shown in this session, and the log says it once");
    ok(applies(good, ",\"knowledge\":[{\"car\":2,\"driver\":2,\"track\":4200,\"confidence\":5000,\"parts\":[1,2,3,4,5,6]}]") &&
           near(read(guest, 2, knowledge::TRACK, 0.0f), 0.42f) && left(3) == 5,
       "while what practice taught goes on");

    // A session's last seconds are due at once.
    host.own.put(sim::SESSION_TYPE, uint8_t(STATE_OVER));
    ok(!has(second(), "\"feedback\""), "turned off, a host sends none");
    host.r.l.closed(9);
    ok(has(second(), "\"feedback\""), "until the connection that turned it off is gone");
    put(host, 3, feedback::LEFT, uint8_t(6));
    const std::string without = second();
    put(host, 3, feedback::LEFT, uint8_t(0));
    ok(!has(without, "\"feedback\"") && !has(second(), "\"feedback\"") && has(without, "\"knowledge\"") &&
           told(host, "is not sent for the rest of this session: car 3, feedback left") == 1,
       "a value the host's game can't have ends the sending for the session, said once, and only of this");
}

// The orders a guest gives in a session of its own, while the room is there and the host's is not on screen.
static void own_session_orders()
{
    using namespace f1m;
    using namespace f1m::recording;
    constexpr uintptr_t PACE = sim::DRIVER_COMMANDS + 0x3;
    constexpr unsigned SECONDS = orders::Echo::PATIENCE * 2;
    struct Room {
        RoomGame guest{game};
        Fake hp;
        SimImage host{hp, 20};
        unsigned n = 50;

        Room()
        {
            host.put(PACE, uint8_t(1));
            guest.r.l.puppet(true, 4);
            guest.own.commit(1, 900000, 1);
            guest.r.tick(guest.own.at());
        }
        bool frame(int64_t stage, float distance)
        {
            host.commit(++n, 0, 1, distance);
            return guest.r.apply(recorded_frame(host, stage)).ok();
        }
        void order(uint8_t pace)
        {
            guest.own.put(PACE - 1, uint8_t(1));
            guest.own.put(PACE, pace);
        }
        bool ordered(uint8_t pace) { return guest.own.get<uint8_t>(PACE) == pace && guest.own.get<uint8_t>(PACE - 1); }
        // The host's seconds come while the guest's own session goes on.
        bool own_goes_on(int64_t stage, float distance, uint8_t pace)
        {
            bool good = true;
            for (unsigned at = 2; at < 2 + SECONDS; at++) {
                good = frame(stage, distance) && guest.r.l.on_sim_step(guest.own.at()) && ordered(pace) && good;
                guest.own.commit(at, 900000, 1);
                guest.r.tick(guest.own.at());
            }
            return good;
        }
    };
    {
        Room room;
        room.order(4);
        expect(room.own_goes_on(5, 1000, 4), "an order in a guest's own session stays while the host is in another stage");
        room.guest.own.put(PACE - 1, uint8_t(0));
        expect(room.frame(5, 1000) && room.guest.own.get<uint8_t>(PACE) == 4, "one its game carried out too");
    }
    {
        Room room;
        room.order(4);
        expect(room.own_goes_on(9, Puppet::START_METRES - 100, 4), "an order in a guest's own start of the race stays");
        expect(room.frame(9, 1000) && !room.guest.r.l.on_sim_step(room.guest.own.at()) && room.ordered(4),
               "and is still there as the host's race comes on screen");
        bool waits = true;
        for (unsigned i = 1; i < orders::Echo::PATIENCE; i++)
            waits = room.frame(9, 1000) && room.ordered(4) && waits;
        expect(waits, "from then on the host's game has its usual time to take it");
        expect(room.frame(9, 1000) && room.guest.own.get<uint8_t>(PACE) == 1 && !room.guest.own.get<uint8_t>(PACE - 1),
               "and what the host's game has shows after that");
    }
}

// A game in the race, with what its screens keep of it: the rows of the finished laps, the plans of the player's cars and
// the lap graph its own function draws. Cars 2 and 3 are the guest's.
struct RaceScreens {
    using Graph = std::map<unsigned, float>;
    RoomGame g;
    std::vector<uint8_t> view = std::vector<uint8_t>(0x1000, 0), plans = std::vector<uint8_t>(2 * f1m::laps::SLOT_SIZE, 0),
                         sets = std::vector<uint8_t>(20 * f1m::car_setup::TYRE_SET_SIZE, 0),
                         asset = std::vector<uint8_t>(0x800, 0), fuel = std::vector<uint8_t>(0x80, 0);
    std::vector<std::vector<uint8_t>> rows = std::vector<std::vector<uint8_t>>(20);
    static constexpr unsigned LAPS = 57;
    std::map<unsigned, Graph> tyre, tank;
    std::vector<std::array<uintptr_t, 4>> followed;
    std::vector<std::array<uintptr_t, 5>> stints;
    unsigned points = 0;
    float burn = 0;

    template <class T> static void put(std::vector<uint8_t> &v, uintptr_t off, T value)
    {
        std::memcpy(v.data() + off, &value, sizeof value);
    }
    static uintptr_t address(std::vector<uint8_t> &v) { return reinterpret_cast<uintptr_t>(v.data()); }

    RaceScreens(const Layout &build, unsigned team, int64_t id) : g(build, 9, nullptr, 800)
    {
        using namespace f1m;
        using namespace f1m::laps;
        for (auto *v : {&view, &plans, &sets, &asset, &fuel})
            g.r.p.allow(v->data(), v->size());
        g.r.p.allow(g.screen.data(), g.screen.size());
        std::memcpy(g.screen.data() + setup::WEEKEND, &g.weekend, sizeof g.weekend);
        g.own.session[sim::TEAM_COUNT] = 10;
        g.r.l.allow_saved_laps(true);
        g.own.session[car_setup::STAGE] = car_setup::RACE;
        for (unsigned i = 0; i < 20; i++) {
            const uintptr_t block = sim::CARS + i * sim::CAR_STRIDE;
            g.own.put(block + sim::CAR_TEAM, uint8_t(i >> 1));
            g.own.put(block + CAR_DATA_ASSET, address(asset));
            g.own.put(block + CAR_FUEL, 1.0f);
            g.own.put(FUEL_TABLES + FUEL_BASE + (i * FUEL_BASE_STRIDE + FUEL_FIELD) * 4, int32_t(50));
            g.r.world.put(g.weekend + car_setup::TYRE_SETS + i * car_setup::TYRE_SETS_STRIDE, address(sets));
            g.r.world.put(g.weekend + car_setup::TYRE_SETS + i * car_setup::TYRE_SETS_STRIDE + 8, int32_t(20));
            rows[i].assign(ROW_SIZE * MAX_LAPS, 0);
            g.r.p.allow(rows[i].data(), rows[i].size());
            put(view, ROWS + i * 16, address(rows[i]));
            put(view, ROWS + i * 16 + 12, int32_t(MAX_LAPS));
            lap(i, 1);
        }
        for (unsigned i = 0; i < 20; i++)
            sets[i * car_setup::TYRE_SET_SIZE + car_setup::TYRE_SET_TYPE] = uint8_t(i % 5);
        for (unsigned n = 0; n < 10; n++) {
            const int64_t other = n == 0 ? 20 : n == 1 ? 4 : 20 + n;
            std::memcpy(g.own.session.data() + sim::TEAMS + n * sim::TEAM_STRIDE, &other, sizeof other);
        }
        std::memcpy(g.own.session.data() + sim::PLAYER_TEAM_ID, &id, sizeof id);
        g.own.put(sim::PLAYER_TEAM, uint8_t(team));
        put(asset, ASSET_FUEL, address(fuel));
        put(fuel, FUEL_WEIGHT, 1.4f);
        g.own.put(VIEW, address(view));
        put(view, VIEW_SIM, g.own.at());
        put(view, PLANS, address(plans));
        for (unsigned seat = 0; seat < 2; seat++) {
            const uintptr_t slot = seat * SLOT_SIZE;
            plans[slot] = uint8_t(team * 2 + seat);
            put(plans, slot + SLOT_DONE, address(plans) + slot + SLOT_PLANS);
            put(plans, slot + SLOT_PLANS + PLAN_STINTS, int32_t(1));
        }
        auto &fns = g.r.p.fns;
        // As the game's own: the lap after the finished ones, and all to the end after it.
        fns[at(g.r.rows, "race.puppet.laps")] = [this](uintptr_t screens, uintptr_t point, uintptr_t done) {
            std::array<float, 7> v;
            std::memcpy(v.data(), reinterpret_cast<const void *>(point), sizeof v);
            const unsigned car = *reinterpret_cast<const uint8_t *>(point);
            points += screens == address(view);
            burn = v[6];
            for (unsigned x = unsigned(done) + 1; x <= LAPS; x++) {
                tyre[car][x] = v[5];
                tank[car][x] = v[4];
            }
            return uintptr_t(0);
        };
        fns[at(g.r.rows, "race.puppet.stint_plan")] = [this](uintptr_t which, uintptr_t car, uintptr_t when) {
            followed.push_back({which == address(plans), car, when, g.r.p.fourth});
            return uintptr_t(0);
        };
        fns[at(g.r.rows, "race.puppet.stint")] = [this](uintptr_t which, uintptr_t car, uintptr_t when) {
            const auto &a = g.r.p.last6;
            stints.push_back({which == address(plans), car, when, a[3], a[4]});
            uint8_t *done = plans.data() + (car & 1) * SLOT_SIZE + SLOT_PLANS;
            done[PLAN_STINT]++;
            done[PLAN_STINTS]++;
            return uintptr_t(0);
        };
    }
    void lap(unsigned car, int32_t n) { put(g.own.actors[car], f1m::cardata::CAR_DATA + f1m::cardata::LAP_COUNT, n); }
    static uint8_t worn(unsigned car, unsigned row) { return uint8_t(99 - row - car); }
    static float left(unsigned row) { return 100 - 1.5f * float(row + 1); }
    // Every car finishes a lap.
    void finish_lap()
    {
        using namespace f1m::laps;
        for (unsigned car = 0; car < 20; car++) {
            int32_t n = 0;
            std::memcpy(&n, &view[ROWS + car * 16 + 8], sizeof n);
            uint8_t *row = rows[car].data() + n * ROW_SIZE;
            const float tank_now = left(unsigned(n));
            row[ROW_CAR] = uint8_t(car);
            row[ROW_LAP] = uint8_t(n);
            std::memcpy(row + ROW_FUEL, &tank_now, sizeof tank_now);
            row[ROW_ERS] = 97;
            row[ROW_GEARBOX] = 96;
            row[ROW_ENGINE] = 95;
            row[ROW_TYRE] = worn(car, unsigned(n));
            put(view, ROWS + car * 16 + 8, n + 1);
            lap(car, n + 2);
        }
    }
    size_t finished_laps(unsigned car) const
    {
        int32_t n = 0;
        std::memcpy(&n, &view[f1m::laps::ROWS + car * 16 + 8], sizeof n);
        return size_t(n);
    }
    void leaves_box(unsigned car, uint8_t set)
    {
        const uintptr_t block = f1m::sim::CARS + car * f1m::sim::CAR_STRIDE;
        g.own.put(block + f1m::laps::STOPS, uint8_t(g.own.get<uint8_t>(block + f1m::laps::STOPS) + 1));
        g.own.put(block + f1m::laps::TYRE_SET, set);
    }
    unsigned stops(unsigned car) const { return g.own.car<uint8_t>(car, f1m::laps::STOPS); }
    unsigned stint(unsigned car) const
    {
        return plans[(car & 1) * f1m::laps::SLOT_SIZE + f1m::laps::SLOT_PLANS + f1m::laps::PLAN_STINT];
    }
    // Whether the line is the host's up to the start of lap `to`.
    bool line(unsigned car, unsigned to)
    {
        for (unsigned x = 2; x <= to; x++)
            if (tyre[car][x] != float(worn(car, x - 2)) || std::fabs(tank[car][x] - left(x - 2)) > 0.006f)
                return false;
        return true;
    }
};

// A race's finished laps and stops, from the host's game to the guest's pages.
static void race_laps(const Layout &host_build, const Layout &guest_build)
{
    using namespace f1m;
    using namespace f1m::recording;
    const std::string who = std::string(host_build.build) + " hosts " + guest_build.build + ", laps: ";
    auto ok = [&](bool good, const char *what) { expect(good, (who + what).c_str()); };
    RaceScreens host(host_build, 0, 20), guest(guest_build, 1, 4);
    host.g.r.control(4);
    auto joins = [](RaceScreens &s) {
        s.g.r.l.puppet(true, 4);
        s.g.own.commit(1, 900000, 1);
        s.g.r.tick(s.g.own.at());
    };
    joins(guest);
    unsigned n = 1;
    auto second = [&] {
        n++;
        host.g.own.commit(n, 0, uint8_t(n), 40000);
        return host.g.finished();
    };
    auto shows = [](RaceScreens &s, const std::string &frame) {
        const bool took = s.g.r.apply(frame).ok();
        s.g.r.l.on_sim_step(s.g.own.at());
        s.g.r.tick(s.g.own.at());
        s.g.r.l.on_engine_tick();
        return took;
    };
    auto without = [](std::string frame) {
        const size_t from = frame.find(",\"laps\":{");
        if (from == std::string::npos)
            return frame;
        int depth = 0;
        size_t to = from + 8;
        do
            depth += frame[to] == '{' ? 1 : frame[to] == '}' ? -1 : 0;
        while (++to < frame.size() && depth);
        return frame.erase(from, to - from);
    };

    std::string frame = second();
    swofty::json::Error err;
    auto sent = swofty::json::parse(frame, &err)["laps"];
    ok(err.ok() && sent["cars"].if_array() && sent["cars"].if_array()->size() == 2 &&
           (*sent["cars"].if_array())[0]["car"].as_int() == 2 && (*sent["cars"].if_array())[1]["car"].as_int() == 3 &&
           sent["stops"].if_array() && sent["stops"].if_array()->size() == 20,
       "the host sends the laps of the other players' cars, and the number of stops of every car");
    ok(shows(guest, frame) && !guest.points && guest.stints.empty(), "nothing is drawn before a lap is over");

    for (unsigned lap = 1; lap <= 12; lap++) {
        host.finish_lap();
        const unsigned before = guest.points;
        ok(shows(guest, second()) && guest.points == before + 2, "a finished lap is one more point for each of the guest's cars");
        guest.lap(2, int32_t(lap + 1));
        guest.lap(3, int32_t(lap + 1));
        ok(shows(guest, second()) && guest.points == before + 2 && guest.line(2, lap + 1) && guest.line(3, lap + 1),
           "with the host's values, and none twice");
    }
    ok(std::fabs(guest.burn - 1.2f) < 0.001f, "with what the host's car takes for a lap");
    ok(!guest.tyre.contains(0) && !guest.tyre.contains(4), "no other car's line is drawn");

    host.leaves_box(2, 7);
    guest.g.own.put(sim::DRIVER_COMMANDS + 2 * sim::COMMAND_STRIDE + 3, uint8_t(3));
    frame = second();
    ok(shows(guest, frame) && guest.stints == std::vector<std::array<uintptr_t, 5>>{{1, 2, 13, 7, guest.stints.at(0)[4]}} &&
           guest.followed == std::vector<std::array<uintptr_t, 4>>{{1, 2, 13, 2}},
       "a stop takes the car's plan to the next stint, with the lap, the tyre set and its kind");
    ok(guest.stops(2) == 1 && guest.stops(3) == 0 && guest.stops(4) == 0 && guest.stint(2) == 1 && guest.stint(3) == 0,
       "and is counted for that car alone");
    host.leaves_box(4, 3);
    host.leaves_box(0, 3);
    host.leaves_box(19, 3);
    ok(shows(guest, second()) && guest.stops(4) == 1 && guest.stops(0) == 1 && guest.stops(19) == 1 && guest.stops(1) == 0 &&
           guest.stops(2) == 1 && guest.stints.size() == 1,
       "a stop of the host's or of a car nobody plays is counted too, and is all that changes for it");
    shows(guest, frame);
    for (unsigned i = 0; i < 3; i++)
        shows(guest, second());
    ok(guest.stints.size() == 1 && guest.followed.size() == 1 && guest.stops(2) == 1, "once, however often it comes");

    for (unsigned lap = 13; lap <= 30; lap++) {
        host.finish_lap();
        if (lap == 20)
            host.leaves_box(3, 9);
        if (lap == 25)
            host.leaves_box(2, 11);
        shows(guest, second());
        guest.lap(2, int32_t(lap + 1));
        guest.lap(3, int32_t(lap + 1));
    }
    ok(guest.line(2, 31) && guest.line(3, 31) && guest.stint(2) == 2 && guest.stint(3) == 1 && guest.stops(2) == 2 &&
           guest.stops(3) == 1 && guest.stints.size() == 3,
       "a race on, both lines and all three stops are there");

    RaceScreens back(guest_build, 1, 4);
    joins(back);
    back.lap(2, 31);
    back.lap(3, 31);
    const auto whole = [&] { return back.line(2, 31) && back.line(3, 31); };
    unsigned took = 0;
    while (took < 40 && !whole()) {
        shows(back, second());
        took++;
    }
    ok(whole() && back.points == 60, "a guest that comes back has every lap again, each drawn once");
    ok(took <= 16, "within 16 seconds");
    ok(back.stint(2) == 2 && back.stint(3) == 1 && back.stops(2) == 2 && back.stops(3) == 1 && back.stops(4) == 1 &&
           back.stops(19) == 1 && back.stops(5) == 0 && back.stints.size() == 3 && back.stints[0][2] == 13 &&
           back.stints[1][2] == 26,
       "and its stops, with the laps they were on");

    RaceScreens early(guest_build, 1, 4);
    joins(early);
    for (unsigned i = 0; i < 12; i++)
        shows(early, second());
    ok(early.points == 2 && early.line(2, 2), "no lap is drawn before the page is there");

    RaceScreens gap(guest_build, 1, 4);
    joins(gap);
    gap.lap(2, 31);
    auto only = [&](const std::string &cars, const std::string &stops = "[]") {
        std::string f = without(second());
        f.insert(f.size() - 1,
                 ",\"laps\":{\"stage\":6,\"second\":" + std::to_string(n) + ",\"stops\":" + stops + ",\"cars\":[" + cars + "]}");
        return shows(gap, f);
    };
    ok(only("{\"car\":2,\"stops\":0,\"pits\":[],\"burn\":1000,\"rows\":[[0,95,96,97,98,9850],[2,95,96,97,96,9550]]}") &&
           gap.points == 1 && gap.tyre[2][3] == 98,
       "a lap that is missing keeps the ones after it out");
    ok(only("{\"car\":2,\"stops\":0,\"pits\":[],\"burn\":1000,\"rows\":[[1,95,96,97,97,9700]]}") && gap.points == 3 &&
           gap.tyre[2][4] == 96,
       "until it is there");
    ok(only("{\"car\":2,\"stops\":2,\"pits\":[[2,1,3]],\"rows\":[]}") && gap.stints.empty(),
       "with a stop the host did not see the plan stays where it is");
    const auto twenty = [](const std::string &first, int rest = 0) {
        std::string s = "[" + first;
        for (int i = 1; i < 20; i++)
            s += "," + std::to_string(rest);
        return s + "]";
    };
    ok(only("{\"car\":4,\"stops\":1,\"pits\":[[2,1,3]],\"rows\":[]}") && gap.stops(4) == 0, "another player's car is left alone");
    ok(only("", twenty("2", 1)) && gap.stops(0) == 2 && gap.stops(2) == 1 && gap.stops(19) == 1, "a good one counts them all");
    ok(only("", twenty("1", 0)) && gap.stops(0) == 2 && gap.stops(2) == 1, "and a count never goes back");

    // The first bad value ends it for the session: nothing of that frame, nor of the good ones after it.
    const std::string good = "{\"car\":2,\"stops\":0,\"pits\":[],\"burn\":1000,\"rows\":[[0,95,96,97,98,9850]]}";
    const auto ends_it = [&](const std::string &cars, const std::string &stops) {
        const auto given = [&](RaceScreens &s, const std::string &c, const std::string &list) {
            std::string f = without(second());
            f.insert(f.size() - 1,
                     ",\"laps\":{\"stage\":6,\"second\":" + std::to_string(n) + ",\"stops\":" + list + ",\"cars\":[" + c + "]}");
            return shows(s, f);
        };
        RaceScreens s(guest_build, 1, 4);
        joins(s);
        s.lap(2, 31);
        bool shown = given(s, cars, stops);
        for (unsigned i = 0; i < 3; i++)
            shown = given(s, good, twenty("1", 1)) && shown;
        const auto lines =
            std::ranges::count_if(s.g.r.lines, [](const std::string &l) { return has(l, "no more in this session"); });
        return shown && !s.points && s.stints.empty() && s.stops(0) == 0 && s.stops(2) == 0 && lines == 1;
    };
    for (const std::string &bad :
         {std::string("{\"car\":2,\"stops\":0,\"pits\":[],\"burn\":1000,\"rows\":[[3,95,96,97,101,9400]]}"),
          std::string("{\"car\":2,\"stops\":0,\"pits\":[],\"burn\":1000,\"rows\":[[3,95,96,97,95,-1]]}"),
          std::string("{\"car\":2,\"stops\":0,\"pits\":[],\"burn\":1000,\"rows\":[[3,95,96,97,95]]}"),
          std::string("{\"car\":2,\"stops\":0,\"pits\":[],\"burn\":20000,\"rows\":[[3,95,96,97,95,9400]]}"),
          std::string("{\"car\":2,\"stops\":0,\"pits\":[],\"rows\":[[3,95,96,97,95,9400]]}"),
          std::string("{\"car\":2,\"stops\":0,\"pits\":[[2,1,3]],\"rows\":[]}"),
          std::string("{\"car\":2,\"stops\":2,\"pits\":[[3,1,3],[3,1,3]],\"rows\":[]}"),
          std::string("{\"car\":2,\"stops\":99,\"pits\":[],\"rows\":[]}"),
          std::string("{\"car\":20,\"stops\":1,\"pits\":[[2,1,3]],\"rows\":[]}"), std::string("{\"car\":2}"), std::string("7")})
        ok(ends_it(good + "," + bad, "[]"),
           "a bad value ends the laps for the session, with one line, and the seconds still go in");
    for (const std::string &bad : {std::string("[1,1]"), twenty("121", 1), twenty("-1", 1), twenty("\"1\"", 1), twenty("1.5", 1),
                                   std::string("7"), std::string("null")})
        ok(ends_it(good, bad), "and so does a bad list of stops");

    // Nobody's own race: the same core and the same frames, without the host's race on screen.
    const auto untouched = [](RaceScreens &s) {
        for (unsigned car = 0; car < 20; car++)
            if (s.stops(car))
                return false;
        return !s.points && s.stints.empty();
    };
    RaceScreens own(guest_build, 1, 4);
    own.g.own.commit(1, 900000, 1);
    own.g.r.tick(own.g.own.at());
    for (unsigned i = 0; i < 6; i++)
        shows(own, second());
    ok(untouched(own), "a race of the player's own takes nothing, whatever comes in");
    // A room, but nothing of the host's goes in: this race is still the player's own, on its own clock.
    RaceScreens apart(guest_build, 1, 4);
    apart.g.r.l.puppet(true, 4);
    apart.lap(2, 31);
    apart.lap(3, 31);
    const auto own_second = [](RaceScreens &s, unsigned at) {
        s.g.own.commit(at, 900000, 1);
        for (unsigned car = 0; car < 20; car++)
            s.g.own.put(RECORDS + car * 0x10 + 0xc, s.g.own.get<int32_t>(RECORDS + car * 0x10 + 8));
        s.g.r.tick(s.g.own.at());
    };
    own_second(apart, 1);
    bool runs = true;
    for (unsigned i = 0; i < 6; i++) {
        const std::string sent_now = second();
        runs = apart.g.r.apply(sent_now).ok() && apart.g.r.l.on_sim_step(apart.g.own.at()) && runs;
        own_second(apart, n + 1);
    }
    ok(runs && untouched(apart), "nor does the player's own race that goes on in a room, past the host's second");

    RaceScreens left(guest_build, 1, 4);
    joins(left);
    // The first lap comes in its turn among the older ones, for each of the guest's two cars.
    for (unsigned i = 0; i < 16 && left.points < 2; i++)
        shows(left, second());
    left.g.r.l.puppet(false, 4);
    const unsigned had = left.stops(4);
    host.leaves_box(4, 5);
    for (unsigned i = 0; i < 6; i++) {
        left.g.r.apply(second());
        left.g.r.tick(left.g.own.at());
    }
    ok(left.stops(4) == had, "and nor does one that shows the host's no longer");

    // The game's next race runs in the same sim, and a room begins in it later than the last one was left.
    const unsigned drawn = left.points, begun = unsigned(left.stints.size());
    ok(had == 1 && drawn, "the race that was left had stops and laps");
    for (unsigned car = 0; car < 20; car++)
        left.g.own.put(sim::CARS + car * sim::CAR_STRIDE + laps::STOPS, uint8_t(0));
    for (unsigned at : {1u, 2u, n + 5}) {
        left.g.own.commit(at, 900000, 1);
        left.g.r.l.on_sim_step(left.g.own.at());
        left.g.r.tick(left.g.own.at());
    }
    const auto nothing_new = [&] {
        for (unsigned car = 0; car < 20; car++)
            if (left.stops(car))
                return false;
        return left.points == drawn && left.stints.size() == begun;
    };
    left.g.r.l.puppet(true, 4);
    left.g.r.l.on_engine_tick();
    left.g.r.tick(left.g.own.at());
    ok(nothing_new(), "the next race takes nothing the last one had, when a room begins in it");
    RaceScreens other(host_build, 0, 20);
    other.g.r.control(4);
    bool took_other = true;
    for (unsigned i = 0; i < 4; i++) {
        other.g.own.commit(n + 10 + i, 0, 1, 40000);
        took_other = shows(left, other.g.finished()) && took_other;
    }
    ok(took_other && !left.g.r.l.on_sim_step(left.g.own.at()) && nothing_new(), "nor once it shows the new host's race");
    RaceScreens quali(guest_build, 1, 4);
    quali.g.own.session[car_setup::STAGE] = 5;
    joins(quali);
    for (unsigned i = 0; i < 6; i++)
        shows(quali, second());
    ok(untouched(quali), "nor another session");
    ok(only("{\"car\":3,\"stops\":1,\"pits\":[[2,5,25]],\"rows\":[]}") && gap.stints.empty() && gap.stint(3) == 0,
       "a tyre set the car does not have leaves the plan too");
    ok(only("{\"car\":3,\"stops\":1,\"pits\":[[7000,5,4]],\"rows\":[]}") && gap.stints.empty(),
       "and so does a second that is not one yet");

    RaceScreens old(guest_build, 1, 4);
    joins(old);
    old.lap(2, 31);
    for (unsigned i = 0; i < 6; i++)
        ok(shows(old, without(second())), "a host with an older core shows as before");
    ok(!old.points && old.stints.empty() && old.stops(2) == 0 && old.stops(4) == 0, "and draws and counts nothing");
    const auto ended = [](const RaceScreens &s) {
        return std::ranges::any_of(s.g.r.lines, [](const std::string &l) { return has(l, "no more in this session"); });
    };
    RaceScreens late(guest_build, 1, 4);
    joins(late);
    late.lap(2, 31);
    late.lap(3, 31);
    for (unsigned i = 0; i < 3; i++)
        shows(late, without(second()));
    for (unsigned i = 0; i < 40 && !(late.line(2, 31) && late.line(3, 31)); i++) {
        shows(late, second());
        shows(late, without(second()));
    }
    ok(late.line(2, 31) && late.line(3, 31) && !ended(late) && !ended(old),
       "frames without laps, first or in between, end nothing: the ones that come are drawn");
    old.g.r.l.share_laps(false, 4);
    for (unsigned i = 0; i < 6; i++)
        shows(old, second());
    ok(!old.points && old.stints.empty() && old.stops(2) == 0, "turned off, a guest's game takes none");
    // Stints do not wait for the laps, whose first may come a few seconds later: only with that one is the function called.
    const auto said = [&] {
        return std::ranges::count_if(old.g.r.lines, [](const std::string &l) {
            return has(l, "laps or stops of the player's own cars are not shown: the game's own function");
        });
    };
    old.g.r.p.fns.erase(at(old.g.r.rows, "race.puppet.laps"));
    old.g.r.l.share_laps(true, 4);
    for (unsigned i = 0; i < 16 && !said(); i++)
        shows(old, second());
    ok(said() == 1 && !old.points, "when the game's own function for a lap fails, the log says so");
    const auto begun_then = old.stints.size(), followed_then = old.followed.size();
    host.finish_lap();
    old.lap(2, 32);
    host.leaves_box(2, 12);
    for (unsigned i = 0; i < 6; i++)
        shows(old, second());
    ok(!old.points && old.stints.size() == begun_then && old.followed.size() == followed_then,
       "after the game's own function failed nothing more is tried");
    ok(said() == 1, "and it is said once");

    // As the core starts it. The game's save of a running race takes the plans, the laps' rows and the stop counts.
    RaceScreens kept(guest_build, 1, 4);
    kept.g.r.l.allow_saved_laps(false);
    joins(kept);
    kept.lap(2, 32);
    kept.lap(3, 32);
    const auto plans = kept.plans, view = kept.view;
    const auto rows = kept.rows;
    for (unsigned i = 0; i < 40; i++)
        shows(kept, second());
    ok(kept.line(2, 32) && kept.line(3, 32), "the wear and fuel of every lap are drawn");
    bool counted = false;
    for (unsigned car = 0; car < 20; car++)
        counted = counted || kept.stops(car);
    ok(kept.plans == plans && kept.view == view && kept.rows == rows && !counted && kept.stints.empty() && kept.followed.empty(),
       "and nothing the save would take has changed, with stops in the host's race");

    // The rows of car 2 in the next frame, and whether the frame has laps at all.
    const auto sent_rows = [&](bool *any) -> swofty::json::Array {
        swofty::json::Error bad;
        const auto now = swofty::json::parse(second(), &bad)["laps"];
        const auto *cars = now["cars"].if_array();
        *any = cars != nullptr;
        for (size_t i = 0; cars && i < cars->size(); i++)
            if ((*cars)[i]["car"].as_int() == 2 && (*cars)[i]["rows"].if_array())
                return *(*cars)[i]["rows"].if_array();
        return {};
    };
    bool any = false;
    const size_t newest = (host.finished_laps(2) - 1) * laps::ROW_SIZE;
    float tank_was = 0;
    std::memcpy(&tank_was, &host.rows[2][newest + laps::ROW_FUEL], sizeof tank_was);
    const float dry = -0.02f;
    std::memcpy(&host.rows[2][newest + laps::ROW_FUEL], &dry, sizeof dry);
    const auto ran_dry = sent_rows(&any);
    ok(any && !ran_dry.empty() && (*ran_dry.back().if_array())[5].as_int() == 0, "a car that ran dry is sent with an empty tank");
    std::memcpy(&host.rows[2][newest + laps::ROW_FUEL], &tank_was, sizeof tank_was);

    uint8_t &numbered = host.rows[2][laps::ROW_LAP];
    const uint8_t right = std::exchange(numbered, uint8_t(7));
    for (unsigned i = 0; i + 1 < laps::UNREAD_SECONDS; i++)
        ok(sent_rows(&any).empty() && any, "a car whose laps do not read is left out for the moment");
    numbered = right;
    ok(!sent_rows(&any).empty() && any, "and is there again once they do");
    numbered = 7;
    for (unsigned i = 0; i + 1 < laps::UNREAD_SECONDS; i++)
        ok(sent_rows(&any).empty() && any, "counted from the start");
    sent_rows(&any);
    ok(!any, "until that lasts");
    numbered = right;
    host.g.own.commit(1, 0, 1, 40000);
    host.g.finished();
    host.g.own.commit(n, 0, uint8_t(n), 40000);
    ok(!sent_rows(&any).empty() && any, "which the next race forgets");
    host.g.r.lines.clear();

    uint8_t &broken = host.rows[2][laps::ROW_TYRE];
    const uint8_t whole_tyre = std::exchange(broken, uint8_t(101));
    ok(!has(second(), "\"laps\":"), "a lap of the host's own that does not read as expected ends the sending");
    broken = whole_tyre;
    ok(!has(second(), "\"laps\":") &&
           std::ranges::count_if(
               host.g.r.lines,
               [](const std::string &l) { return has(l, "are not sent for the rest of this session: car 2, its laps"); }) == 1,
       "for the session, with one line");
    host.g.own.commit(1, 0, 1, 40000);
    host.g.finished();
    host.g.own.commit(n, 0, uint8_t(n), 40000);
    ok(has(second(), "\"laps\":"), "and the next race's are sent");

    host.g.r.l.share_laps(false, 9);
    ok(!has(second(), "\"laps\":"), "turned off, a host sends none");
    host.g.r.l.closed(9);
    ok(has(second(), "\"laps\":"), "until the connection that turned it off is gone");
    host.g.own.session[car_setup::STAGE] = 5;
    ok(!has(second(), "\"laps\":"), "and none outside a race");
}

// What a room leaves behind in the game when its connection goes.
static void room_gone()
{
    using namespace f1m;
    using namespace f1m::recording;
    using orders::GAME_DECIDES, orders::PLAYER_DECIDES;
    {
        PuppetRig r;
        SimImage own(r.p, 4);
        std::vector<uint8_t> strategy(0x200, 0), list(4 * 8, 0), ai(4 * 0x200, 0), screen(0x100, 0), save(0x250, 0),
            name(0x50, 0);
        for (auto *v : {&strategy, &list, &ai, &screen, &save, &name})
            r.p.allow(v->data(), v->size());
        auto put = [](std::vector<uint8_t> &v, uintptr_t off, auto x) { std::memcpy(v.data() + off, &x, sizeof x); };
        own.put(orders::STRATEGY, SimImage::address(strategy));
        put(strategy, orders::STRATEGISTS, SimImage::address(list));
        own.session[sim::TEAM_COUNT] = 2;
        put(own.session, sim::TEAMS, int64_t(7));
        put(own.session, sim::TEAMS + sim::TEAM_STRIDE, int64_t(32));
        put(own.session, sim::PLAYER_TEAM_ID, int64_t(7));
        for (unsigned i = 0; i < 4; i++) {
            own.put(sim::CARS + i * sim::CAR_STRIDE + sim::CAR_TEAM, uint8_t(i >> 1));
            put(list, i * 8, SimImage::address(ai) + i * 0x200);
            put(ai, i * 0x200 + orders::AI_CAR, own.at() + sim::CARS + i * sim::CAR_STRIDE);
            ai[i * 0x200 + orders::AI_DECIDES] = GAME_DECIDES;
        }
        auto guests = [&](uint8_t who) {
            return ai[2 * 0x200 + orders::AI_DECIDES] == who && ai[3 * 0x200 + orders::AI_DECIDES] == who;
        };
        const char *map = "{\"teams\": {\"7\": \"player\", \"32\": \"remote\"}}";
        std::string said;
        r.world.show(own.at());
        r.l.set_controllers(map, &said, 4);
        r.l.on_sim_step(own.at());
        expect(guests(PLAYER_DECIDES), "while the room is there the guest's cars are the guest's");
        r.l.closed(3);
        r.l.on_engine_tick();
        expect(guests(PLAYER_DECIDES), "another connection's end changes nothing");
        r.l.closed(4);
        r.l.on_engine_tick();
        expect(guests(GAME_DECIDES), "when the room's connection closes they are the game's at once, with no step between");
        r.l.on_sim_step(own.at());
        expect(guests(GAME_DECIDES), "and stay so");
        r.l.set_controllers(map, &said, 5);
        r.l.on_sim_step(own.at());
        expect(guests(PLAYER_DECIDES), "a launcher that comes back gives its map again");
        r.l.set_controllers(map, &said, 6);
        r.l.closed(5);
        r.l.on_engine_tick();
        expect(guests(PLAYER_DECIDES), "and an old connection's end does not take a new one's");

        std::u16string id = std::u16string(32, u'A') + u'\0';
        r.p.allow(id.data(), id.size() * 2);
        uintptr_t cust = r.world.obj(0x200, r.world.cls("CustomisationManager"), "CustomisationManager_0"),
                  c_handler = r.world.cls("SaveGameHandler"), c_db = r.world.cls("DatabaseManager"),
                  db = r.world.obj(0x450, c_db, "DatabaseManager_0"), cache = r.world.obj(0x500, 0, "cache");
        r.world.allow_all(r.p);
        r.world.put(r.world.race_mode + state::MODE_CUSTOMISATION, cust);
        r.world.put(cust + state::CUSTOMISATION_SAVE_HANDLER, SimImage::address(save));
        put(save, ue::OBJ_CLASS, c_handler);
        put(save, state::SAVE_HANDLER_DB, db);
        r.world.put(db + state::DB_CACHE, cache);
        r.world.put(cache + state::CACHE_PLAYER + state::PLAYER_TEAM, int64_t{7});
        put(save, career::HANDLER_NAME, SimImage::address(name));
        put(name, career::NAME_STRING, reinterpret_cast<uintptr_t>(id.data()));
        put(name, career::NAME_STRING + 8, int32_t(id.size()));
        auto poll = [&] {
            check::pass_time(550);
            r.l.on_engine_tick();
            r.l.on_engine_tick();
            r.l.on_sim_step(own.at());
        };
        poll();
        poll();
        expect(guests(PLAYER_DECIDES), "the career the map was given in keeps it, also when it is loaded again");
        put(name, career::NAME_STRING + 8, int32_t(0));
        poll();
        expect(guests(PLAYER_DECIDES), "a name that does not read says nothing");
        id[0] = u'B';
        put(name, career::NAME_STRING + 8, int32_t(id.size()));
        poll();
        expect(guests(GAME_DECIDES), "another career does not");
        put(save, career::HANDLER_NAME, uintptr_t(0));
        r.l.on_engine_tick();
    }
    {
        PuppetRig r;
        std::vector<uint8_t> view(0x40, 0);
        r.p.allow(view.data(), view.size());
        auto goes = [&] {
            r.l.on_engine_tick();
            return r.l.on_advance_pressed(SimImage::address(view));
        };
        r.l.set_gone_after(80);
        auto gone = [] { check::pass_time(120); };
        r.l.flow_hold("waiting", 4);
        gone();
        expect(!goes(), "Continue is held as long as the launcher is there");
        r.l.closed(4);
        expect(!goes(), "and through its restart");
        r.l.flow_hold("waiting", 5);
        gone();
        expect(!goes(), "one that comes back and asks again keeps it held");
        r.l.flow_hold("waiting", 6);
        r.l.closed(5);
        gone();
        expect(!goes(), "as long as one connection of two that asked is there");
        r.l.closed(6);
        gone();
        expect(goes(), "with none for the whole wait the player's Continue is his again");
        r.l.flow_hold("a plugin");
        r.l.closed(7);
        gone();
        expect(!goes(), "a hold from a plugin in the game has no connection to lose");
        r.l.flow_release();
        expect(goes(), "and is released by it");
    }
    {
        PuppetRig r;
        SimImage old(r.p, 20), next(r.p, 20);
        std::string json;
        r.tick(old.at());
        expect(r.l.frame(&json).ok(), "a frame while the weekend has a sim");
        r.world.show(0);
        expect(r.l.frame(&json).code == Code::refused, "a sim that ticked is not used once its level is gone");
        r.world.put(r.world.race_mode + state::SIM_MODE_SIM, SimImage::address(old.task));
        expect(r.l.frame(&json).code == Code::refused, "nor is what is no sim");
        std::vector<uint8_t> screen(0x100, 0);
        r.p.allow(screen.data(), screen.size());
        uintptr_t was = old.at();
        std::memcpy(screen.data() + sim::HANDLER_SIM, &was, sizeof was);
        unsigned calls = 0;
        r.p.fns[at(r.rows, "race.cmd.set_playback_rate")] = [&](uintptr_t, uintptr_t, uintptr_t) {
            calls++;
            return uintptr_t(0);
        };
        r.l.on_registrar(SimImage::address(screen));
        r.tick(next.at());
        Answer a;
        r.l.command(NO_CAR, "playback_rate", "{\"value\": 2}", a.done());
        r.l.on_engine_tick();
        expect(a.called && !a.status.ok() && !calls, "the command handlers of an earlier session are not called");
        r.world.show(old.at());
        a = {};
        r.l.command(NO_CAR, "playback_rate", "{\"value\": 2}", a.done());
        r.l.on_engine_tick();
        expect(a.status.ok() && calls == 1, "those of the session that runs are");
    }
    {
        PuppetRig r;
        SimImage own(r.p, 20);
        auto sends = [&](unsigned second) {
            r.ev.got.clear();
            own.commit(second, 0, 1);
            r.tick(own.at());
            return r.ev.has(SWOFTY_F1M_EVENT_RACE_TICK, "\"recording\":{");
        };
        expect(!sends(1), "with no room no second is recorded");
        r.control(4);
        expect(sends(2), "with one each is");
        r.l.closed(4);
        expect(!sends(3), "and none once it is gone");
    }
    {
        auto guest_of = [](PuppetRig &r, SimImage &host, SimImage &guest) {
            guest.commit(1, 0, 1);
            host.commit(50, 0, 1);
            r.l.set_gone_after(80);
            r.tick(guest.at());
            r.l.puppet(true, 4);
            r.apply(recorded_frame(host));
            r.l.on_sim_step(guest.at());
        };
        auto gone = [] { check::pass_time(120); };
        {
            PuppetRig r;
            Fake hp;
            SimImage host(hp, 20), guest(r.p, 20);
            guest_of(r, host, guest);
            expect(has(r.feed(), "\"left\":false"), "a guest in the room has not left it");
            r.l.flow_release(4);
            r.l.closed(4);
            r.ev.got.clear();
            expect(has(r.feed(), "\"left\":true") && r.ev.has(SWOFTY_F1M_EVENT_RACE_PUPPET_FEED, "\"left\":true"),
                   "one that lets go of Continue and closes has left at once, and the feed says so");
        }
        {
            PuppetRig r;
            Fake hp;
            SimImage host(hp, 20), guest(r.p, 20);
            guest_of(r, host, guest);
            r.l.flow_release(4);
            r.l.apply("{}", [](const Status &, std::string) {}, 4);
            r.l.closed(4);
            expect(has(r.feed(), "\"left\":false"), "a launcher that only stopped has not, through its restart");
            r.l.puppet(true, 5);
            gone();
            expect(has(r.feed(), "\"left\":false"), "nor one that came back");
            r.l.closed(5);
            gone();
            expect(has(r.feed(), "\"left\":true"), "one that stays away has");
            r.l.puppet(true, 6);
            expect(has(r.feed(), "\"left\":false"), "until it comes back");
        }
        {
            PuppetRig r;
            SimImage own(r.p, 20);
            own.commit(1, 0, 1);
            r.tick(own.at());
            r.l.puppet(true, 4);
            r.l.flow_release(4);
            r.l.closed(4);
            expect(has(r.feed(), "\"left\":false") && r.l.on_sim_step(own.at()),
                   "one whose game shows its own session goes on with it and is told nothing");
        }
    }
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
            check::pass_time(run.env.retry_interval_ms);
            lines = check::read(run.env.saved_dir / "Swofty" / "native.log");
            return has(lines, "row ue.game_engine_tick still unresolved after 0.2 s");
        }),
               "a row that never appears is given up on, and the log says so");
        c.stop();
        expect(!p.hooked(Hook::engine_tick) && !c.status("career.looks").ok(), "its capabilities stay unavailable");
        log().close();
    }
}

// The room's addon, as the launcher names it.
static const std::string ROOM = "swofty.f1m-multiplayer";

static void on_demand()
{
    using namespace f1m;
    {
        Fake p;
        Run run("[\"api\", \"track.guard\"]", &p);
        run.appears_on = 0;
        Core c;
        c.start(run.env);
        expect(p.hooked(Hook::track_guard) && !p.hooked(Hook::engine_tick) && !p.hooked(Hook::race_tick),
               "with the api on, the start puts in the launcher's guards and nothing else");
        expect(c.offered("race.control").ok() && !c.status("race.control").ok(), "race.control is offered and not in use");
        expect(c.admit("race.read", "frame", "hud", 7).ok() && p.hooked(Hook::engine_tick) && p.hooked(Hook::race_tick) &&
                   !p.hooked(Hook::time_scale_push),
               "the first read puts in its hooks and no other's");
        expect(c.admit("race.read", "frame", "other", 8).ok(), "any addon may read");
        expect(c.admit("race.control", "command", "mp", 7).ok() && p.hooked(Hook::time_scale_push) &&
                   p.hooked(Hook::controller_for),
               "the first order puts in race.control's");
        Status s = c.admit("race.control", "command", "other", 8);
        expect(s.code == Code::busy && s.reason == "in use by mp", "a second addon is told who has it");
        expect(c.admit("race.puppet", "begin", "other", 8).ok(), "and may have another");
        expect(c.admit("race.control", "command", "mp", 9).ok(), "the same addon may call over a second connection");
        c.release("race.control", "other");
        expect(c.admit("race.control", "command", "other", 8).code == Code::busy, "nobody gives back what another has");
        c.release("race.control.no_pause", "mp");
        expect(c.admit("race.control", "command", "other", 8).ok(), "a release lets the next one in");
        expect(c.admit("race.control", "gate_arm", "mp", 7).ok() && c.admit("race.control", "frame_limit", "mp", 7).ok(),
               "the start gate and the frame limit are shared");
        expect(c.admit("race.control", "command", "", 8).code == Code::refused, "an order has to name its addon");
        expect(c.admit("career.live", "import", "mp", 7).ok(), "an addon has the career");
        s = c.admit("career.import_file", "import", "other", 8);
        expect(s.code == Code::busy && s.reason == "in use by mp", "nobody else puts one in as a file");
        c.release("career.live", "mp");
        expect(c.admit("career.import_file", "import", "other", 8).ok() &&
                   c.admit("career.live", "import", "mp", 7).code == Code::busy,
               "nor the other way round");
        expect(c.admit("track.ai_base", "x", "mp", 7).code == Code::unavailable,
               "what follows the launcher's files is not taken");
        c.stop();
        const std::string lines = check::read(run.env.saved_dir / "Swofty" / "native.log");
        expect(has(lines, "hook RaceSimManager::Tick: in (at the first call)") && has(lines, "mp has race.control"),
               "the log says when the hooks went in and who has what");
        f1m::log().close();
    }
    {
        Fake p;
        Run run("[\"api\", \"race.control\", \"race.puppet\"]", &p);
        run.appears_on = 0;
        check::write(run.env.native_dir / "arm.json", "{\"schema\": 1, \"exe_sha256\": \"" + run.env.exe_sha256 +
                                                          "\", \"capabilities\": [\"api\", \"race.control\"], \"addons\": "
                                                          "{\"swofty.f1m-multiplayer\": [\"race.control\"]}}");
        check::write(run.env.native_dir / "session.json",
                     "{\"schema\": 1, \"nonce\": \"0123456789abcdef0123456789abcdef\", \"issued\": 1799999995, \"expires\": "
                     "1800003600, \"capabilities\": [\"race.control\"]}");
        Core c;
        c.start(run.env);
        expect(c.grant() && c.admit("race.control", "command", ROOM, 1).ok() && c.admit("race.control", "command", ROOM, 2).ok(),
               "in a room its own addon has race.control");
        Status s = c.admit("race.control", "command", "other", 3);
        expect(s.code == Code::refused && has(s.reason, "room"), "no other addon gets it");
        expect(c.admit("race.read", "frame", "other", 3).ok(), "reading goes on");
        c.stop();
        f1m::log().close();
    }
    {
        Fake p;
        Run run("[\"api\", \"track.guard\"]", &p);
        run.appears_on = 0;
        run.env.api_env = "off";
        Core c;
        c.start(run.env);
        expect(!c.offered("race.read").ok() && !c.admit("race.read", "frame", "hud", 7).ok() && !p.hooked(Hook::engine_tick),
               "SWOFTY_F1M_API=off: only what the launcher armed");
        c.stop();
        f1m::log().close();
    }
}

// arm.json of a build with the room's addon and one that brings a season, and what `caps` a grant has; none without a room.
static void arm_room(const Run &run, const std::string &caps)
{
    const std::string own =
        "\"career.live\", \"career.humans\", \"career.flow\", \"race.read\", \"race.control\", \"race.puppet\"";
    check::write(run.env.native_dir / "arm.json", "{\"schema\": 1, \"exe_sha256\": \"" + run.env.exe_sha256 +
                                                      "\", \"capabilities\": [\"api\", \"career.looks\", \"race.rules\", " + own +
                                                      "], \"backups\": \"" + (run.dir.path / "backups").string() +
                                                      "\", \"addons\": {\"" + ROOM + "\": [" + own + "], \"lists.all\": [" + own +
                                                      "], \"swofty.std.career\": [\"career.looks\", \"race.rules\"]}}");
    if (!caps.empty())
        check::write(run.env.native_dir / "session.json",
                     "{\"schema\": 1, \"nonce\": \"0123456789abcdef0123456789abcdef\", \"issued\": 1799999995, \"expires\": "
                     "1800003600, \"room\": \"F1-ABC123\", \"capabilities\": [" +
                         caps + "]}");
}

static size_t files_in(const std::filesystem::path &dir)
{
    std::error_code ec;
    size_t n = 0;
    for (std::filesystem::recursive_directory_iterator it(dir, ec), end; !ec && it != end; it.increment(ec))
        n += it->is_regular_file();
    return n;
}

// Every call that the 37 addons published on 28 December 2026 bring to the core, themselves or through the page's std lib
// (core/std). The 14 tracks, the seasons 2025 and 2026, the overlay, the driver HUD, the TV director, More Action and Low Graphics
// make none: a track is in the hello, and their std.race is the page's own data.
static void published(f1m::Core &c, const std::string &on)
{
    static const struct {
        std::string who;
        const char *cap;
        std::vector<const char *> methods;
    } CALLS[] = {
        // std/career.js for the seasons 2008 to 2023: when a career starts or loads, and when it is left.
        {"swofty.std.career", "game", {"state"}},
        {"swofty.std.career", "career.looks", {"set", "restore", "status", "probe"}},
        {"swofty.std.career", "race.rules", {"set", "restore", "status", "probe"}},
        // The Multiplayer addon's pages and the launcher's room, in every phase; std/gate.js and std/native.js for it.
        {ROOM, "career.live", {"export", "import", "save_slot", "load_slot"}},
        {ROOM, "career.humans", {"set_human_teams", "human_teams", "audit", "handback"}},
        {ROOM, "career.flow", {"views", "hold", "release", "advance", "advance_to"}},
        {ROOM, "race.read", {"frame", "session_start"}},
        {ROOM,
         "race.control",
         {"set_controllers", "gate_arm", "gate_state", "gate_release", "no_pause_layers", "practice_drivers", "line_up",
          "session_setup", "practice_setups", "setup_answer", "frame_limit", "command", "local_command"}},
        {ROOM,
         "race.puppet",
         {"begin",   "end",    "knowledge", "feedback", "messages",      "host_state",      "hold_start", "restart_camera",
          "weather", "stints", "tyres",     "replays",  "replay",        "replay_stop",     "laps",       "keep_near",
          "feed",    "stand",  "finish",    "apply",    "incident_rows", "apply_incidents", "incidents"}},
    };
    // A row the game's build does not have is no refusal: this fake has not every one.
    for (const auto &[who, cap, methods] : CALLS)
        for (const char *m : methods)
            expect(c.admit(cap, m, who, 1).code != f1m::Code::refused, on + who + " still has " + cap + "." + m);
}

// In a room an addon that is not the room's may read and nothing more, whatever way a call takes.
static void in_a_room()
{
    using namespace f1m;
    // As the launcher grants it: career.flow and the ways to import are in no grant.
    const std::string granted = "\"career.live\", \"career.humans\", \"race.control\", \"race.puppet\"";
    const std::pair<const char *, const char *> orders[] = {
        {"career.import_file", "import"},
        {"career.live", "import"},
        {"career.live", "load_slot"},
        {"career.live", "save_slot"},
        {"career.live", "export"},
        {"career.flow", "hold"},
        {"career.flow", "release"},
        {"career.flow", "advance"},
        {"career.flow", "advance_to"},
        {"career.flow", "close_blockers"},
        {"career.humans", "set_human_teams"},
        {"career.humans", "handback"},
        {"race.control", "command"},
        {"race.control", "frame_limit"},
        {"race.control", "gate_state"},
        {"race.puppet", "begin"},
        {"race.read", "debug_read"},
    };
    const std::pair<const char *, const char *> reads[] = {
        {"game", "state"},        {"race.read", "frame"},  {"race.read", "session_start"},
        {"career.flow", "views"}, {"track.slots", "list"},
    };
    for (const bool guest : {false, true}) {
        const std::string on = guest ? "on the guest: " : "on the host: ";
        Fake p;
        Run run("[\"api\"]", &p);
        run.appears_on = 0;
        arm_room(run, granted);
        Core c;
        c.start(run.env);
        const auto call = [&](const std::string &who, const char *cap, const char *method, const char *args = "{}",
                              uint64_t conn = 3) {
            std::optional<Status> said;
            c.dispatch({1, who, cap, method, args, conn}, [&](const Status &st, const std::string &) { said = st; });
            return said.value_or(Status::good());
        };
        const auto goes = [] { return live().on_advance_pressed(0); };
        expect(c.grant() && c.grant()->room == "F1-ABC123", on + "a room's game");
        if (guest)
            expect(call(ROOM, "race.puppet", "begin", "{}", 1).code != Code::refused, on + "the room shows the host's race");
        expect(goes() && call(ROOM, "career.flow", "hold", "{\"reason\": \"waiting\"}", 1).ok() && !goes(),
               on + "the room holds Continue");
        const size_t saved = files_in(run.env.saved_dir), backups = files_in(run.dir.path / "backups");
        for (const char *who : {"other.addon", "lists.all", "swofty.core", ""})
            for (const auto &[cap, method] : orders) {
                const Status s = call(who, cap, method, "{\"bytes\": \"AAAA\", \"name\": \"x\", \"day\": 9, \"on\": true}");
                expect(s.code == Code::refused && has(s.reason, "not in a room"),
                       on + cap + "." + method + " is refused for \"" + who + "\"" + (s.ok() ? "" : ": " + s.reason));
            }
        expect(!goes(), on + "the room's hold still stands");
        expect(files_in(run.env.saved_dir) == saved && files_in(run.dir.path / "backups") == backups,
               on + "no save and no backup is written");
        for (const auto &row : SWOFTY_F1M_CAP_ROWS)
            expect(has(c.admit(row.name, "of_a_later_version", "other.addon", 3).reason, "not in a room"),
                   on + row.name + ": a method nobody named is refused");
        for (const auto &[cap, method] : reads)
            expect(c.admit(cap, method, "other.addon", 3).code != Code::refused, on + cap + "." + method + " stays open");
        for (const char *cap : {"career.looks", "race.rules"}) {
            expect(c.admit(cap, "set", "swofty.std.career", 3).code != Code::refused,
                   on + cap + " stays with who the build armed");
            expect(c.admit(cap, "set", "other.addon", 3).code == Code::refused, on + cap + " is nobody else's");
        }
        for (const char *m : {"screen", "page_free", "log"}) {
            const char *said = "{\"id\": \"hub\", \"free\": true, \"level\": \"info\", \"source\": \"core\", \"text\": \"x\"}";
            expect(call("other.addon", "", m, said).code == Code::refused, on + m + " is not for an addon to say");
            expect(call("swofty.core", "", m, said).ok(), on + m + " is the page's own");
        }
        expect(call("other.addon", "", "hello").ok() && call("other.addon", "", "listen", "{\"event\": \"race.tick\"}").ok() &&
                   call("other.addon", "", "release", "{\"capability\": \"career.flow\"}").ok() && !goes(),
               on + "an addon may listen, and gives back only what it has");
        for (const auto &[cap, method] : {std::pair{"career.live", "import"},
                                          {"career.live", "load_slot"},
                                          {"career.live", "export"},
                                          {"career.flow", "hold"},
                                          {"career.flow", "advance"},
                                          {"career.flow", "advance_to"},
                                          {"career.flow", "release"},
                                          {"race.control", "command"},
                                          {"race.puppet", "apply"},
                                          {"race.read", "frame"}})
            expect(c.admit(cap, method, ROOM, 1).ok(), on + cap + "." + method + " is the room's own");
        published(c, on);
        expect(call(ROOM, "career.flow", "release", "{}", 1).ok() && goes(), on + "the room lets Continue go");
        c.stop();
        f1m::log().close();
    }
    {
        Fake p;
        Run run("[\"api\"]", &p);
        run.appears_on = 0;
        arm_room(run, "");
        Core c;
        c.start(run.env);
        for (const auto &[cap, method] : {std::pair{"career.import_file", "import"},
                                          {"career.live", "import"},
                                          {"career.live", "load_slot"},
                                          {"career.live", "save_slot"},
                                          {"career.flow", "hold"},
                                          {"career.flow", "advance"},
                                          {"career.flow", "advance_to"},
                                          {"career.flow", "release"},
                                          {"race.control", "command"},
                                          {"race.puppet", "begin"},
                                          {"race.read", "frame"},
                                          {"game", "state"}})
            expect(c.admit(cap, method, "other.addon", 3).ok(), std::string("without a room: ") + cap + "." + method);
        c.stop();
        f1m::log().close();
    }
    {
        Fake p;
        Run run("[\"api\"]", &p);
        run.appears_on = 0;
        arm_room(run, "");
        Core c;
        c.start(run.env);
        expect(c.admit("career.flow", "release", "two", 8).ok() && c.admit("career.flow", "hold", "one", 7).ok(),
               "a release with no hold there takes nothing");
        for (const char *m : {"release", "hold", "advance", "advance_to"})
            expect(c.admit("career.flow", m, "two", 8).code == Code::busy, std::string("another addon can't ") + m + " over it");
        expect(c.admit("career.flow", "views", "two", 8).ok() && c.admit("career.flow", "release", "one", 7).ok(),
               "it may read, and who holds Continue lets it go");
        c.stop();
        f1m::log().close();
    }
}

// The test's sections in their order. None builds on another, so a run may leave some out.
static std::vector<std::function<void()>> sections()
{
    std::vector<std::function<void()>> all;
    const auto add = [&](std::function<void()> section) { all.push_back(std::move(section)); };
    for (void (*section)() :
         {row_retry, on_demand, in_a_room, database, resolver, hooks, ers_limit, release_card_call, controllers, stage_gate,
          setup_args, time_scale, time_scale_clears, race, practice_drivers, starting_grid, line_up, race_fields, recording_wire})
        add(section);
    for (const Layout &layout : {STEAM, EPIC}) {
        const auto on_layout = [&](std::function<void()> section) {
            add([layout, section = std::move(section)] {
                game = layout;
                section();
                game = STEAM;
            });
        };
        on_layout([layout] { std::printf("the live race on a sim laid out as %s has it\n", layout.build); });
        on_layout(puppet_apply);
        on_layout(puppet_pace);
        on_layout(puppet_stand);
        on_layout(puppet_screen_open_before);
        on_layout(puppet_pit_state);
        on_layout(puppet_near);
        on_layout(puppet_near_call);
        on_layout(race_standing);
        on_layout([layout] { race_standing_before_start(layout); });
        on_layout(race_replays);
        on_layout(race_messages_after_jump);
        on_layout(real_practice);
        on_layout(puppet_guards);
        on_layout(puppet_finish);
        on_layout(own_session_orders);
        on_layout(room_gone);
        on_layout([layout] { race_messages(layout); });
        on_layout([layout] { race_state(layout); });
        on_layout([layout] { race_start_hold(layout); });
        on_layout([layout] { race_joined_late(layout); });
        on_layout([layout] { race_restart(layout); });
        on_layout([layout] { race_start_hold_renewed(layout); });
        on_layout([layout] { race_start_hold_swap(layout); });
        on_layout([layout] { race_stand_before_shown(layout); });
        on_layout([layout] { race_weather(layout); });
        on_layout([layout] { tyre_history(layout); });
        on_layout([layout] { session_start(layout); });
        on_layout(puppet_stand_ends);
    }
    add(race_events_off);
    for (const Layout &host : {STEAM, EPIC})
        for (const Layout &guest : {STEAM, EPIC})
            for (void (*section)(const Layout &, const Layout &) :
                 {whole_session, practice_knowledge, driver_feedback, race_events, race_laps, stint_history})
                add([=] { section(host, guest); });
    for (void (*section)() : {battery_log,    career,      career_file,  autosave_copy, career_backups,  autosave_hold,
                              reflection,     game_state,  radio,        guest_orders,  car_setups,      drivers,
                              race_incidents, flow,        blockers,     ai_base,       track_guard,     heap_guard,
                              sql_guard,      track_entry, string_guard, advance_lock,  season_rollover, board_objectives,
                              track_fallback, humans,      humans_list,  humans_day,    humans_handback, base64_round_trip,
                              render_data})
        add(section);
    return all;
}

// With no argument every section runs. "2/4" runs the second of four parts, which together run each section once.
int main(int argc, char **argv)
{
    unsigned part = 1, parts = 1;
    char more;
    if (argc > 2 || (argc == 2 && (std::sscanf(argv[1], "%u/%u%c", &part, &parts, &more) != 2 || part < 1 || part > parts))) {
        std::fprintf(stderr, "usage: %s [part/parts]\n", argv[0]);
        return 2;
    }
    f1m::set_clock(check::test_time);
    const auto all = sections();
    for (size_t i = part - 1; i < all.size(); i += parts)
        all[i]();
    return check::done("f1m live");
}
