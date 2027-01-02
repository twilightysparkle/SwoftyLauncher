#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <algorithm>
#include <chrono>
#include <cstring>
#include <memory>
#include <mutex>
#include <optional>
#include <set>
#include <string>
#include <vector>

#include <swofty/game.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <safetyhook.hpp>

#include "core/apply/content/vehicle_override.hpp"
#include "core/apply/moments.hpp"
#include "core/apply/tracks/base.hpp"
#include "core/career/calendar_hash_logic.hpp"
#include "core/career/calendar_needs_logic.hpp"
#include "core/career/slot_data_unpack.hpp"
#include "core/career/slot_weekends_logic.hpp"
#include "core/career/career_entity.hpp"
#include "core/career/career_saves_logic.hpp"
#include "core/career/grid_needs_logic.hpp"
#include "core/career/sponsor_codes_logic.hpp"
#include "core/hooks/core_events.hpp"
#include "core/hooks/hooks.hpp"
#include "core/registry/table.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/guarded_copy.hpp"
#include "core/runtime/os_error_logic.hpp"

// Career saves (since 1.7.0): the career index and the per-career addon data.
//
// The index is $DATA/careers/index.json, the launcher's data folder (state_root; the game's swofty folder
// when the launcher named none), in the career index shape of docs/std/dependencies.md: one record per
// career id with the addons it needs. Fields the launcher or an older core wrote stay as they were. Each
// career's addon data is $DATA/careers/data/<career>/<addon>.json, {"version": n, "data": ...}.
//
// The list follows the game's save slots: at the end of a good profile load, from every mode's slot manager
// (Game_SaveSlotManager_Deserialise), and after each good profile save, from the same managers (save_splice.cpp
// keeps them). A slot the list did not hold is added; a career whose slot is gone is "deleted" when this session
// listed it before and "missing" when it did not. A career's load names it before any career.loaded handler runs
// (saves::current, taking over the record the slot list made for it), the core's career.loaded handler makes or
// refreshes its record, before each profile save career.saving refreshes it, and
// career.saved stamps last_saved. career.missing fires when a list newly marks careers missing. An online career's
// record (online_career_logic.hpp) is not a save slot's: the slot lists leave it alone, and a joiner never writes its data.

namespace {

namespace cs = career::saves;
namespace hk = swofty_core::hooks;
namespace reg = swofty_core::registry;
using swofty::json::Value;

std::mutex mu;
cs::Index index_;
bool index_read = false;
bool listening = false;
std::string current_id;
int64_t played_at_load = 0;
std::set<std::string> present;
std::vector<cs::SlotRead> listed_slots;
std::string last_error;
std::string session_id = std::to_string(
    std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::system_clock::now().time_since_epoch()).count());
std::once_flag started;

struct Described {
    std::string driver, team, label;
    int season = 0, round = 0;
};
Described described;

std::wstring root()
{
    const std::wstring &state = runtime::state_root();
    return state.empty() ? runtime::swofty_root() : state;
}

std::wstring path_of(const std::string &rel)
{
    std::wstring w = root() + runtime::wide(rel);
    for (wchar_t &c : w)
        if (c == L'/')
            c = L'\\';
    return w;
}

void make_dirs(const std::wstring &dir)
{
    for (size_t i = dir.find_first_of(L"\\/", 3); i != std::wstring::npos; i = dir.find_first_of(L"\\/", i + 1))
        CreateDirectoryW(dir.substr(0, i).c_str(), nullptr);
    CreateDirectoryW(dir.c_str(), nullptr);
}

bool put(const std::string &rel, const std::string &text)
{
    std::wstring file = path_of(rel);
    size_t cut = file.find_last_of(L'\\');
    if (cut != std::wstring::npos)
        make_dirs(file.substr(0, cut));
    return runtime::write_file(file, text);
}

int64_t now_ms()
{
    return std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::system_clock::now().time_since_epoch()).count();
}

void read_index_locked()
{
    if (index_read)
        return;
    index_read = true;
    std::string text = runtime::read_file(path_of("careers/index.json"), size_t(32) << 20);
    if (!index_.load(text)) {
        swofty::log("[saves] careers/index.json is not a career index; starting a new one (the old file is kept as "
                    "index.bad.json)");
        put("careers/index.bad.json", text);
        index_.load("");
    }
}

void log_write_failure(const std::string &rel, const std::string &reason)
{
    swofty::log("[saves] could not write %s%s", rel.c_str(), runtime::os_error::suffix(reason).c_str());
    std::string space = runtime::os_error::first_free_space_line(std::filesystem::path(path_of("careers")));
    if (!space.empty())
        swofty::log("[saves] %s", space.c_str());
}

