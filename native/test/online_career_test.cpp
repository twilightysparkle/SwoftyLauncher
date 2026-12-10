// Host unit test for online careers (core/career/online_career_logic.hpp): the room from the direct start request, the
// shared career id, the gate that holds a room's career.loaded, the restore before it and the joiner's write rule.
#include "core/career/online_career_logic.hpp"

#include <cstdio>
#include <string>
#include <vector>

namespace co = career::online;

static int fails;

static void expect(bool ok, const std::string &what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    fails += !ok;
}

static void boot()
{
    co::Boot b = co::boot_of("", "");
    expect(!b.room && !b.career, "no request is no room");
    b = co::boot_of("", R"({"target":"room","role":"host","host_ip":"10.0.0.2","self":"10.0.0.2","base":30000})");
    expect(b.room && !b.career && b.role == co::Role::host && b.shared.empty(), "a race room is a room with no career");
    b = co::boot_of("@C:\\x\\start.json",
                    R"({"target":"room","role":"join","mode":"career","career_id":"4058973787346496","room":"F1-AB12"})");
    expect(b.room && b.career && b.role == co::Role::joiner && b.shared == "4058973787346496" && b.code == "F1-AB12",
           "a career room names the joiner's role, the shared career id and the room's code");
    b = co::boot_of("", R"({"target":"room","role":"host","mode":"career","career_id":4058973787346496})");
    expect(b.career && b.shared == "4058973787346496", "a numeric career id reads the same as its text");
    b = co::boot_of("", R"({"target":"room","role":"host","mode":"career"})");
    expect(b.career && b.shared.empty(), "a new career's room has no shared id yet");
    b = co::boot_of("", R"({"target":"room","role":"host","mode":"career","career_id":"../x"})");
    expect(b.career && b.shared.empty(), "an id that is not a plain token is dropped");
    b = co::boot_of("", R"({"target":"session"})");
    expect(!b.room, "another target is no room");
    b = co::boot_of("", "{not json");
    expect(!b.room, "a broken request is no room");
    b = co::boot_of("room", R"({"target":"room","mode":"career","career_id":"1"})");
    expect(b.room && !b.career && b.role == co::Role::none, "a bare target in the variable wins over the file");
}

static void ids()
{
    expect(co::career_id("f1_career_2025", "4058973787346496") == "f1_career_2025.online:4058973787346496",
           "the id is <data group>.online:<shared id>");
    expect(co::career_id("", "7") == "online:7", "a career with no data group is online:<shared id>");
    expect(co::is_online_id("f1_career_2025.online:7") && co::is_online_id("online:new1") &&
               !co::is_online_id("f1_career_2025.driver_career:00000000000000a1") && !co::is_online_id("dc-44") &&
               !co::is_online_id("x_online:7"),
           "only <data group>.online and online ids are online careers'");
    expect(co::shared_id_ok("4058973787346496") && co::shared_id_ok("a-b_C") && !co::shared_id_ok("") &&
               !co::shared_id_ok("a:b") && !co::shared_id_ok("a.b") && !co::shared_id_ok(std::string(65, '1')),
           "a shared id is a plain token of at most 64 characters");
    expect(co::may_write(co::Role::joiner, false, false) && co::may_write(co::Role::host, true, false) &&
               !co::may_write(co::Role::joiner, true, false) && co::may_write(co::Role::joiner, true, true) &&
               co::may_write(co::Role::none, true, false),
           "a joiner writes no online career's data except during the restore; the host and offline careers write");
}

static co::Gate gate_for(const char *json)
{
    co::Gate g;
    g.boot(co::boot_of("", json));
    return g;
}

static void offline()
{
    co::Gate g;
    g.boot(co::boot_of("", ""));
    co::Load l = g.load(false, true);
    expect(!l.held && !l.online && !l.room && l.shared.empty() && !l.created && !g.online_now(),
           "outside a room an offline career loads as today");
    expect(!g.unloaded(), "and unloads as today");
    l = g.load(true, true);
    expect(!l.held && l.online && !l.room && l.shared.empty() && g.online_now(),
           "an online career outside a room loads at once and keeps its save slot id");
    co::Gate race = gate_for(R"({"target":"room","role":"host"})");
    l = race.load(false, true);
    expect(!l.held && !l.room, "a race room's game holds no career");
    co::Gate career = gate_for(R"({"target":"room","role":"host","mode":"career","career_id":"9"})");
    l = career.load(false, true);
    expect(!l.held && !l.online, "an offline career in a career room's game is not the room's");
}

