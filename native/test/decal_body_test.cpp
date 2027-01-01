// Host-native unit test for the core's decal material guard (native/src/core/guards/session/decal_body_logic.hpp).
// Built and run by native/test/run_tests.sh decal_body.

#include "core/diagnostics/scene_change_logic.hpp"
#include "core/guards/session/decal_body_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>
#include <string>

namespace db = runtime::decal_body;
namespace sc = runtime::scene_change;
namespace th = runtime::team_hq;

static int failures;

static void expect(bool ok, const char *what)
{
    if (!ok) {
        std::printf("FAIL %s\n", what);
        failures++;
    }
}

static std::map<uint64_t, uint8_t> memory;

template <class V> static void put(uint64_t at, const V &value)
{
    uint8_t bytes[sizeof value];
    std::memcpy(bytes, &value, sizeof value);
    for (size_t i = 0; i < sizeof value; i++)
        memory[at + i] = bytes[i];
}

static const auto peek = [](uint64_t from, auto &to) {
    uint8_t bytes[sizeof to];
    for (size_t i = 0; i < sizeof to; i++) {
        const auto found = memory.find(from + i);
        if (found == memory.end())
            return false;
        bytes[i] = found->second;
    }
    std::memcpy(&to, bytes, sizeof to);
    return true;
};

constexpr uint64_t SERVICE = 0x10000, COMPONENT = 0x20000, HANDLE = 0x30000, NAME = 0x40000;

static void build()
{
    memory.clear();
    put<uint8_t>(SERVICE + db::STATE, db::STATE_PART);
    put<uint64_t>(SERVICE + db::LIST, 7);
    put<uint64_t>(SERVICE + db::HANDLE, 0);
    put<uint64_t>(SERVICE + db::REQUESTED, 0x1234);
    put<uint8_t>(SERVICE + db::DEACTIVATE, 0);
    put<uint64_t>(SERVICE + db::COMPONENT, COMPONENT);
    put<uint8_t>(COMPONENT + db::ACTIVE, 1);
    put<uint8_t>(COMPONENT + db::READY, 1);
    put<uint8_t>(COMPONENT + db::CHANGED, 0);
    put<uint64_t>(COMPONENT + db::PENDING_BEGIN, 0x500);
    put<uint64_t>(COMPONENT + db::PENDING_END, 0x500);
}

static db::Look seen() { return db::look(peek, SERVICE); }

static bool missing() { return seen().cause == db::Cause::no_handle; }

static bool quiet() { return seen().cause == db::Cause::none; }

static void looks()
{
    build();
    expect(missing(), "a null handle with the rest met");
    put<uint64_t>(SERVICE + db::REQUESTED, 0);
    expect(seen().cause == db::Cause::no_name, "a name not built yet is its own case");
    build();
    put<uint64_t>(SERVICE + db::HANDLE, HANDLE);
    put<uint64_t>(HANDLE + db::HANDLE_RESOURCE, 0);
    expect(seen().cause == db::Cause::not_loaded, "a handle whose resource is not loaded");
    put<uint64_t>(HANDLE + db::HANDLE_RESOURCE, 0x99);
    expect(seen().cause == db::Cause::no_entry, "a loaded resource the game stays with has no body entry");
    build();
    put<uint8_t>(COMPONENT + db::READY, 0);
    expect(quiet(), "not while the component is not ready");
    build();
    put<uint8_t>(COMPONENT + db::ACTIVE, 0);
    expect(quiet(), "not where the game skips by itself");
    build();
    put<uint8_t>(COMPONENT + db::CHANGED, 1);
    expect(quiet(), "not with a change not taken");
    build();
    put<uint64_t>(COMPONENT + db::PENDING_END, 0x540);
    expect(quiet(), "not with a piece pending");
    build();
    put<uint8_t>(SERVICE + db::DEACTIVATE, 1);
    expect(quiet(), "not while the service is being released");
    build();
    put<uint64_t>(SERVICE + db::COMPONENT, 0);
    expect(quiet(), "not without a component");
    build();
    memory.erase(SERVICE + db::HANDLE);
    expect(quiet(), "not where the handle does not read");
}

static db::Look part(db::Cause cause, uint64_t list = 7) { return {true, db::STATE_PART, list, cause}; }

static db::Look in_state(uint8_t state) { return {true, state, 0, db::Cause::none}; }

static const db::Look MISSING = part(db::Cause::no_handle);

