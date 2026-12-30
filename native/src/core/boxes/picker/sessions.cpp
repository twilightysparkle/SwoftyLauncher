#include "core/boxes/picker/picker.hpp"
#include "core/hooks/hooks.hpp"

#include "core/runtime/runtime.hpp"

#include "core/apply/content/appliers.hpp"
#include "core/apply/moments.hpp"
#include "core/apply/scheduler.hpp"
#include "core/boxes/box_grid.hpp"
#include "core/boxes/box_grid_logic.hpp"
#include "core/boxes/box_options.hpp"
#include "core/boxes/options_store.hpp"
#include "core/boxes/tt_loaded_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/guards/session/option_condition_logic.hpp"
#include "core/guards/session/replay_grid_logic.hpp"

#include <algorithm>
#include <cstring>
#include <ctime>
#include <optional>
#include <set>

namespace era_picker {

namespace {

void note_list(const std::string &name)
{
    if (name.empty())
        return;
    swofty_core::hooks::update_facts([&](swofty_core::hooks::Facts &f) { f.entrant_list = name; });
}

std::string note_setup_mode(uintptr_t ctx)
{
    uintptr_t holder = 0, setup = 0, gsm = 0, gsm_holder = 0, gsm_name = 0;
    std::string name;
    if (!mem::read(ctx + MODE_SETUP, holder) || !holder || !mem::read(holder + SETUP_MODES, setup) || !setup ||
        !mem::read(setup + SETUP_GAME_SETUP_MODE, gsm) || !gsm || !mem::read(gsm + SETUP_MODE_NAME, gsm_holder) || !gsm_holder ||
        !mem::read(gsm_holder + 0x10, gsm_name) || !mem::c_string(gsm_name, name, 64))
        name.clear();
    swofty_core::hooks::update_facts([&](swofty_core::hooks::Facts &f) { f.game_setup_mode = name; });
    return name;
}

constinit SessionLines lines;

}

std::vector<uint16_t> ids_of(uintptr_t begin, uintptr_t end, size_t field)
{
    std::vector<uint16_t> out;
    int64_t n = logic::entrant_count(begin, end);
    for (int64_t i = 0; i < n; ++i) {
        uint16_t id = logic::NO_TEAM;
        if (mem::read(begin + size_t(i) * logic::ENTRANT_RECORD + field, id))
            out.push_back(id);
    }
    return out;
}

std::vector<uint16_t> teams_of(uintptr_t begin, uintptr_t end) { return ids_of(begin, end, logic::ENTRANT_TEAM); }

logic::IdAliases id_aliases()
{
    static logic::IdAliases aliases;
    static bool read;
    if (read)
        return aliases;
    read = true;
    std::string text = runtime::read_file(runtime::swofty_root() + L"id_aliases.json", size_t(4) << 20);
    if (text.empty())
        return aliases;
    if (!logic::parse_aliases(text, aliases)) {
        swofty::log("[era] swofty\\id_aliases.json is unusable; saves made under earlier row ids are not mapped");
        return aliases;
    }
    swofty::log("[era] id aliases: %zu team id(s), %zu vehicle id(s), %zu driver id(s)", aliases.teams.size(),
                aliases.vehicles.size(), aliases.drivers.size());
    return aliases;
}

uint32_t remap_entrants(uintptr_t begin, uintptr_t end, const logic::IdAliases &aliases)
{
    uint32_t changed = 0;
    int64_t n = logic::entrant_count(begin, end);
    for (int64_t i = 0; i < n; ++i) {
        uintptr_t at = begin + size_t(i) * logic::ENTRANT_RECORD;
        const std::pair<size_t, const std::map<uint16_t, uint16_t> *> fields[] = {{logic::ENTRANT_TEAM, &aliases.teams},
                                                                                  {logic::ENTRANT_VEHICLE_ID, &aliases.vehicles},
                                                                                  {logic::ENTRANT_DRIVER, &aliases.drivers}};
        for (auto &[off, map] : fields) {
            uint16_t id = 0;
            if (!mem::read(at + off, id))
                continue;
            uint16_t now = logic::alias_of(*map, id);
            if (now == id)
                continue;
            ref<uint16_t>(reinterpret_cast<void *>(at), off) = now;
            changed++;
        }
    }
    return changed;
}

constexpr size_t VECTOR_BEGIN = 0x8;
constexpr size_t VECTOR_END = 0x10;

int entrant_vector_entry(void *vector, void *bag)
{
    int result = alias_guard.orig(vector, bag);
    const logic::IdAliases &aliases = id_aliases();
    if (result != 0 || !vector || !aliases.any())
        return result;
    // A room's replay holds the host's ids: an earlier id of this install's can be one of them.
    if (runtime::option_condition::replay.reading.load() > 0 && replay_guard.room)
        return result;
    uintptr_t at = reinterpret_cast<uintptr_t>(vector), begin = 0, end = 0;
    if (!mem::read(at + VECTOR_BEGIN, begin) || !mem::read(at + VECTOR_END, end) || logic::entrant_count(begin, end) <= 0)
        return result;
    if (!logic::saved_predates(aliases, teams_of(begin, end), ids_of(begin, end, logic::ENTRANT_VEHICLE_ID),
                               ids_of(begin, end, logic::ENTRANT_DRIVER)))
        return result;
    uint32_t n = remap_entrants(begin, end, aliases);
    if (n && runtime::option_condition::replay.reading.load() > 0)
        replay_guard.read_mapped = true;
    if (n && lines.career_remap.note())
        swofty::log("[era] career load: mapped %u saved entrant id(s) to the ids the rows have now", n);
    return result;
}

[[noreturn]] void stop_session_load(const std::string &why)
{
    swofty::log("[era] %s", why.c_str());
    swofty::log("[crash] the core closes F1 25 at StateLoadSession (exit code %u): %s", logic::CONTINUE_STOP_EXIT, why.c_str());
    TerminateProcess(GetCurrentProcess(), logic::CONTINUE_STOP_EXIT);
    ExitProcess(logic::CONTINUE_STOP_EXIT);
}

std::string mode_label(uintptr_t ctx)
{
    uintptr_t holder = 0, name = 0;
    std::string label;
    if (mem::read(ctx + MODE_SETUP, holder) && holder && mem::read(holder + MODE_NAME, name) && mem::c_string(name, label, 64))
        return label;
    return {};
}

void leave_front_end(uintptr_t ctx, bool career_kept, bool room_set)
{
    std::string label = mode_label(ctx);
    if (label.empty())
        return;
    uintptr_t holder = 0, setup = 0, list = 0;
    std::string selected;
    if (mem::read(ctx + MODE_SETUP, holder) && holder && mem::read(holder + SETUP_MODES, setup) && setup &&
        mem::read(setup + SELECTED_LIST, list) && list)
        if (const char *n = name_of(reinterpret_cast<void *>(list), LIST_NAME))
            selected = n;
    bool box = !selected.empty() && (box_list(selected) || is_ours(selected.c_str()));
    logic::FrontEndLeave leave = logic::leaving_front_end(label, box, room_set);
    if (leave.restore && career_kept)
        restore_lists();
    else if (leave.restore)
        restore();
    if (!box && !career_kept)
        clear_fuel();
    if (leave.clear_selected)
        ref<uintptr_t>(reinterpret_cast<void *>(setup), SELECTED_LIST) = 0;
    if (leave.forget_pick)
        picker.last_pick.clear();
    if ((leave.restore || leave.clear_selected) && lines.front_end_leave.note())
        swofty::log("[era] %s session loads: %s's narrowed lists and DRS group are back%s", label.c_str(), logic::HOST,
                    leave.clear_selected ? ("; the box list " + selected + " no longer selected").c_str() : "");
}

// room: an online career in a room whose addon set is known, which loads as a Driver Career (facts::box_mode); a pick
// that finds no list leaves its session as the game set it up instead of closing the game (career_stops).
void driver_career_load(uintptr_t ctx, bool room)
{
    uintptr_t holder = 0, setup = 0, entrant_setup = 0, list = 0, gsm = 0, gsm_holder = 0, gsm_name = 0;
    if (!mem::read(ctx + MODE_SETUP, holder) || !holder || !mem::read(holder + SETUP_MODES, setup) || !setup ||
        !mem::read(setup + SELECTED_LIST, list) || list)
        return;
    std::string setup_mode;
    if (mem::read(setup + SETUP_GAME_SETUP_MODE, gsm) && gsm && mem::read(gsm + SETUP_MODE_NAME, gsm_holder) && gsm_holder &&
        mem::read(gsm_holder + 0x10, gsm_name))
        mem::c_string(gsm_name, setup_mode, 64);
    std::vector<void *> ptrs;
    std::vector<std::string> names;
    if (mem::read(setup + SETUP_ENTRANT_SETUP, entrant_setup) && entrant_setup)
        for (const auto &l : lists_of(reinterpret_cast<const uint8_t *>(entrant_setup), ptrs))
            names.push_back(l.name);
    auto career = swofty_core::apply::scheduler().context();
    logic::CareerListPick pick = logic::career_list(names, career.data_group, career.content, setup_mode, room);
    if (logic::career_stops(pick, room))
        stop_session_load(logic::career_stop(pick));
    if (pick.index < 0) {
        if (lines.driver_career.note())
            swofty::log("[era] Driver Career load: %s", logic::career_kept(pick).c_str());
        return;
    }
    ref<void *>(reinterpret_cast<void *>(setup), SELECTED_LIST) = ptrs[size_t(pick.index)];
    note_list(names[size_t(pick.index)]);
    if (lines.driver_career.note())
        swofty::log("[era] Driver Career load: %s", pick.line.c_str());
}

// The list a session of another game mode loads, and in `what` that mode's name and "session".
std::string other_mode_list(uintptr_t ctx, std::string &what)
{
    uintptr_t holder = 0, setup = 0, list = 0, name = 0;
    if (!mem::read(ctx + MODE_SETUP, holder) || !holder)
        return {};
    std::string mode;
    if (mem::read(holder + MODE_NAME, name) && name)
        mem::c_string(name, mode, 64);
    what = (mode.empty() ? std::string("unknown") : mode) + " session";
    if (!mem::read(holder + SETUP_MODES, setup) || !setup || !mem::read(setup + SELECTED_LIST, list) || !list)
        return {};
    const char *n = name_of(reinterpret_cast<void *>(list), LIST_NAME);
    return n ? std::string(n) : std::string();
}

std::string grand_prix_load(uintptr_t ctx, std::string &what, bool room_set)
{
    swofty_core::apply::moments::grand_prix_track_check();
    auto [game_mode, track] = swofty_core::apply::moments::session_mode_track();
    std::string mode = swofty_core::apply::facts::box_mode(game_mode, room_set);
    if (mode == "driver_career") {
        driver_career_load(ctx, game_mode == "online_career");
        return {};
    }
    if (mode != "grand_prix")
        return runtime::tt_loaded::follows_list(mode) ? other_mode_list(ctx, what) : std::string();
    std::string track_why = logic::track_missing(swofty_core::apply::tracks::base(), track);
    uintptr_t holder = 0, setup = 0, entrant_setup = 0, list = 0, begin = 0, end = 0, gsm = 0, gsm_holder = 0, gsm_name = 0;
    if (!mem::read(ctx + MODE_SETUP, holder) || !holder || !mem::read(holder + SETUP_MODES, setup) || !setup ||
        !mem::read(setup + SELECTED_LIST, list)) {
        if (!track_why.empty())
            stop_session_load(logic::continue_stop(track_why, {}, false));
        return {};
    }
    logic::ContinuePick pick;
    std::string chosen;
    bool empty = !list && mem::read(setup + SETUP_ENTRANT_SETUP, entrant_setup) && entrant_setup;
    if (empty) {
        std::string setup_mode;
        if (mem::read(setup + SETUP_GAME_SETUP_MODE, gsm) && gsm && mem::read(gsm + SETUP_MODE_NAME, gsm_holder) && gsm_holder &&
            mem::read(gsm_holder + 0x10, gsm_name))
            mem::c_string(gsm_name, setup_mode, 64);
        std::vector<uint16_t> saved;
        if (mem::read(setup + logic::MGR_SESSION_BEGIN, begin) && mem::read(setup + logic::MGR_SESSION_END, end))
            saved = teams_of(begin, end);
        std::vector<void *> ptrs;
        auto cars = lists_of(reinterpret_cast<const uint8_t *>(entrant_setup), ptrs);
        std::vector<logic::ListTeams> lists;
        for (size_t i = 0; i < ptrs.size(); ++i) {
            logic::ListTeams l{cars[i].name, {}};
            uintptr_t at = reinterpret_cast<uintptr_t>(ptrs[i]), lb = 0, le = 0;
            if (at && mem::read(at + logic::LIST_ENTRANTS_BEGIN, lb) && mem::read(at + logic::LIST_ENTRANTS_END, le))
                l.teams = teams_of(lb, le);
            lists.push_back(std::move(l));
        }
        logic::AliasedPick aliased = logic::continue_list_aliased(lists, saved, picker.last_press, setup_mode, id_aliases());
        pick = aliased.pick;
        if (aliased.remapped && track_why.empty()) {
            uint32_t n = remap_entrants(begin, end, id_aliases());
            swofty::log("[era] Grand Prix load: mapped %u saved entrant id(s) to the ids the rows have now", n);
        }
        if (pick.index >= 0 && track_why.empty()) {
            ref<void *>(reinterpret_cast<void *>(setup), SELECTED_LIST) = ptrs[size_t(pick.index)];
            chosen = cars[size_t(pick.index)].name;
            if (lines.grand_prix.note())
                swofty::log("[era] Grand Prix load: %s", pick.line.c_str());
            std::string grid = continue_grid.raise(reinterpret_cast<uint8_t *>(entrant_setup), cars[size_t(pick.index)].cars,
                                                   swofty_core::apply::content::seats_for_box(chosen));
            if (!grid.empty())
                swofty::log("[era] Grand Prix load: %s", grid.c_str());
        }
    }
    std::string why = logic::continue_stop(track_why, pick, empty);
    if (!why.empty()) {
        stop_session_load(why);
        return {};
    }
    if (chosen.empty() && list)
        if (const char *n = name_of(reinterpret_cast<void *>(list), LIST_NAME))
            chosen = n;
    return chosen;
}

logic::ReplayIds replay_ids(uintptr_t begin, uintptr_t end)
{
    return {teams_of(begin, end), ids_of(begin, end, logic::ENTRANT_VEHICLE_ID), ids_of(begin, end, logic::ENTRANT_DRIVER)};
}

// The ids of the room the replay at `path` was recorded in (replay_rooms.hpp), by the time the file was written.
std::optional<logic::RoomMap> replay_room(const void *path)
{
    namespace moments = swofty_core::apply::moments;
    WIN32_FILE_ATTRIBUTE_DATA file{};
    if (!path || !mem::readable(path, sizeof(wchar_t)) ||
        !GetFileAttributesExW(static_cast<const wchar_t *>(path), GetFileExInfoStandard, &file))
        return std::nullopt;
    ULARGE_INTEGER t{};
    t.LowPart = file.ftLastWriteTime.dwLowDateTime;
    t.HighPart = file.ftLastWriteTime.dwHighDateTime;
    const std::string rooms = moments::registry_file("room-ids.json");
    const logic::RoomIds host = logic::room_at(rooms, logic::unix_seconds(t.QuadPart));
    if (!host.any())
        return std::nullopt;
    std::map<std::string, int64_t> rows = logic::kept_rows(moments::registry_file("row-ids.json"));
    // In a room this start's rows have its host's ids, as the registry's records do.
    if (moments::room_boot())
        for (auto &[row, id] : logic::room_at(rooms, int64_t(std::time(nullptr))).rows)
            rows[row] = id;
    logic::RoomMap map = logic::room_map(host, rows, [](const std::string &registry, const std::string &record) {
        return swofty_core::apply::ids::store().get(registry, record).id;
    });
    swofty::log("[era] replay load: a replay from a session in another player's room; %zu team(s), %zu vehicle(s) and %zu "
                "driver(s) of the host's have an id here, %zu team(s) have none",
                map.ids.teams.size(), map.ids.vehicles.size(), map.ids.drivers.size(), map.unknown.size());
    return map;
}

// The replay's session entrants against the lists of its setup mode (replay_pick.hpp).
struct ReplayLoad {
    uintptr_t setup = 0, entrant_setup = 0, list = 0, begin = 0, end = 0;
    logic::ReplayIds replay, selected;
    std::string setup_mode;
    uint8_t list_kind = 0xff;
    std::vector<void *> ptrs;
    std::vector<logic::ListCars> cars;
    logic::ReplayPick pick;
    bool aliased = false;
    // The room's ids become this install's; the replay is a room's and no list here holds it.
    bool translate = false, room_refused = false;