bool flush_locked()
{
    read_index_locked();
    runtime::os_error::last_write().clear();
    if (!put("careers/index.json", index_.to_json())) {
        if (last_error.empty())
            log_write_failure("careers/index.json", runtime::os_error::last_write());
        last_error = "write";
        return false;
    }
    last_error.clear();
    return true;
}

std::string owner_of(const std::string &data_group)
{
    if (data_group.empty())
        return {};
    std::string owner = runtime::career_content_owner(data_group);
    if (owner.empty()) {
        reg::Store &st = reg::store();
        for (auto &id : st.list("career.mode", "")) {
            reg::Record r = st.get("career.mode", id);
            if (r.status == reg::Status::ok && r.value["data_group"].as_string() == data_group &&
                r.value["kind"].as_string() != "online_career") {
                owner = id.substr(0, id.find('/'));
                break;
            }
        }
    }
    return owner == "game" || owner == "swofty.core" ? std::string() : owner;
}

std::string content_of(const std::string &data_group, std::vector<cs::Need> &needs)
{
    reg::Store &st = reg::store();
    for (auto &id : st.list("career.content", "")) {
        reg::Record r = st.get("career.content", id);
        if (r.status != reg::Status::ok || r.value["data_group"].as_string() != data_group)
            continue;
        if (const swofty::json::Array *list = r.value["needs"].if_array())
            for (const Value &n : *list)
                if (cs::addon_id(n["id"].as_string()))
                    needs.push_back({std::string(n["id"].as_string()), std::string(n["range"].as_string()),
                                     std::string(n["why"].as_string())});
        return id;
    }
    return {};
}

struct CalendarOwners {
    bool activities_read = false, tracks_read = false;
    std::set<std::string> activities, tracks, active;
};

bool calendar_needs_off()
{
    static const bool off = [] {
        char v[8] = {};
        DWORD n = GetEnvironmentVariableA("SWOFTY_CAREER_CALENDAR_NEEDS", v, sizeof v);
        return n == 1 && v[0] == '0';
    }();
    return off;
}

// A room's guest reads the game with the host's row ids, which this install's row-ids.json does not name.
bool host_row_ids()
{
    namespace moments = swofty_core::apply::moments;
    return runtime::online_career_guest() ||
           (moments::room_boot() && !runtime::read_file(runtime::swofty_root() + L"room_stat_ids.json", size_t(4) << 20).empty());
}

std::optional<int64_t> live_weekend_id(const std::string &label)
{
    const SwoftyDb *db = runtime::db_table();
    SwoftyDbCursor row{};
    SwoftyDbValue v{};
    if (db->row(career::calendar_needs::ACTIVITY_ROWS.data(), label.c_str(), &row) != SWOFTY_ASSET_OK ||
        db->cell(&row, "stat_id", &v) != SWOFTY_ASSET_OK)
        return std::nullopt;
    return v.i;
}

CalendarOwners calendar_owners()
{
    namespace cn = career::calendar_needs;
    namespace moments = swofty_core::apply::moments;
    namespace tracks = swofty_core::apply::tracks;
    CalendarOwners out;
    if (calendar_needs_off() || host_row_ids())
        return out;
    const SwoftyCareer *api = runtime::career_table();
    uintptr_t schedule = api && api->component ? reinterpret_cast<uintptr_t>(api->component("ScheduleComponent")) : 0;
    swofty::mem::Trust trust(runtime::HEAP_TRUST_MS);
    auto read_weekends = cn::weekend_ids(schedule, [](uintptr_t at, auto &v) { return runtime::guarded_copy(at, v); });
    if (!read_weekends) {
        static std::once_flag once;
        std::call_once(once, [] { swofty::log("[saves] the career's calendar did not read; its needs stay as they were"); });
        return out;
    }
    const std::set<uint16_t> &weekends = *read_weekends;
    std::vector<int> rounds = moments::career_round_tracks();
    if (weekends.empty() && rounds.empty())
        return out;
    cn::Session session = cn::session_of(runtime::settings_json_text());
    std::string row_ids = moments::registry_file("row-ids.json");
    out.active = session.active;
    if (auto owners = cn::row_owners(row_ids, session.profile, cn::ACTIVITY_ROWS);
        owners && !weekends.empty() && runtime::db_table()->available()) {
        out.activities_read = cn::may_remove(weekends.size(), rounds.size());
        for (uint16_t id : weekends)
            cn::add_row_owners(out.activities, *owners, id, session.active, live_weekend_id);
    }
    const tracks::Base &base = tracks::base();
    if (base.ready && !rounds.empty()) {
        auto read = cn::row_owners(row_ids, session.profile, cn::TRACK_ROWS);
        out.tracks_read = read.has_value();
        cn::Owners owners = read.value_or(cn::Owners{});
        for (int id : rounds) {
            const tracks::BaseTrack *t = base.by_stat_id(id);
            if (t && t->kind != tracks::Kind::stock && cn::addon_owner(t->addon))
                out.tracks.insert(t->addon);
            else
                cn::add_owners(out.tracks, owners, id, session.active);
        }
    }
    return out;
}