static void retries()
{
    db::Tracker t;
    expect(t.step(SERVICE, MISSING, 1000).act == db::Act::none, "the first sight only starts the timer");
    expect(t.step(SERVICE, MISSING, 10999).act == db::Act::none, "nothing before 10 s");
    for (uint32_t i = 1; i <= db::TRIES; i++) {
        const db::Step s = t.step(SERVICE, MISSING, 1000 + i * db::WAIT_MS);
        expect(s.act == db::Act::retry && s.tries == i, "a try each 10 s");
        expect(t.step(SERVICE, MISSING, 1001 + i * db::WAIT_MS).act == db::Act::none, "once");
    }
    const db::Step s = t.step(SERVICE, MISSING, 1000 + (db::TRIES + 1) * db::WAIT_MS);
    expect(s.act == db::Act::skip && s.tries == db::TRIES, "skip 10 s after the last try");
    expect(t.idle(), "and the service is forgotten");
}

static void reports()
{
    for (const db::Cause cause : {db::Cause::no_name, db::Cause::not_loaded, db::Cause::no_entry}) {
        db::Tracker t;
        t.step(SERVICE, part(cause), 1000);
        expect(t.step(SERVICE, part(cause), 10999).act == db::Act::none, "nothing before 10 s");
        const db::Step s = t.step(SERVICE, part(cause), 11000);
        expect(s.act == db::Act::report && s.cause == cause && !s.tries, "one line saying which");
        for (uint64_t i = 2; i < 20; i++)
            expect(t.step(SERVICE, part(cause), 1000 + i * db::WAIT_MS).act == db::Act::none,
                   "never a try, a skip or a second line");
    }

    db::Tracker t;
    t.step(SERVICE, part(db::Cause::no_name), 1000);
    t.step(SERVICE, part(db::Cause::no_name), 11000);
    expect(t.step(SERVICE, MISSING, 50000).act == db::Act::none, "a name built late starts the 10 s");
    const db::Step s = t.step(SERVICE, MISSING, 60000);
    expect(s.act == db::Act::retry && s.tries == 1, "with all three tries left");
    t.step(SERVICE, part(db::Cause::not_loaded), 60001);
    const db::Step late = t.step(SERVICE, part(db::Cause::not_loaded), 70001);
    expect(late.act == db::Act::report && late.tries == 1, "a handle that came back unloaded is reported");
}

static void resets()
{
    db::Tracker t;
    t.step(SERVICE, MISSING, 1000);
    t.step(SERVICE, in_state(1), 5000);
    expect(t.idle(), "another state drops the wait");
    t.step(SERVICE, MISSING, 6000);
    expect(t.step(SERVICE, MISSING, 12000).act == db::Act::none, "and it starts again");

    db::Tracker other;
    other.step(SERVICE, MISSING, 1000);
    expect(other.step(SERVICE, part(db::Cause::no_handle, 8), 11000).act == db::Act::none, "another list starts again");

    db::Tracker pieces;
    pieces.step(SERVICE, MISSING, 1000);
    pieces.step(SERVICE, part(db::Cause::none), 8000);
    expect(pieces.step(SERVICE, MISSING, 12000).act == db::Act::none, "an unmet condition restarts the timer");
    expect(pieces.step(SERVICE, MISSING, 22000).act == db::Act::retry, "which then runs the full 10 s");

    db::Tracker unread;
    unread.step(SERVICE, MISSING, 1000);
    expect(unread.step(SERVICE, {}, 11000).act == db::Act::none, "a look that did not read does nothing");
}

static void resolves()
{
    db::Tracker t;
    t.step(SERVICE, MISSING, 1);
    t.step(SERVICE, MISSING, 1 + db::WAIT_MS);
    expect(t.step(SERVICE, part(db::Cause::none), 2 + db::WAIT_MS).act == db::Act::none, "not while state 3 goes on");
    const db::Step s = t.step(SERVICE, in_state(db::STATE_BAKE), 3 + db::WAIT_MS);
    expect(s.act == db::Act::resolved && s.tries == 1 && t.idle(), "body resolving after a try is reported once");
    db::Tracker untried;
    untried.step(SERVICE, MISSING, 1);
    expect(untried.step(SERVICE, in_state(db::STATE_BAKE), 2).act == db::Act::none, "a wait that ended by itself is not");
    db::Tracker skipped;
    skipped.step(SERVICE, MISSING, 1);
    skipped.step(SERVICE, MISSING, 1 + db::WAIT_MS);
    expect(skipped.step(SERVICE, in_state(db::STATE_READY), 2 + db::WAIT_MS).act == db::Act::none, "nor the game's own skip");
}

