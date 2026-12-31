// Host unit test of the `ue` table (native/f1m/core/ue_table.cpp) over a fake game (ue_world.hpp), called as a plugin
// calls it: through the C++ headers of packages/sdk/include/swofty_f1m.
#include <string>
#include <thread>
#include <vector>

#include "clock.hpp"
#include "mixin.hpp"
#include "ue_table.hpp"

#include "ue_world.hpp"

namespace sf = swofty::f1m;
using check::expect;
using check::has;
using sf::Code;

namespace {

constexpr const char *ONE = "000-a.one-0.dll", *TWO = "001-b.two-0.dll", *SET_LAP = "/Script/Race.RaceThing:SetLap";
int loads = 0;

bool load()
{
    loads++;
    return true;
}
void unload() { loads--; }

std::string text(const sf::Result<swofty::json::Value> &r)
{
    return r ? swofty::json::dump(*r) : "(" + std::string(r.status.reason) + ")";
}

void run_lap(World &w, int32_t lap)
{
    alignas(16) uint8_t params[32] = {};
    std::memcpy(params, &lap, sizeof lap);
    w.process(w.race, w.set_lap, reinterpret_cast<uintptr_t>(params));
}

} // namespace

SWOFTY_F1M_PLUGIN(load, unload);

static void wrappers()
{
    expect(loads == 1 && std::string(sf::addon()) == "a.one", "the entry macro runs load and keeps the host");
    expect(sf::settings::toggle("on").value_or(false) && sf::settings::number("n").value_or(0) == 3 &&
               sf::settings::text("t").value_or("") == "x",
           "the options read by their type");
    const auto missing = sf::settings::toggle("n");
    expect(!missing && missing.status.code == Code::refused, "an option of another type is refused");
    const std::string big(9000, 'x');
    expect(sf::storage::write("a/b.txt", big) && sf::storage::append("a/b.txt", "y") &&
               sf::storage::read("a/b.txt").value_or("") == big + "y",
           "storage writes, appends and reads a file larger than the first try");
    const auto list = sf::storage::list("a");
    expect(list && *list == std::vector<std::string>{"b.txt"}, "storage lists a folder");
    expect(sf::storage::remove("a/b.txt") && !sf::storage::read("a/b.txt"), "storage removes");
    expect(sf::tracks::all().empty() && !sf::tracks::by_key("a.b/q"), "no added tracks");
    expect(!sf::state() || sf::state()->is_object(), "the state is JSON");
    sf::log("hello");
}

static void reading(World &w)
{
    const auto found = sf::ue::find("RaceThing");
    expect(found && *found, "find gives the object, not the class's default");
    if (!found)
        return;
    const sf::ue::Object race = *found;
    expect(race.handle() < (1ull << 53), "a handle fits a JSON number");
    expect(sf::ue::find("RaceThing", "Race").value_or({}) == race, "the same object by its name is the same handle");
    expect(sf::ue::find("RaceThing", "Default__RaceThing").value_or(race).handle() != race.handle(),
           "the default object only by its name");
    expect(!sf::ue::find("Nothing"), "a class with no object is no object");
    const auto all = sf::ue::all("Object");
    expect(all && all->size() == 2, "all takes those of a class that derives from it");
    expect(race.path().value_or("") == "/Game/Maps.Level:Race", "path has the package, the asset and what is in it");

    expect(text(race.get("Lap")) == "7" && race.get<int>("Lap").value_or(0) == 7, "an int");
    expect(race.get<double>("Speed").value_or(0) == 1.5 && race.get<int>("Fuel").value_or(0) == 65000, "a float, a uint16");
    expect(!race.get<bool>("Whole").value_or(true) && !race.get<bool>("BitA").value_or(true) &&
               race.get<bool>("BitB").value_or(false),
           "bools, two of them bits of one byte");
    expect(race.get<int>("Mode").value_or(0) == 4 && race.get<std::string>("Tag").value_or("") == "Monza_2",
           "an enum and a name");
    expect(race.get<sf::ue::Object>("Next").value_or({}) == race, "an object is its handle");
    expect(text(race.get("Where")) == "{\"X\":2.5,\"Y\":0.0}" || text(race.get("Where")) == "{\"X\":2.5,\"Y\":0}", "a struct");
    expect(race.get<double>("Where.X").value_or(0) == 2.5, "a member of a struct");
    expect(text(race.get("Grid")) == "[0,22,0]" && race.get<int>("Grid[1]").value_or(0) == 22, "a property of several values");
    expect(text(race.get("Laps")) == "[90,91]" && race.get<int>("Laps[1]").value_or(0) == 91, "an array and one of it");
    expect(text(race.get("Label")) == "{\"type\":\"TextProperty\"}", "a type without a reader is its name");
    for (const char *bad : {"", "Nope", "Lap.X", "Lap[1]", "Laps[2]", "Laps[x]", "Laps[", "Where.", "Next.Lap", "Grid[3]"})
        expect(!race.get(bad), std::string("no value at \"") + bad + "\"");
    expect(race.get("Broken").status.code == Code::failed, "a bool whose masks make no sense is not read");
    const uintptr_t laps = w.get<uintptr_t>(w.race + 0x158);
    w.set<uintptr_t>(w.race + 0x158, 0x10);
    expect(text(race.get("Laps")) == "[null,null]", "an array with a bad pointer reads as nulls");
    w.set<int32_t>(w.race + 0x160, 5);
    expect(!race.get("Laps"), "one that has more than it has room for does not read");
    w.set<int32_t>(w.race + 0x160, 2);
    w.set<uintptr_t>(w.race + 0x158, laps);
    const auto p = race.property("Laps");
    expect(p && p->at == reinterpret_cast<void *>(w.race + 0x158) && p->size == 16 && p->type == "ArrayProperty", "property");

    char small[4];
    size_t len = 0;
    const auto s = sf::host->ue->get(race.handle(), "Where", small, sizeof small, &len);
    expect(s.code == SWOFTY_F1M_REFUSED && len > sizeof small && !small[0], "a small buffer is told the size");
}