static void resumed()
{
    co::Gate g = gate_for(R"({"target":"room","role":"join","mode":"career","career_id":"9"})");
    expect(g.room_career() == "9" && g.role() == co::Role::joiner, "the room's career and role come from the request");
    co::Load l = g.load(true, true);
    expect(l.held && l.online && l.room && g.held() && !g.online_now(), "the room's career load is held until confirmed");
    expect(g.unloaded(), "a held load's unload is not announced (the stale cache load)");
    l = g.load(true, true);
    expect(l.held, "the next load is held again");
    std::string why;
    expect(g.name("8", co::Role::none, why) == co::Named::refused && g.held() && !g.due(),
           "another career is refused and the load stays held");
    expect(g.name("a:b", co::Role::none, why) == co::Named::invalid, "an id that is not a token is invalid");
    l = g.take();
    expect(l.held, "nothing is due before the game names the room's career");
    expect(g.name("9", co::Role::none, why) == co::Named::accepted && g.due(), "naming the room's career makes the load due");
    expect(g.name("9", co::Role::none, why) == co::Named::same, "naming it again changes nothing");
    l = g.take();
    expect(!l.held && l.room && l.shared == "9" && !l.created && g.online_now() && !g.held(),
           "the due load releases keyed by the shared id; a resumed career is not created");
    expect(g.take_rekey().empty(), "a load keyed at its release needs no re-key");
    expect(!g.unloaded(), "a released career's unload is announced");

    l = g.load(true, true);
    expect(l.held, "a later load of the room's career is held again");
    l = g.hub();
    expect(!l.held && l.shared == "9" && !l.created, "Team HQ confirms the room's known career");
    expect(g.hub().held == false && !g.held(), "a second Team HQ entry releases nothing more");

    co::Gate early = gate_for(R"({"target":"room","role":"host","mode":"career","career_id":"9"})");
    expect(early.name("9", co::Role::host, why) == co::Named::accepted, "the game may name the career before it loads");
    l = early.load(true, true);
    expect(!l.held && l.shared == "9", "then the load releases at once");

    co::Gate unread = gate_for(R"({"target":"room","role":"host","mode":"career","career_id":"9"})");
    l = unread.load(false, false);
    expect(l.held && l.online, "a career room's load whose mode label is unread is held as the room's");
}

static void created()
{
    co::Gate g = gate_for(R"({"target":"room","role":"host","mode":"career"})");
    co::Load l = g.load(true, true);
    expect(l.held && g.room_career().empty(), "a new career's load is held until it is named or reaches Team HQ");
    std::string why;
    expect(g.name("77", co::Role::host, why) == co::Named::accepted && g.room_career() == "77" && g.due(),
           "the game names the new career");
    l = g.take();
    expect(!l.held && l.shared == "77" && l.created, "it releases keyed by its shared id, as a new career");
    expect(g.name("78", co::Role::none, why) == co::Named::refused, "the room keeps that career");
    g.unloaded();
    l = g.load(true, true);
    l = g.hub();
    expect(!l.held && l.shared == "77" && !l.created, "its next load is not new");

    co::Gate hq = gate_for(R"({"target":"room","role":"join","mode":"career"})");
    l = hq.load(true, true);
    l = hq.hub();
    expect(!l.held && l.room && l.shared.empty() && l.created && hq.online_now(),
           "a new career at Team HQ before its name releases under a provisional id, as a new career");
    expect(hq.take_rekey().empty(), "with nothing to re-key yet");
    expect(hq.name("77", co::Role::joiner, why) == co::Named::accepted && !hq.due(), "the game names it later");
    expect(hq.take_rekey() == "77" && hq.take_rekey().empty(), "which re-keys the provisional id to the shared id once");
    expect(hq.name("77", co::Role::none, why) == co::Named::same && hq.take_rekey().empty(), "and never again");
}