static void several()
{
    db::Tracker t;
    t.step(1, MISSING, 1000);
    t.step(2, MISSING, 6000);
    expect(t.step(1, MISSING, 11000).act == db::Act::retry, "the first car's try");
    expect(t.step(2, MISSING, 11000).act == db::Act::none, "not the second's yet");
    expect(t.step(2, MISSING, 16000).act == db::Act::retry, "then the second's");
    for (uint64_t i = 0; i < db::SERVICES + 4; i++)
        t.step(100 + i, MISSING, 20000 + i);
    expect(t.step(100 + db::SERVICES + 3, MISSING, 40000).act == db::Act::retry, "a full table takes the oldest's place");
}

static void without_body()
{
    const db::Look none = part(db::Cause::no_entry);
    db::Tracker t;
    t.step(SERVICE, none, 1000, true);
    expect(t.step(SERVICE, none, 11000, true).act == db::Act::report, "the 10 s line still comes");
    expect(t.step(SERVICE, none, 30999, true).act == db::Act::none, "no second look before 30 s");
    db::Step s = t.step(SERVICE, none, 31000, true);
    expect(s.act == db::Act::retry && s.cause == db::Cause::no_entry && s.waited == 30, "one more look at 30 s");
    expect(t.step(SERVICE, none, 60999, true).act == db::Act::none, "no skip before 60 s");
    s = t.step(SERVICE, none, 61000, true);
    expect(s.act == db::Act::skip && s.cause == db::Cause::no_entry && s.waited == 60 && t.idle(), "then the skip, once");

    db::Tracker session;
    for (uint64_t at = 1000; at < 200000; at += 1000) {
        const db::Act act = session.step(SERVICE, none, at, false).act;
        expect(act == db::Act::none || act == db::Act::report, "nothing while no front end change is pending");
    }
    expect(session.step(SERVICE, none, 200000, true).act == db::Act::none, "the clock starts with the pending change");
    expect(session.step(SERVICE, none, 229999, true).act == db::Act::none, "and runs in full");
    expect(session.step(SERVICE, none, 230000, true).act == db::Act::retry, "to the second look");
    session.step(SERVICE, none, 240000, false);
    session.step(SERVICE, none, 250000, true);
    expect(session.step(SERVICE, none, 309999, true).act == db::Act::none, "a change that stopped starts the wait again");
    expect(session.step(SERVICE, none, 310000, true).act == db::Act::skip, "with no third look");

    db::Tracker unmet;
    unmet.step(SERVICE, none, 1000, true);
    unmet.step(SERVICE, part(db::Cause::none), 40000, true);
    unmet.step(SERVICE, none, 41000, true);
    expect(unmet.step(SERVICE, none, 70999, true).act != db::Act::retry, "a piece pending starts the wait again");

    db::Tracker resolved;
    resolved.step(SERVICE, none, 1000, true);
    resolved.step(SERVICE, none, 31000, true);
    resolved.step(SERVICE, none, 31000, true);
    s = resolved.step(SERVICE, in_state(db::STATE_BAKE), 32000, false);
    expect(s.act == db::Act::resolved && s.tries == 1, "a body entry after the second look is said");

    db::Tracker again;
    again.step(SERVICE, none, 1000, true);
    again.step(SERVICE, none, 11000, true);
    again.step(SERVICE, none, 31000, true);
    expect(again.step(SERVICE, part(db::Cause::no_entry, 8), 61000, true).act == db::Act::none,
           "another list is another generation");
}