static void writing(World &w)
{
    const sf::ue::Object race = sf::ue::find("RaceThing").value_or({});
    expect(race.set("Lap", 12) && w.get<int32_t>(w.race + 0x100) == 12, "set an int");
    expect(!race.set("Fuel", 70000) && !race.set("Fuel", -1) && !race.set("Lap", 1.5) && !race.set("Lap", "x") &&
               w.get<int32_t>(w.race + 0x100) == 12,
           "a value that does not fit is refused");
    expect(race.set("BitA", true) && w.get<uint8_t>(w.race + 0x111) == (2 | 4 | 0x80) && race.set("BitB", false) &&
               w.get<uint8_t>(w.race + 0x111) == (2 | 0x80),
           "a bool writes its own bit");
    expect(race.set("Mode", "Slow") && w.get<uint8_t>(w.race + 0x112) == 1 && race.set("Mode", 4) && !race.set("Mode", 3) &&
               !race.set("Mode", "Other") && w.get<uint8_t>(w.race + 0x112) == 4,
           "an enum takes the values it has");
    expect(race.set("Tag", "Race_4") && w.get<uint32_t>(w.race + 0x118) == w.name("Race") &&
               w.get<uint32_t>(w.race + 0x11c) == 5 && !race.set("Tag", "NeverSeen"),
           "a name the game has, and no other");
    expect(race.set("Title", "Grand Prix") && w.string(w.race + 0x120) == "Grand Prix" && w.heap.size() == 1 &&
               race.set("Title", "P1") && w.heap.size() == 1 && race.get<std::string>("Title").value_or("") == "P1",
           "a text goes on the game's heap, and the one before goes back");
    expect(race.set("Next", nullptr) && !w.get<uintptr_t>(w.race + 0x130) && race.set("Next", race) &&
               w.get<uintptr_t>(w.race + 0x130) == w.race,
           "an object, or none");
    const sf::ue::Object level = sf::ue::find("Object", "Level").value_or({});
    expect(level && !race.set("Next", level), "an object of another class is refused");
    expect(race.set("Where.Y", 3) && w.get<double>(w.race + 0x140) == 3 && race.set("Grid[2]", 9) &&
               w.get<int32_t>(w.race + 0x150) == 9 && race.set("Laps[0]", 80),
           "a member and an element");
    expect(!race.set("Where", swofty::json::Object()) && !race.set("Laps", swofty::json::Array()) && !race.set("Label", "x"),
           "a whole struct, a whole array and a type without a writer are refused");
}

static void calling(World &w)
{
    const sf::ue::Object race = sf::ue::find("RaceThing").value_or({});
    w.set<int32_t>(w.race + 0x100, 5);
    const size_t before = w.heap.size();
    const auto r = race.call("SetLap", swofty::json::Object{{"NewLap", 9}, {"Note", "box box"}});
    expect(r && (*r)["ReturnValue"].as_int() == 5 && (*r)["Doubled"].as_int() == 18 && w.get<int32_t>(w.race + 0x100) == 9,
           "call passes the parameters and brings back the results");
    expect(w.note == "box box" && w.heap.size() == before, "a text goes in, and its memory back to the game");
    const int ran = w.ran;
    expect(!race.call("SetLap", swofty::json::Object{{"Lap", 9}}) &&
               !race.call("SetLap", swofty::json::Object{{"NewLap", "x"}}) && !race.call("Nope") && w.ran == ran,
           "a wrong parameter or function never reaches the game");
    expect(race.call("Tick") && w.ran == ran + 1, "a function without parameters");
    expect(race.call("Odd").status.code == Code::failed && w.ran == ran + 1,
           "one whose block is not what its properties say is not called");
    w.faults = true;
    expect(race.call("Tick").status.code == Code::failed, "a fault in the game is a failed call");
    w.faults = false;
}

