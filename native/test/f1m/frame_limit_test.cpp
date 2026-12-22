// Host unit test of race.control frame_limit (native/f1m/core/frame_limit.cpp) over a fake game: a name pool, an object
// array, the engine's console functions by reflection and the variable they read and set; and of the log's load line
// (native/f1m/core/load.hpp).
#include <cstdlib>
#include <cstring>
#include <deque>
#include <map>
#include <string>
#include <vector>

#include "frame_limit.hpp"
#include "load.hpp"
#include "ue.hpp"

#include "check.hpp"

using check::expect;
using check::has;
using namespace f1m;

namespace {

constexpr uintptr_t PROCESS_EVENT = 0x1000, WORLD = 0x2000;

struct Game final : Platform {
    std::deque<std::vector<uint8_t>> blobs;
    std::map<std::string, uint32_t> names;
    uintptr_t pool = 0, block = 0, arr = 0, chunk = 0, field = 0, library = 0, execute = 0, value_of = 0;
    uint32_t cursor = 0;
    int32_t objects = 0;

    float limit = 0;
    bool takes = true;
    int sets = 0;
    uintptr_t last_world = 0;
    std::string last;

    bool read(uintptr_t at, void *out, size_t n) override
    {
        for (const auto &b : blobs) {
            auto lo = reinterpret_cast<uintptr_t>(b.data());
            if (at >= lo && at - lo <= b.size() && b.size() - (at - lo) >= n) {
                std::memcpy(out, reinterpret_cast<const void *>(at), n);
                return true;
            }
        }
        return false;
    }
    bool write(uintptr_t, const void *, size_t) override { return false; }
    bool call(uintptr_t fn, uintptr_t object, uintptr_t function, uintptr_t params, uintptr_t *) override
    {
        if (fn != PROCESS_EVENT || object != library)
            return false;
        if (function == value_of) {
            if (string(params) != "t.MaxFPS")
                return false;
            set<float>(params + 16, limit);
            return true;
        }
        if (function != execute)
            return false;
        last_world = get<uintptr_t>(params);
        last = string(params + 8);
        sets++;
        if (takes && last.rfind("t.MaxFPS ", 0) == 0)
            limit = std::strtof(last.c_str() + 9, nullptr);
        return true;
    }
    bool call4(uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t *) override { return false; }
    bool call_float(uintptr_t, uintptr_t, float, uintptr_t *) override { return false; }
    bool call_float3(uintptr_t, uintptr_t, uintptr_t, float, uintptr_t, uintptr_t *) override { return false; }
    bool call6(uintptr_t, const std::array<uintptr_t, 6> &, uintptr_t *) override { return false; }
    bool try_lock(uintptr_t) override { return true; }
    void unlock(uintptr_t) override {}
    uint32_t thread_id() override { return 0; }
    std::string hook(Hook, uintptr_t, uintptr_t, bool) override { return {}; }

    template <class T> void set(uintptr_t at, T v) { std::memcpy(reinterpret_cast<void *>(at), &v, sizeof v); }
    template <class T> T get(uintptr_t at) const
    {
        T v;
        std::memcpy(&v, reinterpret_cast<const void *>(at), sizeof v);
        return v;
    }
    std::string string(uintptr_t at) const
    {
        auto data = get<uintptr_t>(at);
        auto num = get<int32_t>(at + 8);
        std::string s;
        for (int32_t i = 0; i + 1 < num; i++)
            s.push_back(static_cast<char>(get<char16_t>(data + static_cast<uintptr_t>(i) * 2)));
        return num > 0 && get<char16_t>(data + static_cast<uintptr_t>(num - 1) * 2) == 0 ? s : std::string("(no end)");
    }
    uintptr_t alloc(size_t n)
    {
        blobs.emplace_back(n, 0);
        return reinterpret_cast<uintptr_t>(blobs.back().data());
    }
    uint32_t name(const std::string &text)
    {
        auto it = names.find(text);
        if (it != names.end())
            return it->second;
        uint32_t off = cursor;
        set<uint16_t>(block + off, static_cast<uint16_t>(text.size() << 6));
        std::memcpy(reinterpret_cast<void *>(block + off + 2), text.data(), text.size());
        cursor += static_cast<uint32_t>((2 + text.size() + 1) & ~size_t(1));
        return names[text] = off / 2;
    }
    uintptr_t object(uintptr_t cls, const std::string &nm, uintptr_t outer = 0)
    {
        uintptr_t o = alloc(0x200);
        set<uintptr_t>(o + ue::OBJ_CLASS, cls);
        set<uint32_t>(o + ue::OBJ_NAME, name(nm));
        set<uintptr_t>(o + ue::OBJ_OUTER, outer);
        set<int32_t>(o + ue::OBJ_INDEX, objects);
        set<uintptr_t>(chunk + static_cast<uintptr_t>(objects) * ue::ITEM_SIZE, o);
        set<int32_t>(arr + ue::ARRAY_COUNT, ++objects);
        return o;
    }
    void prop(uintptr_t owner, const std::string &nm, uint32_t offset, uint32_t size)
    {
        uintptr_t f = alloc(0xa0);
        set<uintptr_t>(f + ue::FIELD_CLASS, field);
        set<uint32_t>(f + ue::FIELD_NAME, name(nm));
        set<uint32_t>(f + ue::PROP_ELEMENT_SIZE, size);
        set<uint32_t>(f + ue::PROP_OFFSET, offset);
        set<uintptr_t>(f + ue::FIELD_NEXT, get<uintptr_t>(owner + ue::STRUCT_CHILD_PROPS));
        set<uintptr_t>(owner + ue::STRUCT_CHILD_PROPS, f);
    }