// The addons of the drivers on the grid of the career just loaded. Nothing leaves the career's list as it was.
std::optional<std::set<std::string>> grid_owners(const std::string &career)
{
    namespace cn = career::calendar_needs;
    namespace gn = career::grid_needs;
    namespace g = swofty::game;
    namespace moments = swofty_core::apply::moments;
    static const bool off = [] {
        char v[8] = {};
        DWORD n = GetEnvironmentVariableA("SWOFTY_CAREER_GRID_NEEDS", v, sizeof v);
        return n == 1 && v[0] == '0';
    }();
    if (off || host_row_ids())
        return std::nullopt;
    const SwoftyCareer *api = runtime::career_table();
    uintptr_t entity = api && api->entity ? reinterpret_cast<uintptr_t>(api->entity()) : 0;
    const gn::Entrants entrants{offsetof(g::CareerEntity, entrants_begin), offsetof(g::CareerEntity, entrants_end),
                                sizeof(g::EntrantRecord), offsetof(g::EntrantRecord, id_lo),
                                offsetof(g::EntrantRecord, vehicle_ref)};
    swofty::mem::Trust trust(runtime::HEAP_TRUST_MS);
    const auto grid = gn::drivers(entity, entrants, [](uintptr_t at, auto &v) { return runtime::guarded_copy(at, v); });
    const std::string ids_json = moments::registry_file("ids.json");
    const cn::Session session = cn::session_of(runtime::settings_json_text());
    const std::string row_ids = moments::registry_file("row-ids.json");
    const auto rows =
        row_ids.empty() ? std::optional<cn::Owners>(cn::Owners{}) : cn::row_owners(row_ids, session.profile, gn::ROWS);
    if (!grid || !session.read || ids_json.empty() || !rows) {
        swofty::log("[saves] the career's grid drivers or their ids did not read; their addons stay as they were");
        return std::nullopt;
    }
    return gn::addons(*grid, gn::registry_owners(ids_json, career), *rows, session.active);
}

// The sponsors of the career just loaded, one log line either way. False leaves the career's list as it was.
bool loaded_sponsors(career::sponsor_codes::Codes &out)
{
    namespace sc = career::sponsor_codes;
    namespace g = swofty::game;
    static_assert(offsetof(g::CareerSponsorsComponent, teams_begin) == sc::TEAMS &&
                  sizeof(g::SponsorTeamRecord) == sc::TEAM_SIZE && offsetof(g::SponsorTeamRecord, team) == sc::TEAM_KEY &&
                  offsetof(g::SponsorTeamRecord, sponsors_begin) == sc::RECORDS && sizeof(g::SponsorEntry) == sc::RECORD_SIZE &&
                  offsetof(g::SponsorEntry, name) == sc::RECORD_CODE);
    static const bool off = [] {
        char v[8] = {};
        DWORD n = GetEnvironmentVariableA("SWOFTY_CAREER_SPONSOR_NEEDS", v, sizeof v);
        return n == 1 && v[0] == '0';
    }();
    if (off) {
        swofty::log("[saves] career sponsors not read: SWOFTY_CAREER_SPONSOR_NEEDS=0");
        return false;
    }
    const sc::Entrants entrants{offsetof(g::CareerEntity, entrants_begin), offsetof(g::CareerEntity, entrants_end),
                                sizeof(g::EntrantRecord), offsetof(g::EntrantRecord, ordinal_flags),
                                offsetof(g::EntrantRecord, team_stat_id)};
    const SwoftyCareer *api = runtime::career_table();
    uintptr_t component = api && api->component ? reinterpret_cast<uintptr_t>(api->component("CareerSponsorsComponent")) : 0;
    uintptr_t entity = api && api->entity ? reinterpret_cast<uintptr_t>(api->entity()) : 0;
    const char *why =
        sc::walk(entity, component, entrants, [](uintptr_t at, auto &v) { return runtime::guarded_copy(at, v); }, out);
    if (why)
        swofty::log("[saves] career sponsors not read: %s", why);
    else
        swofty::log("[saves] career sponsors: the team has %zu of the %zu the game defines", out.recorded.size(),
                    out.defined.size());
    return !why;
}

void log_dropped_needs(const std::vector<std::string> &addons, std::string_view why)
{
    for (const std::string &a : addons)
        swofty::log("[saves] career %s no longer needs %s: %s", current_id.c_str(), a.c_str(), why.data());
}