    bool selected_holds() const { return !room_refused && (translate || std::get<0>(logic::replay_fit(replay, selected))); }
};

// left_out: also against the lists a box press or a Time Trial guard keeps out of the setup mode now.
bool read_replay(uintptr_t ctx, ReplayLoad &r, bool left_out = false)
{
    uintptr_t holder = 0, gsm = 0, gsm_holder = 0, gsm_name = 0;
    if (!mem::read(ctx + MODE_SETUP, holder) || !holder || !mem::read(holder + SETUP_MODES, r.setup) || !r.setup ||
        !mem::read(r.setup + SELECTED_LIST, r.list) || !mem::read(r.setup + logic::MGR_SESSION_BEGIN, r.begin) ||
        !mem::read(r.setup + logic::MGR_SESSION_END, r.end))
        return false;
    auto list_ids = [](uintptr_t at) {
        uintptr_t lb = 0, le = 0;
        if (!at || !mem::read(at + logic::LIST_ENTRANTS_BEGIN, lb) || !mem::read(at + logic::LIST_ENTRANTS_END, le))
            return logic::ReplayIds{};
        return replay_ids(lb, le);
    };
    r.replay = replay_ids(r.begin, r.end);
    if (logic::distinct_teams(r.replay.teams).empty() || !mem::read(r.setup + SETUP_ENTRANT_SETUP, r.entrant_setup) ||
        !r.entrant_setup)
        return false;
    if (mem::read(r.setup + SETUP_GAME_SETUP_MODE, gsm) && gsm) {
        if (mem::read(gsm + SETUP_MODE_NAME, gsm_holder) && gsm_holder && mem::read(gsm_holder + 0x10, gsm_name))
            mem::c_string(gsm_name, r.setup_mode, 64);
        mem::read(gsm + logic::SETUP_MODE_LIST_KIND, r.list_kind);
    }
    std::set<std::string> time_trial_lists;
    {
        std::lock_guard<std::mutex> g(picker.lock);
        for (const auto &box : picker.boxes)
            if (!box.time_trial.empty() && box.time_trial != box.entrant_list)
                time_trial_lists.insert(box.time_trial);
    }
    r.cars = lists_of(reinterpret_cast<const uint8_t *>(r.entrant_setup), r.ptrs);
    if (left_out)
        for (void *list :
             logic::left_out_of(picker.narrowed, picker.narrowed_count, reinterpret_cast<const uint8_t *>(r.entrant_setup))) {
            r.ptrs.push_back(list);
            r.cars.push_back(list_cars(list));
        }
    std::vector<logic::ReplayList> lists;
    for (size_t i = 0; i < r.ptrs.size(); ++i)
        lists.push_back(
            {r.cars[i].name, list_ids(reinterpret_cast<uintptr_t>(r.ptrs[i])), time_trial_lists.count(r.cars[i].name) != 0});
    r.selected = list_ids(r.list);
    const logic::ReplayIds *current = r.list ? &r.selected : nullptr;
    if (replay_guard.room) {
        logic::RoomPick room = logic::room_replay_list(lists, r.replay, r.setup_mode, *replay_guard.room, current);
        r.pick = room.pick;
        r.translate = room.translate;
        r.room_refused = room.refuse;
        if (r.translate || r.room_refused)
            return true;
    } else {
        r.pick = logic::replay_list(lists, r.replay, r.setup_mode, current);
    }
    const logic::IdAliases &aliases = id_aliases();
    if (r.pick.index < 0 && !r.selected_holds() && aliases.any()) {
        logic::ReplayIds mapped{logic::remap_teams(aliases, r.replay.teams), r.replay.vehicles, r.replay.drivers};
        for (uint16_t &v : mapped.vehicles)
            v = logic::alias_of(aliases.vehicles, v);
        for (uint16_t &d : mapped.drivers)
            d = logic::alias_of(aliases.drivers, d);
        logic::ReplayPick again = logic::replay_list(lists, mapped, r.setup_mode, current);
        if (again.index >= 0) {
            r.pick = again;
            r.aliased = true;
        }
    }
    return true;
}

constexpr const char *SESSION_IDS_ENV = "SWOFTY_REPLAY_SESSION_IDS";

const auto read_memory = [](uintptr_t at, auto &value) { return mem::read(at, value); };

// Off: only the setup manager's list is mapped, and a replay without its cars is not refused.
bool session_ids_on()
{
    char off[16] = {};
    return !swofty_core::guards::env_off(SESSION_IDS_ENV, off);
}

logic::ReplayIds list_of(const ReplayLoad &r)
{
    const uintptr_t list = r.pick.index >= 0 ? reinterpret_cast<uintptr_t>(r.ptrs[size_t(r.pick.index)]) : r.list;
    uintptr_t begin = 0, end = 0;
    if (!list || !mem::read(list + logic::LIST_ENTRANTS_BEGIN, begin) || !mem::read(list + logic::LIST_ENTRANTS_END, end))
        return {};
    return replay_ids(begin, end);
}

// Once for a load (ReplayHold::take), so no list is mapped twice.
void map_replay(const ReplayLoad &r, const logic::IdAliases &ids, bool sessions_too, const char *whose)
{
    if (!session_ids_on()) {
        uint32_t n = remap_entrants(r.begin, r.end, ids);
        swofty::log("[era] replay load: %u entrant id(s) of %s mapped to this install's; the session's list is left (%s=0)", n,
                    whose, SESSION_IDS_ENV);
        return;
    }
    auto write = [](uintptr_t at, uint16_t id) {
        ref<uint16_t>(reinterpret_cast<void *>(at), 0) = id;
        return true;
    };
    const logic::EntrantSpan manager{r.begin, r.end};
    const std::vector<uint16_t> teams = logic::database_ids(manager, logic::ENTRANT_TEAM, read_memory);
    const uint32_t n = logic::map_database_ids(manager, ids, read_memory, write);
    if (!sessions_too) {
        swofty::log("[era] replay load: %u entrant id(s) of %s mapped to this install's; the session's list was as it was read",
                    n, whose);
        return;
    }
    const logic::ReplaySessions sessions = logic::replay_sessions(r.setup, read_memory);
    const logic::MappedSessions m = logic::map_sessions(sessions, teams, manager, ids, read_memory, write);
    swofty::log("[era] replay load: %u entrant id(s) of %s mapped to this install's in the grid's list of %lld, and %u in %zu of "
                "%zu session list(s) of the weekend with %zu entrant(s)%s%s%s",
                n, whose, static_cast<long long>(logic::entrant_count(r.begin, r.end)), m.ids, m.lists, sessions.lists.size(),
                m.entrants, sessions.why.empty() ? "" : ": ", sessions.why.c_str(),
                m.left ? "; a list with other teams is left" : "");
}

// What the game will find for the session's cars, once the ids are this install's. A room's replay it would build cars
// short for does not go on: what the replay restores next writes past the lists of a session with fewer cars.
void check_replay_cars(const ReplayLoad &r)
{
    if (!session_ids_on())
        return;
    const logic::ReplaySessions sessions = logic::replay_sessions(r.setup, read_memory);
    const logic::EntrantSpan now = sessions.now();
    const logic::VehicleCheck v = logic::missing_vehicles(r.setup, now, nullptr, read_memory);
    if (!v.known)
        swofty::log("[era] replay load: the vehicle table does not read, so the session's cars are not checked");
    const std::vector<uint16_t> listed = list_of(r).vehicles;
    size_t other = 0;
    for (uint16_t id : logic::database_ids(now, logic::ENTRANT_VEHICLE_ID, read_memory))
        other += !listed.empty() && std::find(listed.begin(), listed.end(), id) == listed.end();
    if (v.known && (v.missing || other || replay_guard.room))
        swofty::log(
            "[era] replay load: the session has %lld entrant(s); this install has a car for %zu of %zu%s%s, and %zu drive a "
            "car the loaded list does not have",
            static_cast<long long>(logic::entrant_count(now.first, now.second)), v.entrants - v.missing, v.entrants,
            v.missing ? ", none for vehicle id " : "", v.ids.c_str(), other);
    const std::string why = logic::cars_stop(v, sessions, replay_guard.room.has_value(), r.translate);
    if (!why.empty())
        stop_session_load(logic::replay_stop(why));
}

void replay_pick(ReplayLoad &r);

// For a load the game's Theatre made.
void replay_load(uintptr_t ctx)
{
    if (!replay_guard.hold.take(int64_t(GetTickCount64())))
        return;
    ReplayLoad r;
    if (!logic::read_replay_whole(
            r, picker.narrowed_count != 0, [&](ReplayLoad &load, bool left_out) { return read_replay(ctx, load, left_out); },
            [] {
                swofty::log("[era] replay load: %s was pressed before, and a list it leaves out fits the replay better; the "
                            "lists are back",
                            picker.last_press.empty() ? "a box" : picker.last_press.c_str());
                restore_lists();
            }))
        return;
    if (r.translate)
        map_replay(r, replay_guard.room->ids, true, "the room's host");
    if (r.aliased)
        map_replay(r, id_aliases(), !replay_guard.read_mapped, "an earlier addon set");
    replay_pick(r);
    check_replay_cars(r);
}

void replay_pick(ReplayLoad &r)
{
    if (r.pick.index < 0) {
        if (r.selected_holds()) {
            const char *n = name_of(reinterpret_cast<void *>(r.list), LIST_NAME);
            swofty::log("[era] replay load: %s, selected already, holds the replay's teams and no other list fits it better",
                        n ? n : "the list");
            return;
        }
        if (!r.list && logic::replay_crashes_without_list(r.list_kind))
            stop_session_load(logic::replay_stop(r.pick.line.empty() ? "no entrant list holds the replay's teams" : r.pick.line));
        const char *n = r.list ? name_of(reinterpret_cast<void *>(r.list), LIST_NAME) : nullptr;
        swofty::log("[era] replay load: no list holds all the replay's teams (%s); the load goes on with %s",
                    logic::team_text(logic::distinct_teams(r.replay.teams)).c_str(),
                    !r.list ? "no list, as the game left it"
                    : n     ? n
                            : "the list the game has");
        return;
    }
    void *chosen = r.ptrs[size_t(r.pick.index)];
    ref<void *>(reinterpret_cast<void *>(r.setup), SELECTED_LIST) = chosen;
    replay_guard.hold.filled(r.setup, reinterpret_cast<uintptr_t>(chosen), r.list);
    swofty::log("[era] replay load: %s", r.pick.line.c_str());
    const logic::ListCars &cars = r.cars[size_t(r.pick.index)];
    std::string grid = continue_grid.raise(reinterpret_cast<uint8_t *>(r.entrant_setup), cars.cars,
                                           swofty_core::apply::content::seats_for_box(cars.name));
    if (!grid.empty())
        swofty::log("[era] replay load: %s", grid.c_str());
}

uintptr_t mode_context()
{
    uintptr_t slot = swofty::api ? swofty::api->resolve("g_Game_Manager") : 0, mgr = 0, ctx = 0;
    if (!slot || !mem::read(slot, mgr) || !mgr || !mem::read(mgr + offsetof(swofty::game::GameManager, mode_context), ctx))
        return 0;
    return ctx;
}

logic::ReplayIds session_ids()
{
    uintptr_t ctx = mode_context(), holder = 0, setup = 0, begin = 0, end = 0;
    if (!ctx || !mem::read(ctx + MODE_SETUP, holder) || !holder || !mem::read(holder + SETUP_MODES, setup) || !setup ||
        !mem::read(setup + logic::MGR_SESSION_BEGIN, begin) || !mem::read(setup + logic::MGR_SESSION_END, end))
        return {};
    return replay_ids(begin, end);
}

// The end of a full load, on its job's thread with the replay's modules restored: a replay whose session load would
// have to close the game is reported to the game as not read.
void replay_finished(void *progress, uint64_t read)
{
    ReplayLoad r;
    const uintptr_t ctx = (read & 0xff) ? mode_context() : 0;
    if (ctx && read_replay(ctx, r, true)) {
        logic::ReplayRestored state{logic::replay_entrants(r.replay, replay_guard.before, replay_guard.last_refused),
                                    r.list != 0,
                                    r.pick.index >= 0 || r.selected_holds(),
                                    r.list_kind,
                                    r.setup_mode,
                                    r.room_refused};
        replay_guard.refused = logic::replay_refused(state);
        std::string why = r.pick.line;
        if (!replay_guard.refused && state.entrants_changed && replay_guard.room && session_ids_on()) {
            const logic::EntrantSpan now = logic::replay_sessions(r.setup, read_memory).now();
            const std::vector<uint16_t> teams = logic::database_ids(now, logic::ENTRANT_TEAM, read_memory);
            const logic::VehicleCheck v =
                logic::missing_vehicles(r.setup, now, r.translate ? &replay_guard.room->ids : nullptr, read_memory);
            if (v.stops() && logic::replays_own(teams, r.replay.teams, replay_guard.room->ids)) {
                replay_guard.refused = true;
                why = logic::missing_text(v);
            }
        }
        swofty::log("[era] replay read: teams %s, setup mode %s (list kind %u), entrants %s, list %s, %s",
                    logic::team_text(logic::distinct_teams(r.replay.teams)).c_str(),
                    r.setup_mode.empty() ? "?" : r.setup_mode.c_str(), unsigned(r.list_kind),
                    state.entrants_changed ? "from the replay" : "as before the read", r.list ? "set" : "empty",
                    state.list_found ? "one holds its teams" : "none holds its teams");
        if (replay_guard.refused) {
            replay_guard.last_refused = r.replay;
            swofty::log("[era] %s", logic::replay_refusal(why).c_str());
        }
    }
    replay_guard.finished(progress, replay_guard.refused ? 0 : read);
}

// Puts replay_finished in the progress object's table for one load. The object keeps its own functions for the rest.
class ProgressWatch {
public:
    ProgressWatch(void *progress, bool full)
    {
        replay_guard.refused = false;
        if (!full)
            return;
        uintptr_t table = 0, end = 0;
        if (!progress || !mem::read(reinterpret_cast<uintptr_t>(progress), table) || !table ||
            !mem::readable(reinterpret_cast<const void *>(table), sizeof(slots_)) ||
            !mem::read(table + logic::PROGRESS_FINISHED * sizeof(void *), end) ||
            !runtime::options_store::code_ptr(reinterpret_cast<const void *>(end))) {
            if (lines.replay_unwatched.note())
                swofty::log("[era] replay load: %s, so a replay no entrant list holds is not refused before its session loads",
                            progress ? "the load's progress object does not read as expected"
                                     : "the load has no progress object");
            return;
        }
        memcpy(slots_, reinterpret_cast<const void *>(table), sizeof(slots_));
        slots_[logic::PROGRESS_FINISHED] = reinterpret_cast<uintptr_t>(&replay_finished);
        replay_guard.finished = reinterpret_cast<void (*)(void *, uint64_t)>(end);
        replay_guard.before = session_ids();
        progress_ = progress;
        table_ = table;
        ref<uintptr_t>(progress_, 0) = reinterpret_cast<uintptr_t>(slots_);
    }
    ~ProgressWatch()
    {
        if (progress_)
            ref<uintptr_t>(progress_, 0) = table_;
    }
    ProgressWatch(const ProgressWatch &) = delete;
    ProgressWatch &operator=(const ProgressWatch &) = delete;

private:
    void *progress_ = nullptr;
    uintptr_t table_ = 0;
    uintptr_t slots_[logic::PROGRESS_SLOTS] = {};
};

void release_replay_list()
{
    uintptr_t slot = swofty::api ? swofty::api->resolve("g_Game_Manager") : 0, mgr = 0, ctx = 0, holder = 0, setup = 0, list = 0;
    if (!replay_guard.hold.list)
        return;
    if (slot && mem::read(slot, mgr) && mgr && mem::read(mgr + offsetof(swofty::game::GameManager, mode_context), ctx) && ctx &&
        mem::read(ctx + MODE_SETUP, holder) && holder && mem::read(holder + SETUP_MODES, setup) && setup)
        mem::read(setup + SELECTED_LIST, list);
    uintptr_t before = 0;
    if (!replay_guard.hold.release(setup, list, before))
        return;
    continue_grid.restore();
    ref<uintptr_t>(reinterpret_cast<void *>(setup), SELECTED_LIST) = before;
    swofty::log("[era] the replay's session unloads: the entrant list set for it is taken back");
}

// What a session load saw of a Time Trial: the list the session loads once the 24-car guard has chosen.
struct LoadSeen {
    bool time_trial = false, room_set = false;
    uintptr_t ctx = 0;
    std::string setup_mode, list, virtual_label, pressed, what = "Grand Prix";
};

void set_unlisted(const std::string &list)
{
    std::lock_guard<std::mutex> g(unlisted.lock);
    unlisted.list = list;
}

void session_rev_lights(const LoadSeen &seen, const runtime::tt_loaded::Loaded &loaded)
{
    namespace tl = runtime::tt_loaded;
    auto action = tl::rev_lights_at_load(loaded, seen.setup_mode, logic::HOST);
    if (action == tl::RevLights::keep || !seen.ctx)
        return;
    std::lock_guard<std::mutex> g(hold.lock);
    if (action == tl::RevLights::restore)
        box_rules.rev_lights.put_back();
    else
        apply_rev_lights(reinterpret_cast<void *>(seen.ctx), loaded.box.c_str());
}

// Makes the box of the loaded list the active content when it is not, in a Time Trial, in a Grand Prix
// (follow_grand_prix: a Continue presses no box) and in another mode's session (a LAN session's box comes from the
// host): tt_loaded_logic.hpp. Runs without held_lock, like a press, before the session load's own appliers read the
// content.
void follow_grand_prix(const LoadSeen &seen)
{
    namespace tl = runtime::tt_loaded;
    if (seen.list.empty())
        return;
    std::vector<tl::BoxLists> lists;
    {
        std::lock_guard<std::mutex> g(picker.lock);
        for (const auto &box : picker.boxes)
            lists.push_back({box.entrant_list, box.time_trial});
    }
    tl::Loaded loaded = tl::loaded_box(lists, seen.list, seen.setup_mode, logic::HOST, VIRTUAL_HOST, seen.virtual_label);
    session_rev_lights(seen, loaded);
    auto &scheduler = swofty_core::apply::scheduler();
    std::string package = loaded.kind == tl::Kind::box ? scheduler.find_package(loaded.box) : std::string();
    tl::Follow f = tl::follow_grand_prix(loaded, package, scheduler.active(), seen.what);
    if (f.action != tl::Action::follow)
        return;
    swofty::log("%s", f.line.c_str());
    swofty_core::apply::moments::box_picked(f.box.c_str(), reinterpret_cast<const void *>(seen.ctx));
}

void follow_loaded_list(const LoadSeen &seen)
{
    namespace tl = runtime::tt_loaded;
    if (!seen.time_trial) {
        set_unlisted({});
        follow_grand_prix(seen);
        return;
    }
    std::vector<tl::BoxLists> lists;
    {
        std::lock_guard<std::mutex> g(picker.lock);
        for (const auto &box : picker.boxes)
            lists.push_back({box.entrant_list, box.time_trial});
    }
    tl::Loaded loaded = tl::loaded_box(lists, seen.list, seen.setup_mode, logic::HOST, VIRTUAL_HOST, seen.virtual_label);
    session_rev_lights(seen, loaded);
    auto &scheduler = swofty_core::apply::scheduler();
    std::string package =
        loaded.kind == tl::Kind::box || loaded.kind == tl::Kind::stock ? scheduler.find_package(loaded.box) : std::string();
    tl::Follow f = tl::follow(loaded, package, scheduler.active(), seen.pressed);
    set_unlisted(f.action == tl::Action::no_board ? f.box : std::string());
    if (f.action == tl::Action::keep)
        return;
    swofty::log("%s", f.line.c_str());
    if (f.action == tl::Action::follow)
        swofty_core::apply::moments::box_picked(f.box.c_str(), reinterpret_cast<const void *>(seen.ctx));
}

// The line that shows an online career's session load ran as a Driver Career's (its room's addon set is known), with the
// list the session loads.
void room_career_line(uintptr_t ctx, bool room_set)
{
    if (!room_set)
        return;
    std::string label = mode_label(ctx);
    if (swofty_core::apply::facts::mode_of(label) != "online_career" || !lines.room_career.note())
        return;
    std::string what, list = other_mode_list(ctx, what);
    swofty::log("[era] %s session loads list %s: an online career in a room whose addon set is known, run as a Driver "
                "Career (season rules, front end put back, the career's list)",
                label.c_str(), list.empty() ? "none" : list.c_str());
}

void session_load_held(LoadSeen &seen)
{
    static std::string last_seen;
    put_back();
    uintptr_t slot = swofty::api ? swofty::api->resolve("g_Game_Manager") : 0, mgr = 0, ctx = 0, setup = 0;
    if (!slot || !mem::read(slot, mgr) || !mgr || !mem::read(mgr + offsetof(swofty::game::GameManager, mode_context), ctx) ||
        !ctx)
        return;
    seen.setup_mode = note_setup_mode(ctx);
    if (!time_trial(reinterpret_cast<void *>(ctx))) {
        CareerSession career = career_session(ctx, seen.room_set);
        leave_front_end(ctx, career.kept, seen.room_set);
        replay_load(ctx);
        seen.ctx = ctx;
        seen.list = grand_prix_load(ctx, seen.what, seen.room_set);
        note_list(seen.list);
        seen.virtual_label = filled.label;
        if (career.career)
            apply_career_rules();
        room_career_line(ctx, seen.room_set);
        return;
    }
    replay_load(ctx);
    seen.time_trial = true;
    seen.ctx = ctx;
    seen.pressed = picker.last_press;
    seen.virtual_label = filled.label;
    uintptr_t holder = 0, entrant_setup = 0, list = 0;
    if (!mem::read(ctx + MODE_SETUP, holder) || !holder || !mem::read(holder + SETUP_MODES, setup) || !setup)
        return;
    const std::string setup_mode = seen.setup_mode.empty() ? "?" : seen.setup_mode;
    if (!mem::read(setup + SETUP_ENTRANT_SETUP, entrant_setup) || !entrant_setup || !mem::read(setup + SELECTED_LIST, list))
        return;
    std::vector<void *> ptrs;
    auto lists = lists_of(reinterpret_cast<const uint8_t *>(entrant_setup), ptrs);
    logic::ListCars selected = list ? list_cars(reinterpret_cast<void *>(list)) : logic::ListCars{};
    logic::ListCars first = lists.empty() ? logic::ListCars{} : lists[0];
    std::string line = setup_mode + "/" + selected.name + "/" + std::to_string(selected.cars);
    if (line != last_seen && lines.time_trial_list.note())
        swofty::log("[era] Time Trial session loads list %s (%lld cars) of setup mode %s (box pressed: %s)",
                    selected.name.empty() ? "?" : selected.name.c_str(), (long long)selected.cars, setup_mode.c_str(),
                    picker.last_press.empty() ? "none" : picker.last_press.c_str());
    last_seen = line;
    seen.setup_mode = setup_mode;
    seen.list = selected.name;
    note_list(selected.name);
    if (!logic::oversized(selected.cars) && !logic::oversized(first.cars)) {
        time_trial_budget(reinterpret_cast<void *>(ctx), setup);
        return;
    }
    logic::ListCars bad = logic::oversized(selected.cars) ? selected : first;
    std::vector<std::string> prefer{picker.last_press};
    {
        std::lock_guard<std::mutex> b(picker.lock);
        for (const auto &box : picker.boxes)
            if (box.entrant_list == picker.last_press)
                prefer.push_back(logic::list_for(box, true));
    }
    int64_t i = logic::time_trial_loaded(selected, first, lists, prefer);
    auto *esm = reinterpret_cast<uint8_t *>(entrant_setup);
    hold.held = {};
    hold.held.esm = esm;
    if (i >= 0) {
        void *fit = ptrs[size_t(i)];
        ref<void *>(reinterpret_cast<void *>(setup), SELECTED_LIST) = fit;
        seen.list = lists[size_t(i)].name;
        if (logic::oversized(first.cars) && i > 0)
            logic::swap_into_first(hold.held, esm, size_t(i));
    }
    int32_t limit = 0;
    if (mem::read(entrant_setup + ENTRANT_SETUP_MAX_ENTRANTS, limit) && logic::time_trial_limit(limit) != limit) {
        hold.held.limit_was = limit;
        ref<int32_t>(esm, ENTRANT_SETUP_MAX_ENTRANTS) = logic::time_trial_limit(limit);
    }
    hold.holding = hold.held.first || hold.held.limit_was;
    time_trial_budget(reinterpret_cast<void *>(ctx), setup);
    if (lines.time_trial_swap.note())
        swofty::log("[era] %s", logic::time_trial_swap(bad.name, bad.cars, setup_mode, i >= 0 ? lists[size_t(i)].name : "",
                                                       hold.held.limit_was)
                                    .c_str());
}

}