static void bodies()
{
    constexpr uint64_t RESOURCE = 0x70000, MAP = 0x71000, ENTRIES = 0x72000, ENTRY = 0x73000;
    const uint32_t id = 42;
    const auto bytes = [](uint64_t from, void *to, size_t n) {
        for (size_t i = 0; i < n; i++) {
            const auto found = memory.find(from + i);
            if (found == memory.end())
                return false;
            static_cast<uint8_t *>(to)[i] = found->second;
        }
        return true;
    };
    build();
    expect(sc::read_bodies(bytes, SERVICE, &id).entry == 0, "no handle is no entry");
    put<uint64_t>(SERVICE + db::HANDLE, HANDLE);
    expect(sc::read_bodies(bytes, SERVICE, &id).entry == -1, "an unreadable resource is not told");
    put<uint64_t>(HANDLE + db::HANDLE_RESOURCE, RESOURCE);
    put<uint64_t>(RESOURCE + sc::kBodiesMap, MAP);
    put<uint64_t>(MAP + sc::kMapBegin, ENTRIES);
    put<uint64_t>(MAP + sc::kMapInfo, ENTRIES + 16);
    put<uint8_t>(ENTRIES + 16, 1);
    put<uint8_t>(ENTRIES + 17, 0);
    put<uint64_t>(ENTRIES, ENTRY);
    put<uint32_t>(ENTRY, 7);
    db::Bodies b = sc::read_bodies(bytes, SERVICE, &id);
    expect(b.entry == 0 && b.map && b.counted && b.used == 1 && b.slots == 2, "a map without body, counted");
    b = sc::read_bodies(bytes, SERVICE, nullptr);
    expect(b.entry == -1 && b.used == 1, "without the id only the count");
    put<uint32_t>(ENTRY, id);
    put<uint64_t>(ENTRY + 8, 0x99);
    expect(sc::read_bodies(bytes, SERVICE, &id).entry == 1, "body there");
    memory.erase(ENTRIES + 17);
    put<uint32_t>(ENTRY, 7);
    b = sc::read_bodies(bytes, SERVICE, &id);
    expect(b.entry == -1 && !b.counted, "a map read in part proves nothing");

    constexpr uint64_t MANAGER = 0x100000, CLASS = 0x140001000;
    const th::Image image{true, 0x140000000, 0x10000};
    const uint64_t main = MANAGER + th::kMainPart;
    memory.clear();
    for (uint64_t at = 0; at < 0x200; at++)
        put<uint8_t>(main + at, 0);
    put<uint64_t>(main, CLASS);
    put<uint32_t>(MANAGER + sc::ms::kChange, th::kPendingSwitch);
    expect(sc::switch_pending(bytes, MANAGER, image), "a pending switch");
    put<uint32_t>(MANAGER + sc::ms::kChange, th::kIdle);
    expect(!sc::switch_pending(bytes, MANAGER, image), "an idle manager");
    put<uint32_t>(MANAGER + sc::ms::kChange, th::kPendingSwitch);
    put<uint64_t>(main, 0x500);
    expect(!sc::switch_pending(bytes, MANAGER, image), "not what a scene manager can be");
    expect(!sc::switch_pending(bytes, 0, image), "no manager");
}

static void names()
{
    char out[db::NAME_MAX_CHARS];
    build();
    db::material(peek, SERVICE, out);
    expect(std::string(out) == "(not read)", "no name pointer");
    put<uint64_t>(SERVICE + db::NAME, NAME);
    const char good[] = "vehicles/a_b=livery";
    for (size_t i = 0; i < sizeof good; i++)
        put<char>(NAME + i, good[i]);
    db::material(peek, SERVICE, out);
    expect(std::string(out) == good, "a path is kept");
    put<char>(NAME + 1, ' ');
    put<char>(NAME + 2, '\x01');
    db::material(peek, SERVICE, out);
    expect(std::string(out) == "v ?icles/a_b=livery", "only the unprintable character is replaced");
    constexpr uint64_t CAR = 0x50000, MODEL = 0x60000;
    db::model(peek, SERVICE, out);
    expect(std::string(out) == "(not read)", "no model");
    put<uint64_t>(COMPONENT + db::COMPONENT_CAR, CAR);
    put<uint64_t>(CAR + db::CAR_MODEL, MODEL);
    const char car[] = "a=model \xc3";
    for (size_t i = 0; i < sizeof car; i++)
        put<char>(MODEL + i, car[i]);
    db::model(peek, SERVICE, out);
    expect(std::string(out) == "a=model ?", "the car model");
    build();
    put<uint64_t>(SERVICE + db::HANDLE, HANDLE);
    put<uint64_t>(HANDLE + db::HANDLE_RESOURCE, 0x99);
    const db::Handle h = db::handle(peek, SERVICE);
    expect(h.handle == HANDLE && h.resource == 0x99, "the handle and its resource");
}

int main()
{
    looks();
    retries();
    reports();
    resets();
    resolves();
    several();
    without_body();
    bodies();
    names();
    if (!failures)
        std::printf("all checks passed\n");
    return failures ? 1 : 0;
}