void calendar_needs_locked(const CalendarOwners &c)
{
    if (current_id.empty())
        return;
    for (bool track : {false, true}) {
        std::string_view why = track ? cs::CALENDAR_TRACK_WHY : cs::CALENDAR_WHY;
        cs::NeedChange change = index_.calendar_needs(current_id, why, track ? c.tracks_read : c.activities_read,
                                                      track ? c.tracks : c.activities, c.active);
        for (const std::string &a : change.added)
            swofty::log("[saves] career %s needs %s: %s", current_id.c_str(), a.c_str(), why.data());
        log_dropped_needs(change.removed, why);
    }
}

void refresh_locked(const hk::Facts &f)
{
    if (current_id.empty())
        return;
    const std::string &id = current_id;
    std::string group = f.career ? f.career->data_group : std::string();
    index_.set_text(id, "mode", f.mode);
    index_.set_text(id, "content", group);
    std::vector<cs::Need> needs;
    std::string record = content_of(group, needs);
    index_.set_text(id, "content_record", record);
    std::string owner = owner_of(group);
    if (!owner.empty())
        index_.need(id, {owner, "", record.empty() ? "its career mode" : "career content " + group});
    for (auto &n : needs)
        index_.need(id, n);
    const auto [driver, team] = cs::who_of(described.driver, described.team, f.player ? &*f.player : nullptr);
    index_.set_text(id, "driver", driver);
    index_.set_text(id, "team", team);
    int season = described.season ? described.season : (f.career ? f.career->year : 0);
    int round = described.round ? described.round : (f.career ? f.career->round : 0);
    if (season) {
        index_.set_int(id, "season", season);
        index_.set_int(id, "season_index",
                       !described.season && f.career && f.career->year_index >= 0 ? f.career->year_index + 1 : 0);
    }
    if (round)
        index_.set_int(id, "round", round);
    if (uint32_t look = 0; career::game::player_look(look))
        index_.set_look(id, look);
    std::string label = described.label.empty() ? cs::label_of(group, driver, team, season) : described.label;
    index_.set_text(id, "label", label);
    index_.touch(id)["status"] = Value(cs::STATUS_PRESENT);
    present.insert(id);
}

std::shared_ptr<const hk::Facts> facts_now() { return hk::core().current(); }

void name_locked(const std::string &id)
{
    read_index_locked();
    current_id = id;
    described = {};
    played_at_load = 0;
    if (index_.adopt(current_id))
        swofty::log("[saves] career %s was listed from the save slots; its record now carries this id", current_id.c_str());
}

// The game makes each saved activity from the stat id and number its save holds (the only caller is the schedule
// component's load); they are noted here as read, before the game looks either of them up.
const runtime::Sig S_SAVED_ACTIVITY{
    "Career_Unk_14128e5f0",
    "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 58 66 44 89 44 24 2E 88 54 24 2D 48 89 CE 44 8B AC 24 C8 00 00 00", 0x128e5f0};
constexpr uintptr_t SAVED_NUMBER = 0x30;

std::mutex saved_mu;

career::calendar_hash::Saved &saved_activities()
{
    static career::calendar_hash::Saved saved;
    return saved;
}

safetyhook::MidHook h_saved_activity;

void saved_activity(safetyhook::Context &c)
{
    const uint16_t stat = uint16_t(c.r9);
    uint32_t number = 0;
    if (stat == 0xffff || !swofty::mem::read(c.rsp + SAVED_NUMBER, number))
        return;
    std::lock_guard<std::mutex> g(saved_mu);
    if (saved_activities().size() < career::calendar_hash::MAX_SAVED)
        saved_activities().emplace(stat, number);
}

void watch_saved_activities()
{
    if (calendar_needs_off() || !runtime::verified_build())
        return;
    const uintptr_t at = runtime::find(S_SAVED_ACTIVITY, "saves", "saves");
    if (!at)
        return;
    auto hook = safetyhook::MidHook::create(reinterpret_cast<void *>(at), saved_activity);
    if (hook)
        h_saved_activity = std::move(*hook);
    else
        swofty::log("[saves] calendar hash check: the hook failed");
}

career::calendar_hash::Rows weekend_rows()
{
    career::calendar_hash::Rows rows;
    const SwoftyDb *db = runtime::db_table();
    const std::string table = "schedule.activities.";
    int64_t count = 0;
    if (!db->available() || db->int_at((table + "_activity_race_weekend_instancecount_").c_str(), &count) != SWOFTY_ASSET_OK ||
        count <= 0 || count > 8192)
        return rows;
    for (int64_t i = 0; i < count; ++i) {
        const std::string row = table + "activity_race_weekend_" + std::to_string(i);
        int64_t stat = -1;
        const char *label = nullptr;
        if (db->int_at((row + ".stat_id").c_str(), &stat) == SWOFTY_ASSET_OK && stat >= 0 && stat < 0xffff &&
            db->string_at((row + "._metadata_").c_str(), &label) == SWOFTY_ASSET_OK && label)
            rows[uint16_t(stat)].emplace_back(label);
    }
    return rows;
}