using namespace era_picker;

namespace runtime {

void era_stop_session_load(const std::string &why) { stop_session_load(why); }

void era_session_load()
{
    coop_list_load(swofty_core::apply::moments::session_mode_track().first);
    LoadSeen seen;
    std::set<std::string> room_addons;
    seen.room_set = online_career_room_set(room_addons);
    {
        std::lock_guard<std::mutex> g(hold.lock);
        session_load_held(seen);
    }
    follow_loaded_list(seen);
}

namespace {

struct PointsStore {
    std::mutex lock;
    std::optional<SwoftyPointsSystem> system;
};

PointsStore &points_store()
{
    static PointsStore s;
    return s;
}

void points_set(std::optional<SwoftyPointsSystem> system)
{
    PointsStore &st = points_store();
    std::lock_guard<std::mutex> g(st.lock);
    st.system = system;
}

}

void era_points_capture()
{
    uintptr_t slot = swofty::api ? swofty::api->resolve("g_Game_Manager") : 0, mgr = 0, ctx = 0, holder = 0, setup = 0, mode = 0;
    if (!slot || !mem::read(slot, mgr) || !mgr || !mem::read(mgr + offsetof(swofty::game::GameManager, mode_context), ctx) ||
        !ctx || time_trial(reinterpret_cast<void *>(ctx)) || !mem::read(ctx + MODE_SETUP, holder) || !holder ||
        !mem::read(holder + SETUP_MODES, setup) || !setup || !mem::read(setup + SETUP_GAME_SETUP_MODE, mode) || !mode)
        return points_set(std::nullopt);
    logic::Readable ok = [](const void *p, size_t n) { return mem::readable(p, n); };
    uintptr_t scenarios_slot = swofty::api->resolve("g_Game_Scenarios");
    const uint8_t *scenarios = nullptr, *begin = nullptr, *end = nullptr;
    logic::peek(ok, reinterpret_cast<const void *>(scenarios_slot), 0, scenarios);
    logic::peek(ok, scenarios, logic::SCENARIOS_PRESETS_BEGIN, begin);
    logic::peek(ok, scenarios, logic::SCENARIOS_PRESETS_END, end);
    auto active = logic::active_points(ok, reinterpret_cast<const uint8_t *>(mode), begin, end);
    if (!active)
        return points_set(std::nullopt);
    std::string box;
    {
        std::lock_guard<std::mutex> g(hold.lock);
        if (box_rules.points.wrote(active->race_preset))
            box = box_rules.points.name();
    }
    points_set(logic::points_report(*active, box));
}

void era_points_clear() { points_set(std::nullopt); }

int era_points_system(SwoftyPointsSystem *out)
{
    if (!out)
        return SWOFTY_ASSET_INVALID;
    PointsStore &st = points_store();
    std::lock_guard<std::mutex> g(st.lock);
    if (!st.system)
        return SWOFTY_ASSET_LATE;
    *out = *st.system;
    return SWOFTY_ASSET_OK;
}

bool era_session_unlisted(std::string &list)
{
    std::lock_guard<std::mutex> g(unlisted.lock);
    list = unlisted.list;
    return !list.empty();
}

}