static void later()
{
    std::string why;
    co::Gate g;
    g.boot(co::boot_of("", ""));
    expect(!g.room() && !g.career_room(), "a game started outside a room is in none");
    expect(g.name("", co::Role::none, why) == co::Named::invalid, "an empty id with no role outside a room is invalid");
    expect(g.name("9", co::Role::joiner, why) == co::Named::accepted && g.room() && g.career_room() &&
               g.role() == co::Role::joiner && g.room_career() == "9",
           "the session plugin's call alone puts a game started outside a room in a career room");
    co::Load l = g.load(true, true);
    expect(!l.held && l.room && l.shared == "9" && !l.created, "the room's career then loads keyed by its shared id");
    expect(g.name("10", co::Role::none, why) == co::Named::refused,
           "another career is refused while the room's career is loaded");
    g.unloaded();
    expect(g.name("10", co::Role::none, why) == co::Named::accepted && g.room_career() == "10",
           "once it unloads the room may move to another career");
    l = g.load(true, true);
    expect(!l.held && l.shared == "10", "which loads keyed by its own id");
    g.unloaded();
    expect(g.name("", co::Role::none, why) == co::Named::left && !g.room() && !g.career_room() && g.room_career().empty() &&
               g.role() == co::Role::none,
           "an empty id with no role leaves the room");
    l = g.load(true, true);
    expect(!l.held && !l.room && l.online, "after which an online career keeps its save slot id again");

    co::Gate n;
    n.boot(co::boot_of("", ""));
    expect(n.name("", co::Role::host, why) == co::Named::accepted && n.career_room() && n.room_career().empty(),
           "an empty id with a role opens a career room with no career yet");
    expect(n.name("", co::Role::host, why) == co::Named::same, "saying it again changes nothing");
    l = n.load(true, true);
    expect(l.held, "the new career's load is held");
    expect(n.name("", co::Role::none, why) == co::Named::refused && n.room(), "the room is not left while its career is held");
    expect(n.name("77", co::Role::host, why) == co::Named::accepted && n.due(), "naming the career makes its load due");
    l = n.take();
    expect(!l.held && l.shared == "77" && l.created, "it releases keyed by its shared id, as a new career");

    co::Gate before;
    before.boot(co::boot_of("", ""));
    l = before.load(true, true);
    expect(!l.room && before.online_now(), "an online career loaded before the room keeps its save slot id");
    expect(before.name("5", co::Role::host, why) == co::Named::accepted && before.take_rekey() == "5",
           "naming it in the room re-keys it to the shared id");
    expect(before.name("6", co::Role::none, why) == co::Named::refused, "after which the room keeps it");

    co::Gate direct = gate_for(R"({"target":"room","role":"host","mode":"career","career_id":"9"})");
    expect(direct.name("8", co::Role::none, why) == co::Named::accepted && direct.room_career() == "8",
           "before a load, the plugin may name another career than the direct start's");
}

static void terms()
{
    co::Terms t;
    std::string why;
    expect(co::terms_of(R"({"code":"ABCD","addons":{"rev":1,"set":[{"id":"demo.pitwall","version":"1.0.0"},
                                                                     {"id":"swofty.std","builtin":true}]}})",
                        t, why) &&
               t.has_code && t.code == "ABCD" && t.set_known && t.set.size() == 2 && t.set.count("demo.pitwall"),
           "the room's code and its career's addon set (the server's addons object)");
    expect(co::terms_of(R"({"addons":[{"id":"a.b"},"c.d"]})", t, why) && !t.has_code && t.set_known && t.set.count("a.b") &&
               t.set.count("c.d"),
           "a bare list is the set too; a key left out keeps its value");
    expect(co::terms_of(R"({"addons":null})", t, why) && t.has_set && !t.set_known, "null says the room has no set");
    expect(co::terms_of(R"({"code":"X"})", t, why) && !t.has_set, "a code alone leaves the set as it is");
    expect(!co::terms_of(R"({"addons":{"set":[{"name":"x"}]}})", t, why), "an entry with no id is refused");
    expect(!co::terms_of("[1]", t, why) && !co::terms_of(R"({"addons":3})", t, why), "other shapes are refused");
}

static void restore_order()
{
    std::vector<std::string> ran;
    std::string current, heard;
    co::LoadSteps steps{[&] { ran.push_back("restore"); }, [&] { ran.push_back("activate"); },
                        [&] {
                            ran.push_back("name");
                            current = "f1_career_2025.online:9";
                        },
                        [&] {
                            ran.push_back("career.loaded");
                            heard = current;
                        }};
    co::Load l;
    l.online = l.room = true;
    l.shared = "9";
    co::run_load(l, steps);
    expect(ran == std::vector<std::string>{"restore", "activate", "name", "career.loaded"},
           "the room's career restores its data before the appliers and before career.loaded");
    expect(heard == "f1_career_2025.online:9", "a career.loaded handler hears the career saves::current names");
    ran.clear();
    l.shared.clear();
    co::run_load(l, steps);
    expect(ran == std::vector<std::string>{"activate", "name", "career.loaded"},
           "a career with no shared id has nothing to restore");
    ran.clear();
    current.clear();
    heard.clear();
    co::run_load(co::Load{}, steps);
    expect(ran == std::vector<std::string>{"activate", "name", "career.loaded"} && heard == "f1_career_2025.online:9",
           "an offline career is named before career.loaded too");
}

int main()
{
    boot();
    ids();
    offline();
    resumed();
    created();
    later();
    terms();
    restore_order();
    printf("online career: %d failed\n", fails);
    return fails ? 1 : 0;
}