// One line per career load that read activities from a save.
void log_saved_numbers()
{
    career::calendar_hash::Saved saved;
    {
        std::lock_guard<std::mutex> g(saved_mu);
        saved.swap(saved_activities());
    }
    if (saved.empty())
        return;
    const SwoftyCareer *api = runtime::career_table();
    uintptr_t schedule = api && api->component ? reinterpret_cast<uintptr_t>(api->component("ScheduleComponent")) : 0;
    swofty::mem::Trust trust(runtime::HEAP_TRUST_MS);
    std::set<uint32_t> numbers;
    auto read = [](uintptr_t at, auto &v) { return runtime::guarded_copy(at, v); };
    const career::calendar_hash::Rows rows = weekend_rows();
    if (!schedule || rows.empty() || !career::calendar_needs::weekend_ids(schedule, read, &numbers))
        return;
    const career::calendar_hash::Result r = career::calendar_hash::compare(saved, numbers, rows);
    swofty::log("[saves] calendar hash check: %zu race weekend(s) as saved: %zu with the hash of the live row's label, %zu "
                "with another, %zu with no live row; %zu on the calendars are no saved number%s",
                r.weekends, r.equal, r.differ, r.no_row, r.not_saved, r.differing.c_str());
}

std::mutex slot_weekends_mu;

void note_slot_weekends(const std::vector<cs::SlotRead> &slots, bool at_load)
{
    namespace sw = career::slot_weekends;
    if (calendar_needs_off() || !runtime::verified_build() || host_row_ids())
        return;
    std::lock_guard<std::mutex> g(slot_weekends_mu);
    const auto started = std::chrono::steady_clock::now();
    const sw::Keys keys = sw::keys_of(weekend_rows());
    if (keys.empty())
        return;
    std::vector<sw::Slot> read;
    std::vector<uint8_t> bytes;
    static sw::Counts counts;
    const size_t walked = counts.walked;
    for (const cs::SlotRead &s : slots) {
        if (!cs::career_slot(s) || !s.data || !s.data_size || s.data_size > sw::MAX_DATA)
            continue;
        const std::string key = cs::slot_key(s.id, s.guid);
        char where[160];
        snprintf(where, sizeof where, "%.64s slot id %llu key %s, round %u", s.container.c_str(), (unsigned long long)s.id,
                 key.c_str(), s.weekend == cs::NO_INDEX ? 0u : unsigned(s.weekend) + 1);
        bytes.resize(size_t(s.data_size));
        std::optional<size_t> count;
        std::string unread = "not copied";
        if (runtime::guarded_copy_bytes(uintptr_t(s.data), bytes.data(), bytes.size())) {
            count = counts.of(s.container + "/" + key, bytes.data(), bytes.size(), keys, career::slot_data::unpack);
            unread = count ? std::string() : sw::head(bytes.data(), bytes.size());
        }
        read.push_back({s.container + "/" + key, where, count, unread});
    }
    const double ms = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - started).count();
    static bool timed = false;
    if (!at_load && sw::say_time(ms, timed))
        swofty::log("[saves] career dates: the count at this profile save took %.1f ms (%zu career slot(s), %zu read again)", ms,
                    read.size(), counts.walked - walked);
    static sw::Tracker tracker;
    for (const std::string &line : tracker.note(read, at_load))
        swofty::log("%s", line.c_str());
}

int on_loaded(void *, SwoftyHookCall *)
{
    auto f = facts_now();
    if (!f || !f->career || f->career->id.empty())
        return 0;
    CalendarOwners owners = calendar_owners();
    log_saved_numbers();
    const auto grid = grid_owners(f->career->id);
    career::sponsor_codes::Codes codes;
    const bool sponsors = loaded_sponsors(codes);
    std::lock_guard<std::mutex> g(mu);
    if (current_id != f->career->id)
        name_locked(f->career->id);
    refresh_locked(*f);
    played_at_load = index_.last_played(current_id);
    calendar_needs_locked(owners);
    if (grid) {
        index_.grid(current_id, *grid);
        std::string names;
        for (const std::string &a : *grid)
            names += (names.empty() ? "" : ", ") + a;
        swofty::log("[saves] career %s has grid drivers from %s", current_id.c_str(), names.empty() ? "no addon" : names.c_str());
    }
    if (sponsors)
        index_.sponsors(current_id, codes.recorded, codes.defined);
    if (flush_locked())
        swofty::log("[saves] career %s is in the career index (%zu career(s))", current_id.c_str(), index_.size());
    return 0;
}