static void hooking(World &w)
{
    std::string order;
    std::vector<std::string> seen;
    bool block = false;
    expect(!sf::ue::before("RaceThing:SetLap", [](sf::ue::Object, const swofty::json::Value &) {}) &&
               !sf::ue::before("/Script/Race.RaceThing:Nope", [](sf::ue::Object, const swofty::json::Value &) {}),
           "a hook needs the function's whole path");
    w.attach_fails = "no room";
    expect(has(sf::ue::before(SET_LAP, [](sf::ue::Object, const swofty::json::Value &) {}).status.reason, "no room"),
           "a hook that can't go in says why");
    w.attach_fails.clear();
    auto low = sf::ue::before(SET_LAP, [&](sf::ue::Object self, const swofty::json::Value &args) {
        order += "a";
        seen.push_back(swofty::json::dump(args));
        // The function again, from its own hook: this handler is not called for it.
        if (args["NewLap"].as_int() == 40)
            (void)self.call("SetLap", swofty::json::Object{{"NewLap", 41}});
        return !block;
    });
    auto after = sf::ue::after(SET_LAP, [&](sf::ue::Object, const swofty::json::Value &args) {
        order += "z";
        seen.push_back(swofty::json::dump(args));
    });
    Started::as(TWO);
    auto high = sf::ue::before(SET_LAP, [&](sf::ue::Object, const swofty::json::Value &) { order += "b"; }, 10);
    auto same = sf::ue::before(SET_LAP, [&](sf::ue::Object, const swofty::json::Value &) { order += "c"; });
    expect(low && after && high && same, "hooks go in");
    run_lap(w, 20);
    expect(order == "bacz", "by priority, then load order, then the game's and those after it");
    expect(seen.size() == 2 && !has(seen[0], "ReturnValue") && has(seen[0], "\"NewLap\":20") && has(seen[1], "\"Doubled\":40"),
           "before has what goes in, after what came out too");
    order.clear();
    block = true;
    const int ran = w.ran;
    run_lap(w, 21);
    expect(order == "ba" && w.ran == ran && w.get<int32_t>(w.race + 0x100) == 20,
           "a hook that returns false keeps the function, and the hooks after it, from running");
    block = false;
    order.clear();
    run_lap(w, 40);
    expect(order == "babczcz", "a hook that reaches the function again is not called for it");
    Started::as(ONE);
    expect(!sf::ue::hooks::drop(high->id()), "an addon can't take out another's hook");
    low->reset();
    order.clear();
    run_lap(w, 22);
    expect(order == "bcz", "a token that is reset takes its hook out");

    auto bad = sf::ue::before(SET_LAP, [&](sf::ue::Object, const swofty::json::Value &) {
        order += "!";
        throw 1;
    });
    order.clear();
    run_lap(w, 23);
    run_lap(w, 24);
    expect(bad && order == "b!czbcz" && w.get<int32_t>(w.race + 0x100) == 24, "one that faults is out, and the game goes on");

    f1m::ue_drop(f1m::plugins().named(TWO));
    order.clear();
    run_lap(w, 25);
    expect(order == "z", "an unload takes out the plugin's hooks and no other's");
    order.clear();
    std::thread([&] { run_lap(w, 26); }).join();
    expect(order.empty() && w.get<int32_t>(w.race + 0x100) == 26, "a call on another thread runs no hook");
}

static void gone(World &w)
{
    using namespace f1m;
    const sf::ue::Object race = sf::ue::find("RaceThing").value_or({});
    w.set<int32_t>(w.item(w.race) + ue::ITEM_SERIAL, 900);
    expect(bool(race.get<int>("Lap")), "a handle stays good once the engine gives the object a serial number");
    const sf::ue::Object numbered = sf::ue::find("RaceThing").value_or({});
    w.set<int32_t>(w.item(w.race) + ue::ITEM_SERIAL, 901);
    expect(!race.get("Lap") && !numbered.get("Lap"), "another object in its place is not it");
    const sf::ue::Object now = sf::ue::find("RaceThing").value_or({});
    expect(now && now.get("Lap"), "which has a handle of its own");
    w.set<uint32_t>(w.item(w.race) + ue::ITEM_FLAGS, ue::ITEM_GARBAGE);
    expect(!now.get("Lap") && !sf::ue::find("RaceThing"), "an object on its way out is refused");
    w.set<uint32_t>(w.item(w.race) + ue::ITEM_FLAGS, 0);
    expect(!sf::ue::Object(12345).get("Lap") && !sf::ue::Object(~0ull).get("Lap") && !sf::ue::Object().get("Lap"),
           "a made up handle is refused");
}