    explicit Game(bool console = true)
    {
        pool = alloc(0x100);
        block = alloc(0x4000);
        arr = alloc(0x40);
        chunk = alloc(ue::ITEM_SIZE * 64);
        uintptr_t chunks = alloc(8);
        set<uintptr_t>(pool + ue::POOL_BLOCKS, block);
        set<uintptr_t>(chunks, chunk);
        set<uintptr_t>(arr + ue::ARRAY_OBJECTS, chunks);
        name("None");
        field = alloc(0x20);
        set<uint32_t>(field, name("StrProperty"));
        uintptr_t cls_class = object(0, "Class"), cls_function = object(cls_class, "Function"),
                  cls_library = object(cls_class, "KismetSystemLibrary");
        library = object(cls_library, "Default__KismetSystemLibrary");
        if (!console)
            return;
        execute = object(cls_function, "ExecuteConsoleCommand", cls_library);
        prop(execute, "WorldContextObject", 0, 8);
        prop(execute, "Command", 8, 16);
        prop(execute, "SpecificPlayer", 24, 8);
        set<uint32_t>(execute + ue::STRUCT_PROPS_SIZE, 32);
        value_of = object(cls_function, "GetConsoleVariableFloatValue", cls_library);
        prop(value_of, "VariableName", 0, 16);
        prop(value_of, "ReturnValue", 16, 4);
        set<uint32_t>(value_of + ue::STRUCT_PROPS_SIZE, 24);
    }
};

struct Run {
    Game g;
    FrameLimit f;
    std::string log;
    int lines = 0;