int on_unloaded(void *, SwoftyHookCall *)
{
    {
        std::lock_guard<std::mutex> g(saved_mu);
        saved_activities().clear();
    }
    std::lock_guard<std::mutex> g(mu);
    current_id.clear();
    described = {};
    played_at_load = 0;
    return 0;
}

void start()
{
    std::call_once(started, [] {
        {
            std::lock_guard<std::mutex> g(mu);
            listening = true;
        }
        uint32_t token = 0;
        hk::core().attach("swofty.core", "career.loaded", SWOFTY_PHASE_AFTER, 900000, "", on_loaded, nullptr, &token);
        hk::core().attach("swofty.core", "career.unloaded", SWOFTY_PHASE_AFTER, 900000, "", on_unloaded, nullptr, &token);
        watch_saved_activities();
    });
}

int copy_out(const std::string &text, char *out, size_t cap, size_t *len)
{
    if (len)
        *len = text.size();
    if (!out || cap < text.size() + 1)
        return SWOFTY_TOO_SMALL;
    std::memcpy(out, text.data(), text.size());
    out[text.size()] = 0;
    return SWOFTY_ASSET_OK;
}

int api_available(void) { return 1; }

int api_index(char *json, size_t cap, size_t *len)
{
    std::lock_guard<std::mutex> g(mu);
    read_index_locked();
    return copy_out(index_.to_json(), json, cap, len);
}

int api_current(char *id, size_t cap, size_t *len)
{
    std::lock_guard<std::mutex> g(mu);
    if (current_id.empty())
        return SWOFTY_ASSET_LATE;
    return copy_out(current_id, id, cap, len);
}

int api_missing(char *json, size_t cap, size_t *len)
{
    std::lock_guard<std::mutex> g(mu);
    read_index_locked();
    return copy_out(index_.only_json(index_.missing_ids()), json, cap, len);
}

int api_describe(SwoftyText request)
{
    swofty::json::Error e;
    Value v = swofty::json::parse(std::string_view(request.data, request.size), &e);
    if (!e.ok() || !v.is_object())
        return SWOFTY_ASSET_INVALID;
    std::lock_guard<std::mutex> g(mu);
    if (current_id.empty())
        return SWOFTY_ASSET_LATE;
    if (v.contains("driver"))
        described.driver = std::string(v["driver"].as_string());
    if (v.contains("team"))
        described.team = std::string(v["team"].as_string());
    if (v.contains("label"))
        described.label = std::string(v["label"].as_string());
    if (v.contains("season"))
        described.season = int(v["season"].as_int());
    if (v.contains("round"))
        described.round = int(v["round"].as_int());
    if (auto f = facts_now())
        refresh_locked(*f);
    return SWOFTY_ASSET_OK;
}

int api_need(const char *addon, const char *range, const char *why)
{
    if (!addon || !cs::addon_id(addon))
        return SWOFTY_ASSET_INVALID;
    std::lock_guard<std::mutex> g(mu);
    if (current_id.empty())
        return SWOFTY_ASSET_LATE;
    read_index_locked();
    index_.need(current_id, {addon, range ? range : "", why ? why : ""});
    return SWOFTY_ASSET_OK;
}

bool data_args(const char *career, const char *addon) { return career && addon && cs::plain_id(career) && cs::addon_id(addon); }

std::vector<std::string> ids_for(const char *career)
{
    std::lock_guard<std::mutex> g(mu);
    read_index_locked();
    return index_.ids_of(career);
}

int api_data_get(const char *career, const char *addon, char *json, size_t cap, size_t *len, uint32_t *version)
{
    if (!data_args(career, addon))
        return SWOFTY_ASSET_INVALID;
    for (const std::string &id : ids_for(career)) {
        if (!cs::plain_id(id))
            continue;
        std::string text = runtime::read_file(path_of(cs::data_file(id, addon)), cs::MAX_DATA + 1024);
        uint32_t v = 0;
        std::string value;
        if (text.empty() || !cs::unwrap_data(text, v, value))
            continue;
        if (version)
            *version = v;
        return copy_out(value, json, cap, len);
    }
    return SWOFTY_ASSET_INVALID;
}

int api_data_set(const char *career, const char *addon, uint32_t version, SwoftyText json)
{
    if (!data_args(career, addon) || json.size > cs::MAX_DATA)
        return SWOFTY_ASSET_INVALID;
    swofty::json::Error e;
    Value v = swofty::json::parse(std::string_view(json.data, json.size), &e);
    if (!e.ok())
        return SWOFTY_ASSET_INVALID;
    std::string id = ids_for(career).front();
    if (!runtime::online_career_may_write(id, addon))
        return SWOFTY_REFUSED;
    {
        std::lock_guard<std::mutex> g(mu);
        read_index_locked();
        if (!index_.knows(id))
            return SWOFTY_REFUSED;
    }
    return put(cs::data_file(id, addon), cs::wrap_data(version, v)) ? SWOFTY_ASSET_OK : SWOFTY_ASSET_UNAVAILABLE;
}