// A plugin of an addon that is not the room's, in a room: every table reads and none changes the game.
static void in_a_room()
{
    World w;
    Started s(w);
    s.room = true;
    s.start();
    Started::as(ONE);
    f1m::live().on_engine_tick(0);
    const auto no = [](const SwoftyF1mStatus &st) { return st.code == SWOFTY_F1M_REFUSED && has(st.reason, "not in a room"); };
    const auto *ue = f1m::ue_table();
    SwoftyF1mObject obj = 0;
    char text[256];
    size_t len = 0;
    expect(ue->find("RaceThing", nullptr, &obj).code == SWOFTY_F1M_OK &&
               ue->get(obj, "Lap", text, sizeof text, &len).code == SWOFTY_F1M_OK,
           "in a room a plugin finds and reads");
    uint32_t token = 0;
    void *at = nullptr;
    expect(no(ue->set(obj, "Lap", "1")), "in a room it sets nothing");
    expect(no(ue->call(obj, "Anything", "{}", text, sizeof text, &len)), "it calls nothing");
    expect(no(ue->hook(
               "/Script/A.B:C", [](SwoftyF1mObject, const char *, void *) { return 0; }, nullptr, nullptr, 0, &token)) &&
               !token,
           "it hooks nothing");
    expect(no(ue->property(obj, "Lap", &at, nullptr, nullptr, 0)) && !at, "it gets no place to write to");
    void *orig = nullptr;
    expect(no(f1m::mixin_table()->wrap("career.flow.advance_days", reinterpret_cast<void *>(&in_a_room), 0, &orig, &token)),
           "it wraps none of the game's functions");
    const SwoftyF1mCareer *career = SwoftyF1mCoreCareer();
    expect(no(career->flow_hold("x")) && no(career->flow_release()) && no(career->flow_advance(nullptr, nullptr)) &&
               no(career->flow_advance_to(9, nullptr, nullptr)),
           "the days are the room's");
    expect(no(career->import_live("x", 1, SWOFTY_F1M_IMPORT_LIVE, nullptr, nullptr)) &&
               no(career->import_live("x", 1, SWOFTY_F1M_IMPORT_RELOAD, nullptr, nullptr)) &&
               no(career->load_slot("x", nullptr, nullptr)) && no(career->save_slot("x", nullptr, nullptr)) &&
               no(career->export_live(nullptr, nullptr)),
           "and so is the career");
    expect(no(SwoftyF1mCoreRace()->puppet_begin()), "and the race");
    const SwoftyF1mBridge *bridge = SwoftyF1mCoreBridge();
    expect(no(bridge->emit("race.tick", "{}")) && no(bridge->emit("career.advanced", "{}")) &&
               !no(bridge->emit("a.one.told", "{}")),
           "it sends events in its own name only");
    expect(!*SwoftyF1mCoreGame()->session_nonce(), "and it does not get the nonce the launcher serves with");
}

int main()
{
    f1m::set_clock(check::test_time);
    {
        World w;
        Started s(w);
        s.start();
        const auto *ue = f1m::ue_table();
        SwoftyF1mObject obj = 1;
        expect(ue->find("RaceThing", nullptr, &obj).code == SWOFTY_F1M_REFUSED && !obj, "a call from no plugin is refused");
        Started::as(ONE);
        expect(swofty_f1m_plugin_load(f1m::host_for(ONE)) == 0, "the plugin stays");
        expect(sf::ue::find("RaceThing").status.code == Code::busy, "before the game's first tick there is no game thread");
        f1m::live().on_engine_tick(0);
        wrappers();
        reading(w);
        writing(w);
        calling(w);
        hooking(w);
        Code other = Code::ok;
        std::thread([&] { other = sf::ue::find("RaceThing").status.code; }).join();
        expect(other == Code::busy, "another thread is told to come back on the game's");
        gone(w);
        swofty_f1m_plugin_unload();
        expect(loads == 0, "the entry macro runs unload");
    }
    in_a_room();
    return check::done("f1m ue table");
}