namespace era_picker {

void drop_setup_pointers()
{
    logic::SetupPointers p;
    {
        std::lock_guard<std::mutex> g(hold.lock);
        p.held = hold.holding;
        replay_guard.hold.forget();
        hold.holding = false;
        hold.held = {};
        p.narrowed = picker.narrowed_count;
        picker.narrowed_count = 0;
    }
    p.drs = box_rules.drs.forget();
    box_rules.warmers.forget();
    box_rules.rev_lights.forget();
    box_rules.tyre_change.forget();
    box_rules.time_limits.forget();
    box_rules.weekends.forget();
    box_rules.points.forget();
    box_rules.drs_log.forget();
    box_rules.warmers_log.forget();
    box_rules.rev_lights_log.forget();
    box_rules.points_log.forget();
    box_rules.tyre_change_log.forget();
    box_rules.weekend_log.forget();
    runtime::box_options_forget();
    box_rules.box_options_log.forget();
    box_rules.grid_log.forget();
    box_rules.career_log.forget();
    forget_career_rules();
    runtime::era_points_clear();
    std::string line = logic::availability_drop_line(p);
    if (!line.empty() && !availability_guard.logged_dropped.exchange(true))
        swofty::log("[era] %s", line.c_str());
}

std::string utf8_path(const void *path)
{
    char out[1024] = {};
    if (!path || !mem::readable(path, sizeof(wchar_t)) ||
        !WideCharToMultiByte(CP_UTF8, 0, static_cast<const wchar_t *>(path), -1, out, int(sizeof out) - 1, nullptr, nullptr))
        return {};
    return out;
}

// What StateLoadSession Entering holds, for the replay load line.
void note_replay_session()
{
    uintptr_t holder = 0, setup = 0, begin = 0, end = 0;
    const uintptr_t ctx = mode_context();
    if (!ctx || !mem::read(ctx + MODE_SETUP, holder) || !holder || !mem::read(holder + SETUP_MODES, setup) || !setup ||
        !mem::read(setup + logic::MGR_SESSION_BEGIN, begin) || !mem::read(setup + logic::MGR_SESSION_END, end))
        return;
    int track = -1;
    swofty_core::apply::moments::CareerWeekend weekend;
    if (swofty_core::apply::moments::career_weekend(weekend)) {
        const std::vector<int> tracks = swofty_core::apply::moments::career_round_tracks();
        if (weekend.round && weekend.round <= tracks.size())
            track = tracks[weekend.round - 1];
    }
    std::lock_guard<std::mutex> g(replay_guard.note_lock);
    replay_guard.note.session(track, logic::entrant_count(begin, end), teams_of(begin, end));
    replay_guard.note_pending = true;
}

uint64_t replay_load_entry(void *manager, void *path, uint64_t keep_slot, uint64_t deserialise, void *header, void *info,
                           void *progress)
{
    const bool full = deserialise & 0xff;
    auto &read = runtime::option_condition::replay;
    read.reading += full;
    uint64_t result = 0;
    if (full) {
        replay_guard.room = replay_room(path);
        replay_guard.read_mapped = false;
    }
    {
        ProgressWatch watch(progress, full);
        result = replay_guard.orig(manager, path, keep_slot, deserialise, header, info, progress);
    }
    read.reading -= full;
    if (full && replay_guard.refused && !int(result))
        result = logic::REPLAY_LOAD_CANCELLED;
    {
        std::lock_guard<std::mutex> g(replay_guard.note_lock);
        if (auto line = replay_guard.note.loaded(utf8_path(path), full, int(result)))
            swofty::log("%s", line->c_str());
    }
    const int64_t now = int64_t(GetTickCount64());
    if (full && !int(result))
        read.read_ms = now;
    replay_guard.hold.game_loaded(full, int(result), now);
    return result;
}

void availability_entry(void *self, void *availability)
{
    drop_setup_pointers();
    availability_guard.orig(self, availability);
}

bool on_this_stack(const void *p)
{
    auto tib = reinterpret_cast<NT_TIB *>(NtCurrentTeb());
    auto a = reinterpret_cast<uintptr_t>(p);
    return a >= reinterpret_cast<uintptr_t>(tib->StackLimit) && a < reinterpret_cast<uintptr_t>(tib->StackBase);
}

void *setup_list_entry(void *out, void *allocator)
{
    uintptr_t slot = swofty::api->resolve("g_Ne_DefaultAllocator"), heap = 0;
    if (allocator && on_this_stack(allocator) && slot && mem::read(slot, heap) && heap) {
        if (setup_list_guard.swap_lines.note())
            swofty::log("[era] era press: the game mode's setup mode list grows on the heap, not in the 256-byte "
                        "stack arena that holds 9");
        return setup_list_guard.orig(out, reinterpret_cast<void *>(heap));
    }
    return setup_list_guard.orig(out, allocator);
}

}