int api_data_remove(const char *career, const char *addon)
{
    if (!data_args(career, addon))
        return SWOFTY_ASSET_INVALID;
    std::vector<std::string> ids = ids_for(career);
    if (!runtime::online_career_may_write(ids.front(), addon))
        return SWOFTY_REFUSED;
    for (const std::string &id : ids)
        if (cs::plain_id(id))
            DeleteFileW(path_of(cs::data_file(id, addon)).c_str());
    return SWOFTY_ASSET_OK;
}

std::vector<std::string> data_addons(const std::vector<std::string> &ids)
{
    std::vector<std::string> out;
    for (const std::string &id : ids) {
        if (!cs::plain_id(id))
            continue;
        WIN32_FIND_DATAW fd;
        HANDLE h = FindFirstFileW((path_of(cs::data_dir(id)) + L"\\*.json").c_str(), &fd);
        if (h == INVALID_HANDLE_VALUE)
            continue;
        do {
            std::string addon =
                fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY ? std::string() : cs::addon_of_file(runtime::narrow(fd.cFileName));
            if (!addon.empty() && std::find(out.begin(), out.end(), addon) == out.end())
                out.push_back(addon);
        } while (FindNextFileW(h, &fd));
        FindClose(h);
    }
    std::sort(out.begin(), out.end());
    return out;
}

bool read_data(const std::vector<std::string> &ids, const std::string &addon, cs::AddonData &out)
{
    for (const std::string &id : ids) {
        if (!cs::plain_id(id))
            continue;
        std::string text = runtime::read_file(path_of(cs::data_file(id, addon)), cs::MAX_DATA + 1024);
        uint32_t v = 0;
        std::string value;
        if (text.empty() || !cs::unwrap_data(text, v, value))
            continue;
        out = {addon, v, swofty::json::parse(value)};
        return true;
    }
    return false;
}

int api_data_list(const char *career, char *json, size_t cap, size_t *len)
{
    if (!career || !cs::plain_id(career))
        return SWOFTY_ASSET_INVALID;
    Value list = Value::array();
    for (const std::string &a : data_addons(ids_for(career)))
        list.push_back(Value(a));
    return copy_out(swofty::json::dump(list), json, cap, len);
}

int api_data_export(const char *career, char *json, size_t cap, size_t *len)
{
    if (!career || !cs::plain_id(career))
        return SWOFTY_ASSET_INVALID;
    std::vector<std::string> ids = ids_for(career);
    std::vector<cs::AddonData> list;
    for (const std::string &a : data_addons(ids))
        if (cs::AddonData d; read_data(ids, a, d))
            list.push_back(std::move(d));
    return copy_out(cs::export_json(list), json, cap, len);
}

int api_data_import(const char *career, SwoftyText json, uint32_t flags)
{
    if (!career || !cs::plain_id(career) || (!json.data && json.size))
        return SWOFTY_ASSET_INVALID;
    std::vector<cs::AddonData> list;
    std::string why;
    if (!cs::import_entries(std::string_view(json.data ? json.data : "", json.size), list, why)) {
        swofty::log("[saves] data_import for career %s: %s; nothing written", career, why.c_str());
        return SWOFTY_ASSET_INVALID;
    }
    std::vector<std::string> ids = ids_for(career);
    if (!runtime::online_career_may_write(ids.front(), list.empty() ? "data_import" : list.front().addon.c_str()))
        return SWOFTY_REFUSED;
    {
        std::lock_guard<std::mutex> g(mu);
        read_index_locked();
        if (!index_.knows(ids.front()))
            return SWOFTY_REFUSED;
    }
    bool ok = true;
    std::set<std::string> named;
    for (const cs::AddonData &a : list) {
        named.insert(a.addon);
        ok = put(cs::data_file(ids.front(), a.addon), cs::wrap_data(a.version, a.data)) && ok;
    }
    if (flags & SWOFTY_CAREER_DATA_REPLACE)
        for (const std::string &a : data_addons(ids))
            if (!named.count(a))
                for (const std::string &id : ids)
                    if (cs::plain_id(id))
                        DeleteFileW(path_of(cs::data_file(id, a)).c_str());
    return ok ? SWOFTY_ASSET_OK : SWOFTY_ASSET_UNAVAILABLE;
}

const SwoftyCareerSaves table = {SWOFTY_CAREER_SAVES_VERSION,
                                 api_available,
                                 api_index,
                                 api_current,
                                 api_describe,
                                 api_need,
                                 api_data_get,
                                 api_data_set,
                                 api_data_remove,
                                 api_missing,
                                 api_data_list,
                                 api_data_export,
                                 api_data_import};

}