    explicit Run(float limit, bool console = true) : g(console) { g.limit = limit; }
    void tick(int64_t now, uintptr_t world = WORLD)
    {
        f.tick(g, Reflection(g, g.arr, g.pool), PROCESS_EVENT, world, now, [this](const std::string &line) {
            log = line;
            lines++;
        });
    }
};

void sets_and_puts_back()
{
    Run r(0);
    r.tick(1000);
    expect(!r.f.due(1000) && r.g.sets == 0 && r.lines == 0, "nothing is touched before anybody asks");
    r.f.ask(3, 1000);
    expect(r.f.due(1000), "a request is due");
    r.tick(1000, 0);
    expect(r.g.sets == 0 && r.f.due(1000), "without a world it waits");
    r.tick(1016);
    expect(r.g.limit == 60 && r.g.last == "t.MaxFPS 60" && r.g.last_world == WORLD && r.f.set() &&
               has(r.log, "60 while the room waits, no limit before"),
           "a request sets 60 through the console, and says what was there");
    r.f.ask(3, 6000);
    r.tick(6000);
    r.tick(6016);
    expect(r.g.sets == 1 && r.lines == 1 && !r.f.due(6016), "a renewed one sets and says nothing more");
    r.f.drop();
    r.tick(7000);
    expect(r.g.limit == 0 && r.g.last == "t.MaxFPS 0" && !r.f.set() && has(r.log, "back to no limit") && !r.f.due(7000),
           "the end of the wait puts back no limit");
    r.f.ask(3, 8000);
    r.tick(8000);
    r.f.drop();
    r.tick(8100);
    expect(r.g.limit == 0 && r.g.sets == 4, "the next wait does the same again");
}

void ends_by_itself()
{
    Run r(143.88f);
    r.f.ask(3, 1000);
    r.tick(1000);
    expect(r.g.limit == 60, "a limit above 60 comes down");
    r.tick(1000 + FrameLimit::LEASE_MS - 1);
    expect(r.g.limit == 60, "it stays for the lease");
    r.tick(1000 + FrameLimit::LEASE_MS);
    expect(r.g.limit == 143.88f, "a request nobody renews ends, and the player's own limit is back to the digit");
    r.f.ask(3, 20000);
    r.tick(20000);
    r.f.closed(4);
    r.tick(20016);
    expect(r.g.limit == 60, "another connection that closes changes nothing");
    r.f.closed(3);
    r.tick(20032);
    expect(r.g.limit == 143.88f, "the asker's connection closing ends it");
}

void leaves_theirs()
{
    Run r(30);
    r.f.ask(3, 1000);
    r.tick(1000);
    r.f.drop();
    r.tick(2000);
    expect(r.g.sets == 0 && r.g.limit == 30 && r.lines == 1 && has(r.log, "own is 30"), "a lower limit is left as it is");

    Run changed(0);
    changed.f.ask(3, 1000);
    changed.tick(1000);
    changed.g.limit = 90;
    changed.f.drop();
    changed.tick(2000);
    expect(changed.g.limit == 90 && changed.g.sets == 1 && has(changed.log, "something else set 90"),
           "one that was changed meanwhile stays");
}

void refuses_quietly()
{
    Run r(0, false);
    r.f.ask(3, 1000);
    r.tick(1000);
    r.f.ask(3, 2000);
    r.tick(2000);
    expect(r.lines == 1 && has(r.log, "console functions are not"), "a game without the console functions is said once a wait");
    r.f.drop();
    r.tick(3000);
    expect(r.lines == 1 && !r.f.due(3000), "and there is nothing to put back");

    Run deaf(0);
    deaf.g.takes = false;
    deaf.f.ask(3, 1000);
    deaf.tick(1000);
    deaf.tick(1016);
    expect(deaf.g.sets == 1 && deaf.lines == 1 && !deaf.f.set() && has(deaf.log, "did not take the frame limit"),
           "a game that does not take the limit is not asked again on the next tick");
    deaf.tick(1250);
    expect(deaf.g.sets == 2 && deaf.lines == 1, "it is asked again after a moment, and the log says it once");
    deaf.f.drop();
    deaf.tick(2000);
    expect(deaf.g.sets == 2 && deaf.lines == 1 && !deaf.f.due(3000), "with the wait over there is nothing to put back");
    deaf.f.ask(3, 4000);
    deaf.tick(4000);
    deaf.g.takes = true;
    deaf.tick(4250);
    expect(deaf.g.limit == 60 && deaf.f.set(), "one that takes it later in the wait gets it");
    deaf.f.drop();
    deaf.tick(5000);
    expect(deaf.g.limit == 0, "and gives it back");

    Run late(144);
    late.g.takes = false;
    late.f.ask(3, 1000);
    late.tick(1000);
    late.g.limit = 60;
    late.g.takes = true;
    late.f.drop();
    late.tick(2000);
    expect(late.g.limit == 144, "a 60 the engine took only after it was read back is ours as well");
}

void keeps_trying_to_put_back()
{
    Run r(144);
    r.f.ask(3, 1000);
    r.tick(1000);
    r.g.takes = false;
    r.f.drop();
    for (int64_t t = 2000; t < 7000; t += 16)
        r.tick(t);
    expect(r.g.limit == 60 && r.g.sets > 10 && r.g.sets < 25 && r.lines == 2 && has(r.log, "did not take 144 back yet"),
           "a refused old limit is tried on for as long as it takes, a few times a second, and said once");
    r.f.ask(3, 7000);
    r.tick(7300);
    r.f.drop();
    r.tick(7600);
    expect(r.g.limit == 60 && r.f.due(7900), "a wait in between does not take 60 for the player's own");
    r.g.takes = true;
    r.tick(7900);
    expect(r.g.limit == 144 && r.lines == 3 && has(r.log, "back to 144") && !r.f.due(9000),
           "it is back once the engine takes it");
}

void load_line()
{
    Load l;
    expect(l.frame(5000) && !l.line(5000, {1000000, 10000}), "the first frame starts the count and says nothing");
    bool early = false;
    for (int i = 1; i < 3600; i++)
        early = l.frame(5000 + i * 16) || early;
    expect(!early, "no line within the minute");
    l.add(250000000);
    expect(l.frame(65000), "a line is due after a minute");
    auto line = l.line(65000, {91000000, 510000});
    expect(line && *line == "load: 60 s, 60 frames a second; CPU: the game 90.00 s, Swofty 0.25 s in its hooks, bridge 0.50 s",
           "the line has the frames, the game's CPU time, the hooks' and the bridge's: " + line.value_or("none"));
    line = l.line(125000, {-1, -1});
    expect(line && has(*line, "the game not known, Swofty 0.00 s") && has(*line, "bridge not known"),
           "a time the system does not say is not known");
    {
        LoadTimer outer(l);
        std::this_thread::sleep_for(std::chrono::milliseconds(20));
        LoadTimer inner(l);
        std::this_thread::sleep_for(std::chrono::milliseconds(20));
    }
    l.frame(125016);
    line = l.line(126000, {});
    expect(line && !has(*line, "Swofty 0.00 s"), "a timer adds its time");
    expect(process_cpu_us() >= 0 && thread_cpu_us() >= 0, "this system says both CPU times");
}

} // namespace

int main()
{
    sets_and_puts_back();
    ends_by_itself();
    leaves_theirs();
    refuses_quietly();
    keeps_trying_to_put_back();
    load_line();
    return check::done("f1m frame limit");
}