namespace runtime {

void era_home_route(bool theatre)
{
    replay_guard.hold.left();
    std::lock_guard<std::mutex> g(replay_guard.note_lock);
    replay_guard.note.route(theatre);
}

void era_replay_read(bool no_cars)
{
    if (!replay_guard.note_pending.load(std::memory_order_relaxed) || option_condition::replay.reading.load() > 0)
        return;
    std::lock_guard<std::mutex> g(replay_guard.note_lock);
    if (auto line = replay_guard.note.read_start(replay_grid::session_vehicles.load(), no_cars)) {
        replay_guard.note_pending = false;
        swofty::log("%s", line->c_str());
    }
}

void era_session_trace(const char *state, int to)
{
    static constexpr const char *STEP[4] = {"None", "Entering", "Updating", "Exiting"};
    if (!state)
        return;
    switch (logic::note_step(state, to)) {
    case logic::NoteStep::session_load:
        note_replay_session();
        break;
    case logic::NoteStep::session_started: {
        std::lock_guard<std::mutex> g(replay_guard.note_lock);
        replay_guard.note.started(replay_grid::session_vehicles.load());
        replay_guard.note_pending = replay_guard.note.pending;
        break;
    }
    case logic::NoteStep::none:
        break;
    }
    if (!logic::trace_flow(state, to))
        return;
    session_trace(std::string(state) + " " + STEP[to & 3], -1);
}

void era_session_unloaded(const char *state, int to)
{
    if (!state || !logic::time_trial_cut_off(state, to))
        return;
    time_trial_guard.budget = -1;
    std::lock_guard<std::mutex> g(hold.lock);
    release_replay_list();
    logic::CutsPutBack r = put_back(true);
    if ((r.put || r.failed) && lines.unload_put_back.note())
        swofty::log("[era] StateUnloadSession Exiting: the lists the Time Trial guards left out are back in %zu entrant "
                    "setup mode(s)%s",
                    r.put, r.failed ? ("; " + std::to_string(r.failed) + " could not be put back").c_str() : "");
}

}