namespace runtime {

void career_saves_start() { start(); }

std::string game_language()
{
    const SwoftyLang *lang = lang_table();
    char code[16] = {};
    size_t n = 0;
    return lang && lang->language && lang->language(code, sizeof code, &n) == SWOFTY_ASSET_OK ? code : "";
}

void career_saves_loaded(const std::string &id)
{
    std::lock_guard<std::mutex> g(mu);
    if (listening && !id.empty())
        name_locked(id);
}

void career_saves_saving()
{
    swofty_core::apply::content::vehicle_override_saving();
    hk::events::career_saving();
    // No calendar read here: saves run on worker threads, one after another, while the game changes its calendar.
    std::lock_guard<std::mutex> g(mu);
    if (current_id.empty())
        return;
    read_index_locked();
    if (auto f = facts_now())
        refresh_locked(*f);
    flush_locked();
}

void career_saves_listed(const std::vector<career::saves::SlotRead> &slots, bool complete, bool at_load)
{
    note_slot_weekends(slots, at_load);
    cs::ListResult r;
    {
        std::lock_guard<std::mutex> g(mu);
        read_index_locked();
        if (!slots.empty())
            listed_slots = slots;
        cs::ListContext ctx;
        ctx.session = session_id;
        ctx.current = current_id;
        ctx.now_ms = now_ms();
        ctx.complete = complete;
        ctx.at_load = at_load;
        r = index_.apply_list(slots, ctx);
        for (auto &id : r.added)
            swofty::log("[saves] career %s is in the game's save slots and was not in the career list", id.c_str());
        for (auto &id : r.back)
            swofty::log("[saves] career %s is in the game's save slots again", id.c_str());
        for (auto &id : r.deleted)
            swofty::log("[saves] career %s was deleted in game (its save slot is gone)", id.c_str());
        for (auto &id : r.missing)
            swofty::log("[saves] career %s is in the career list and the %s did not find it", id.c_str(),
                        at_load ? "profile load" : "profile save");
        if (r.healed)
            swofty::log("[saves] %zu career(s) listed from the save slots took over the record of their provisional id",
                        r.healed);
        if (r.changed || at_load || !slots.empty())
            flush_locked();
    }
    if (!r.missing.empty())
        hk::events::career_missing();
}

std::string career_saves_slot_key(uint64_t slot_id, bool my_team)
{
    std::lock_guard<std::mutex> g(mu);
    return cs::slot_key_of(listed_slots, slot_id, my_team);
}

std::vector<career::saves::SlotRead> career_listed_slots()
{
    std::lock_guard<std::mutex> g(mu);
    return listed_slots;
}

void career_saves_renamed(const std::string &from, const std::string &to)
{
    std::lock_guard<std::mutex> g(mu);
    read_index_locked();
    bool moved = index_.promote(from, to);
    if (current_id == from)
        current_id = to;
    if (moved) {
        swofty::log("[saves] career %s is now %s in the career index (its save slot was read at the first save)", from.c_str(),
                    to.c_str());
        flush_locked();
    }
}

void career_saves_season_reported(const std::string &career, int index, int year)
{
    std::lock_guard<std::mutex> g(mu);
    read_index_locked();
    if (index_.season_reported(career, index, year))
        flush_locked();
}

int career_saves_season_year(const std::string &career, int index)
{
    std::lock_guard<std::mutex> g(mu);
    read_index_locked();
    return index_.season_year(career, index);
}

void career_saves_known(const std::string &career)
{
    std::lock_guard<std::mutex> g(mu);
    read_index_locked();
    if (index_.knows(career))
        return;
    index_.touch(career);
    flush_locked();
}

std::string career_saves_id_for_slot(const std::string &key)
{
    std::lock_guard<std::mutex> g(mu);
    read_index_locked();
    return index_.career_for_slot(key);
}

std::string career_saves_content_for_slot(const std::string &key)
{
    std::lock_guard<std::mutex> g(mu);
    read_index_locked();
    return index_.content_for_slot(key);
}

void career_saves_saved()
{
    const career::calendar_needs::Session session = career::calendar_needs::session_of(runtime::settings_json_text());
    const bool session_known = session.read && !calendar_needs_off() && !host_row_ids();
    {
        std::lock_guard<std::mutex> g(mu);
        if (!current_id.empty()) {
            read_index_locked();
            index_.saved(current_id, now_ms());
            if (session_known)
                log_dropped_needs(index_.calendar_saved_without(current_id, played_at_load, session.active), cs::CALENDAR_WHY);
            flush_locked();
        }
    }
    swofty_core::apply::content::vehicle_override_saved();
    hk::events::career_saved();
}

}

extern "C" __declspec(dllexport) const SwoftyCareerSaves *SwoftyCoreCareerSaves(void) { return &table; }
