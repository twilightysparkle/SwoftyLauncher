#include "core/apply/content/appliers.hpp"

#include "core/apply/applier.hpp"
#include "core/assets/entitlements_logic.hpp"
#include "core/apply/database.hpp"
#include "core/apply/files_api.hpp"
#include "core/apply/ids.hpp"
#include "core/apply/moments.hpp"
#include "core/apply/scheduler.hpp"
#include "core/apply/content/boot.hpp"
#include "core/apply/content/boot_ahead.hpp"
#include "core/apply/content/cached_archives.hpp"
#include "core/apply/content/career_rules.hpp"
#include "core/apply/content/garage_build.hpp"
#include "core/apply/content/grid_rules.hpp"
#include "core/apply/content/gvdb.hpp"
#include "core/apply/content/logos.hpp"
#include "core/apply/content/option_tags.hpp"
#include "core/apply/content/race_fuel.hpp"
#include "core/apply/content/slices.hpp"
#include "core/apply/content/rev_lights.hpp"
#include "core/apply/content/quali_tyres.hpp"
#include "core/apply/content/teams.hpp"
#include "core/apply/content/box_options.hpp"
#include "core/apply/content/tyre_change.hpp"
#include "core/apply/content/tyre_warmers.hpp"
#include "core/apply/content/vehicle_override.hpp"
#include "core/apply/content/weekend.hpp"
#include "core/apply/tracks/boot.hpp"
#include "core/apply/tracks/box.hpp"
#include "core/career/ops/teams_plan.hpp"
#include "core/registry/older.hpp"
#include "core/registry/table.hpp"

#include "core/diagnostics/steps.hpp"
#include "core/runtime/runtime.hpp"
#include "core/runtime/write_behind.hpp"

#include <swofty/mixin.hpp>

#include <algorithm>
#include <condition_variable>
#include <ctime>
#include <filesystem>
#include <map>
#include <memory>
#include <mutex>
#include <set>
#include <thread>
#include <unordered_map>

// The core's appliers for the content registries. At boot, inside the game database load, the engine sound,
// vehicle package, vehicle and package records become database rows: each is lowered to operations and run through
// the row engine (rows.hpp) over the database the game loaded (the database file in the game folder under the older
// addons' edits), and every record it writes is staged for gamedb.cpp, which applies them per addon in load order.
// Before the load, the same expansion without stat ids counts the new keys for the value map's size. Stat ids:
// explicit ones are pinned in the install's store, "auto" ones are allocated from the pools scan_pools finds, and a
// record whose id a row of the loaded database already holds takes the next free id (settle_ids). An
// addon whose new keys don't fit the room left is left out whole before anything is staged, so the rows of the
// addons after it stay contiguous. Era boxes go into the core's era picker at the window stage.

namespace swofty_core::apply::content {

namespace {

std::recursive_mutex mu;

std::mutex drs_mu;
std::map<std::string, DrsGroup> drs_groups;

// Boxes with more teams than their world has garages get a world of their own (box_world.hpp) unless
// SWOFTY_BOX_WORLDS=0.
bool box_worlds_on()
{
    char v[8] = {};
    DWORD n = GetEnvironmentVariableA(box_world::ENV, v, sizeof v);
    return box_world::enabled(n && n < sizeof v ? std::string_view(v, n) : std::string_view());
}

// Boxes whose content.package names a world get it (box_world.hpp, choose_named) only with SWOFTY_BOX_OWN_WORLDS=1.
bool own_worlds_on()
{
    char v[8] = {};
    DWORD n = GetEnvironmentVariableA(box_world::OWN_ENV, v, sizeof v);
    return box_world::own_enabled(n && n < sizeof v ? std::string_view(v, n) : std::string_view());
}

// The track folders under the game's 2025_asset_groups/environment_package/tracks that hold <code>/wep/<code>_<name>.erp,
// read once per name; a folder the core cannot list gives an empty list (the box keeps its world).
std::optional<std::vector<std::string>> world_tracks_on_disk(const std::string &name)
{
    static std::mutex m;
    static std::map<std::string, std::vector<std::string>> seen;
    std::lock_guard g(m);
    if (auto it = seen.find(name); it != seen.end())
        return it->second;
    std::vector<std::string> out;
    std::error_code ec;
    std::filesystem::path root(runtime::game_root() + L"\\" + runtime::wide(box_world::TRACKS_FOLDER));
    for (std::filesystem::directory_iterator it(root, ec), end; !ec && it != end; it.increment(ec)) {
        std::error_code dir_ec;
        if (!it->is_directory(dir_ec) || dir_ec)
            continue;
        std::string code = it->path().filename().string();
        if (!box_world::name_ok(code))
            continue;
        std::error_code file_ec;
        if (std::filesystem::is_regular_file(it->path() / "wep" / (code + "_" + name + ".erp"), file_ec) && !file_ec)
            out.push_back(code);
    }
    std::sort(out.begin(), out.end());
    swofty::log("[content] box world %s: %zu track folder(s) hold <code>_%s.erp%s", name.c_str(), out.size(), name.c_str(),
                ec ? " (the tracks folder could not be read)" : "");
    seen[name] = out;
    return out;
}

void publish_drs(Store &st, Expansion &x)
{
    std::map<std::string, DrsGroup> groups;
    std::map<std::string, Value> keep;
    Lookup lookup = store_lookup(st, keep);
    for (auto &id : x.applied["rules.drs"]) {
        const Value *rec = lookup("rules.drs", id);
        if (auto laps = rec ? drs_laps(*rec, nullptr) : std::nullopt)
            groups[id] = {drs_label(id), *laps};
    }
    std::lock_guard g(drs_mu);
    drs_groups = std::move(groups);
}

std::mutex points_mu;
std::map<std::string, PointsSystem> points_systems;

void publish_points(Store &st, Expansion &x)
{
    std::map<std::string, PointsSystem> systems;
    std::map<std::string, Value> keep;
    Lookup lookup = store_lookup(st, keep);
    for (auto &id : x.applied["session.points"]) {
        const Value *rec = lookup("session.points", id);
        if (auto s = rec ? points_system(id, *rec, nullptr) : std::nullopt)
            systems[id] = *s;
    }
    std::lock_guard g(points_mu);
    points_systems = std::move(systems);
}

struct Database {
    gvdb::File file;
    OlderEdits edits;
    bool loaded = false, ok = false;
};

struct State {
    std::unique_ptr<Database> db;
    std::unique_ptr<Expansion> plan, boot;
    std::vector<std::string> boot_lines;
    std::map<std::string, std::set<std::string>> refused;
    bool stock_seeded = false;
};

State &state()
{
    static State s;
    return s;
}

std::string today()
{
    std::time_t t = std::time(nullptr);
    std::tm tm{};
    localtime_s(&tm, &t);
    char b[16];
    std::strftime(b, sizeof b, "%Y-%m-%d", &tm);
    return b;
}

OlderEdits older_edits(const gvdb::File &file)
{
    OlderEdits edits;
    runtime::db_older_edits([&](uint64_t key, int tag, const std::string &text) {
        rows::Rec r{tag, text};
        if (r.tag < 0)
            if (auto f = file.get(key))
                r.tag = f->tag;
        edits[key] = std::move(r);
    });
    return edits;
}

void read_edits(Database &d) { d.edits = older_edits(d.file); }

Database &database()
{
    State &s = state();
    if (!s.db)
        s.db = std::make_unique<Database>();
    Database &d = *s.db;
    if (d.loaded)
        return d;
    d.loaded = true;
    std::wstring path = runtime::game_root() + L"\\game_package\\gamedatabases\\gamedatabases.2025.bin";
    d.ok = d.file.load(runtime::read_file(path));
    if (!d.ok) {
        swofty::log("[apply] content: the game database file is unreadable; no content rows are applied");
        return d;
    }
    read_edits(d);
    swofty::log("[apply] content: read %zu record(s) from the game database file and %zu older addon edit(s)", d.file.size(),
                d.edits.size());
    return d;
}

rows::Base base_of(Database &d)
{
    return [&d](uint64_t key) -> std::optional<rows::Rec> {
        if (auto it = d.edits.find(key); it != d.edits.end())
            return it->second;
        if (auto r = d.file.get(key))
            return rows::Rec{r->tag, std::move(r->text)};
        return std::nullopt;
    };
}

std::set<std::string> owned_content()
{
    std::set<std::string> out;
    std::wstring path = runtime::swofty_root() + runtime::entitlements::FILE;
    if (!runtime::state_root().empty()) {
        std::wstring kept = runtime::state_root() + runtime::entitlements::FILE;
        uint64_t game_at = 0, kept_at = 0;
        bool has_game = runtime::file_mtime(path, &game_at), has_kept = runtime::file_mtime(kept, &kept_at);
        if (runtime::entitlements::prefer_second(has_game, game_at, has_kept, kept_at))
            path = kept;
    }
    Value v = swofty::json::parse(runtime::read_file(path, size_t(1) << 16));
    if (auto o = v.if_object())
        for (auto &[name, owned] : *o)
            if (owned.is_bool() && owned.as_bool())
                out.insert(name);
    return out;
}

std::unique_ptr<Expansion> expansion(Database &d)
{
    auto x = std::make_unique<Expansion>(base_of(d));
    x->box_worlds = box_worlds_on();
    x->own_worlds = own_worlds_on();
    x->world_tracks = world_tracks_on_disk;
    x->owned_content = owned_content();
    return x;
}

void ensure_stock(Store &st)
{
    State &s = state();
    if (s.stock_seeded)
        return;
    Database &d = database();
    if (!d.ok)
        return;
    s.stock_seeded = true;
    rows::Base base = base_of(d);
    Read read = [&base](const std::string &path) -> std::optional<std::string> {
        auto r = base(gvdb::fnv64(path));
        if (!r)
            return std::nullopt;
        return r->text;
    };
    for (auto &c : CONSTRUCTOR_SEEDS)
        st.add_base(
            "team.constructor", c.key,
            Value::object({{"name", Value(std::string(c.name))}, {"country", Value(std::string(c.country))}, {"team", Value()}}));
    std::size_t teams = 0;
    for (auto &t : stock_teams(read)) {
        st.add_base("team.identity", t.label, t.record);
        teams++;
    }
    st.stock_loaded("team.identity", true);
    swofty::log("[apply] content: %zu stock team record(s) and %zu constructor id(s) declared from the game database", teams,
                std::size(CONSTRUCTOR_SEEDS));
}

bool has_records(Store &st)
{
    ensure_stock(st);
    for (const char *reg : ROW_REGISTRIES)
        for (auto &id : in_load_order(st, reg))
            if (lowers(st, reg, id))
                return true;
    return false;
}

Expansion &plan_run(Store &st)
{
    State &s = state();
    if (!s.plan) {
        Database &d = database();
        s.plan = expansion(d);
        if (d.ok)
            expand(st, *s.plan, planning_ids());
    }
    return *s.plan;
}

// The boot expansion made ahead on a worker once the database load is hooked (start_boot_ahead). It takes the
// content lock only to read the database file, then works on its own copies; release_database cancels one that has
// not started and waits for one that has, and run_boot adopts or drops its work.
struct AheadJob {
    std::mutex m;
    std::condition_variable cv;
    enum class Phase { waiting, running, done } phase = Phase::waiting;
    bool cancel = false;
    double ms = 0;
    std::string why;
    Ahead work;
};

std::mutex ahead_mu;
std::shared_ptr<AheadJob> ahead_job;

std::shared_ptr<AheadJob> take_ahead()
{
    std::lock_guard g(ahead_mu);
    return std::move(ahead_job);
}

// Called with the content lock held, so a job still waiting for it cannot start: it is cancelled (and `boot` logged),
// and one that is running is waited for.
std::shared_ptr<AheadJob> settle_ahead(const char *boot = nullptr)
{
    std::shared_ptr<AheadJob> job = take_ahead();
    if (!job)
        return job;
    std::unique_lock g(job->m);
    if (job->phase == AheadJob::Phase::waiting) {
        job->cancel = true;
        if (boot)
            swofty::log("[apply] boot ahead: %s", boot);
        return nullptr;
    }
    perf::Stopwatch wait;
    job->cv.wait(g, [&] { return job->phase == AheadJob::Phase::done; });
    swofty::log(perf::STEP_LINE, wait.total_ms(), "boot ahead wait for the expansion off the thread");
    return job;
}

void run_ahead(const std::shared_ptr<AheadJob> &job)
{
    Store &st = registry::store();
    const gvdb::File *file = nullptr;
    std::string why;
    perf::Stopwatch took;
    try {
        {
            std::lock_guard g(mu);
            std::lock_guard j(job->m);
            if (job->cancel) {
                job->phase = AheadJob::Phase::done;
                job->cv.notify_all();
                return;
            }
            job->phase = AheadJob::Phase::running;
            if (!has_records(st))
                why = "no addon content record needs the expansion";
            else if (Database &d = database(); !d.ok)
                why = "the game database file is unreadable";
            else
                file = &d.file;
        }
        took.lap_ms();
        if (file) {
            job->work.edits = std::make_shared<const OlderEdits>(older_edits(*file));
            job->work.box_worlds = box_worlds_on();
            job->work.own_worlds = own_worlds_on();
            job->work.world_tracks = world_tracks_on_disk;
            job->work.owned_content = owned_content();
            job->work.race_room = moments::race_room_boot();
            job->work.day = today();
            boot_ahead(st, ids::store(), base_over(*file, job->work.edits), job->work);
        }
    } catch (const std::exception &e) {
        why = std::string("the expansion ahead failed: ") + e.what();
    } catch (...) {
        why = "the expansion ahead failed";
    }
    double ms = took.lap_ms();
    if (file && why.empty())
        swofty::log(perf::STEP_LINE, ms, "boot ahead expansion off the thread");
    std::lock_guard j(job->m);
    if (!why.empty()) {
        job->work.boot.reset();
        job->why = why;
    }
    job->ms = ms;
    job->phase = AheadJob::Phase::done;
    job->cv.notify_all();
}

bool ahead_off()
{
    char v[8] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_BOOT_AHEAD", v, sizeof v);
    return n && n < sizeof v && v[0] == '0';
}

// Adopts the expansion made ahead when nothing it read has changed and the room leaves every addon in: its stat-id
// store replaces the live one, its held log lines are written in the order the boot writes them, and its
// expansion becomes the boot's.
bool boot_from_ahead(Store &st, Database &d, Expansion &plan, uint64_t room, AheadJob &job)
{
    State &s = state();
    Ahead &a = job.work;
    std::string why = job.why;
    if (why.empty()) {
        AheadNow now;
        now.store_generation = scheduler().boot_generation();
        now.box_worlds = box_worlds_on();
        now.own_worlds = own_worlds_on();
        now.owned_content = owned_content();
        now.day = today();
        now.edits = &d.edits;
        now.order = st.order();
        now.room = room;
        now.admitted = admit(now.order, plan.addon_fresh, room);
        why = adopt_ahead(a, now, ids::store());
    }
    if (!why.empty()) {
        swofty::log("[apply] boot ahead: %s; the boot expands again on this thread", why.c_str());
        return false;
    }
    for (auto &line : a.logs)
        swofty::log("%s", line.c_str());
    for (auto &line : a.lines)
        s.boot_lines.push_back(line);
    s.boot = std::move(a.boot);
    swofty::log("[apply] boot ahead: the boot adopts the expansion made ahead in %.1f ms off the thread (%zu database "
                "write(s), %zu stat-id line(s) held)",
                job.ms, s.boot->engine.writes().size(), a.logs.size());
    return true;
}

void report_left_out(const Expansion &x)
{
    for (auto &[addon, counts] : x.left_out) {
        auto n = [&counts](const char *reg) {
            auto it = counts.find(reg);
            return it == counts.end() ? 0 : it->second;
        };
        swofty::log("[registry] left out: %s: %d team(s), %d vehicle(s), %d entrant list(s) got no stat id", addon.c_str(),
                    n("team.identity"), n("vehicle"), n("content.package"));
        moments::left_out(addon, n("team.identity"), n("vehicle"), n("content.package"));
    }
    for (auto &[addon, teams] : x.stock_cars) {
        for (auto &team : teams)
            swofty::log("[registry] left out: %s: team %s drives its donor's car, for want of a car package id", addon.c_str(),
                        team.c_str());
        moments::stock_cars(addon, {teams.begin(), teams.end()});
    }
    for (auto &[addon, lines] : x.status)
        for (auto &line : lines) {
            swofty::log("[registry] left out: %s: %s", addon.c_str(), line.c_str());
            moments::status(addon, line);
        }
}

void run_boot(Store &st)
{
    State &s = state();
    Database &d = database();
    Expansion &plan = plan_run(st);
    std::shared_ptr<AheadJob> job =
        settle_ahead("the boot came before the expansion ahead could start; the boot expands on this thread");
    s.boot = expansion(d);
    if (!d.ok)
        return;
    read_edits(d);
    uint64_t room = db::staging().room();
    if (room != db::UNMEASURED) {
        uint64_t tracks = scheduler().planned_keys("track");
        room = tracks < room ? room - tracks : 0;
    }
    if (job && boot_from_ahead(st, d, plan, room, *job))
        return;
    std::string day = today();
    LogLine log = [](const std::string &line) { swofty::log("%s", line.c_str()); };
    std::map<std::string, PoolScan> scans = boot_ids(st, ids::store(), base_of(d), day, s.boot->box_worlds, s.boot_lines, log);
    StatIds stat = expansion_ids(st, ids::store(), day, log, scans, moments::race_room_boot());
    Admission adm = admit(st.order(), plan.addon_fresh, room);
    expand(st, *s.boot, stat, adm.skip);
    for (;;) {
        Admission again = readmit(st.order(), s.boot->addon_fresh, adm, room);
        if (again.skip.size() == adm.skip.size())
            break;
        for (std::size_t i = adm.refused.size(); i < again.refused.size(); i++)
            swofty::log("[registry] room: %s counted %zu new key(s) at boot, past the room the plan left; the boot's "
                        "rows are laid out again without it",
                        again.refused[i].first.c_str(), again.refused[i].second);
        adm = std::move(again);
        s.boot = expansion(d);
        expand(st, *s.boot, stat, adm.skip);
    }
    for (auto &[addon, keys] : adm.refused) {
        db::Refusal r{addon, {}, keys};
        for (const char *reg : ROW_REGISTRIES)
            for (auto &id : st.list(reg, addon + "/"))
                if (addon_of(id) == addon && lowers(st, reg, id)) {
                    r.registries.push_back(reg);
                    s.refused[reg].insert(addon);
                    break;
                }
        db::staging().refuse(std::move(r));
    }
}

void redirect_bundles(Store &st, Expansion &x, Report &report)
{
    std::map<std::string, int> routed, kept;
    std::set<std::string> paths;
    std::vector<std::string> order;
    auto note = [&order](const std::string &addon) {
        if (std::find(order.begin(), order.end(), addon) == order.end())
            order.push_back(addon);
    };
    for (auto &rd : x.redirects) {
        registry::Record rec = st.get("engine_sound", rd.id);
        std::string addon = rec.status == registry::Status::ok
                                ? files::owner_of_field(rec.origins, rec.owner.empty() ? rd.addon : rec.owner, "/bundle")
                                : rd.addon;
        files::Outcome o = files::redirect(rd.path, addon, rd.file, "engine_sound", rd.id, "boot");
        note(addon);
        if (o.kind == files::Kind::routed || o.kind == files::Kind::shadowed)
            paths.insert(o.path);
        else if (o.kind == files::Kind::kept)
            kept[addon]++;
        else {
            report.refused++;
            report.lines.push_back(o.line);
        }
        if (!o.conflict.empty())
            report.lines.push_back(o.conflict);
    }
    for (auto &p : paths) {
        std::string w = files::winner(p);
        if (!w.empty())
            routed[w]++;
    }
    std::string summary;
    for (auto &addon : order) {
        if (routed[addon])
            summary += (summary.empty() ? "" : ", ") + std::to_string(routed[addon]) + " bundle path" +
                       (routed[addon] == 1 ? "" : "s") + " redirected to " + addon;
        if (kept[addon])
            report.lines.push_back(addon + ": " + std::to_string(kept[addon]) + " bundle(s) not in swofty/addons/" + addon +
                                   "/; the game folder's copies are used (its file operations put them there)");
    }
    if (!summary.empty())
        report.summary = summary;
}

uint32_t djb2(const std::string &s)
{
    uint32_t h = 5381;
    for (unsigned char c : s)
        h = h * 33 + c;
    return h;
}

bool in_game_folder(const std::string &rel)
{
    std::string p = rel;
    std::replace(p.begin(), p.end(), '/', '\\');
    uint64_t size = 0;
    return runtime::file_size(runtime::game_root() + L"\\" + runtime::wide(p), &size);
}

void count_outcome(const files::Outcome &o, Report &report, std::set<std::string> &paths)
{
    if (o.kind == files::Kind::routed || o.kind == files::Kind::shadowed)
        paths.insert(o.path);
    else if (o.refused()) {
        report.refused++;
        report.lines.push_back(o.line);
    }
    if (!o.conflict.empty())
        report.lines.push_back(o.conflict);
}

void apply_liveries(Expansion &x, Report &report, const std::string &registry)
{
    std::set<std::string> paths;
    bool livery = registry == "livery";
    for (auto &g : x.groups) {
        if (g.registry != registry)
            continue;
        std::string addon = g.addon;
        count_outcome(files::redirect(g.erp, addon, g.file, registry, g.id, "boot"), report, paths);
        if (g.erp.find("_lx") == std::string::npos && in_game_folder(g.erp))
            continue;
        ::json::Value e;
        e.type = ::json::Value::Obj;
        auto str = [](const std::string &t) {
            ::json::Value v;
            v.type = ::json::Value::Str;
            v.s = t;
            return v;
        };
        ::json::Value list;
        list.type = ::json::Value::Arr;
        for (auto &c : g.common)
            list.a.push_back(str(c));
        list.a.push_back(str(g.erp));
        ::json::Value deps;
        deps.type = ::json::Value::Arr;
        e.o.push_back({"group", str(g.group)});
        e.o.push_back({"erps", std::move(list)});
        e.o.push_back({"deps", std::move(deps)});
        if (!g.tmpl.empty())
            e.o.push_back({"template", str(g.tmpl)});
        int rc = runtime::group_add(e);
        report.lines.push_back(registry + " " + g.id + ": asset group " + g.group +
                               (rc == SWOFTY_ASSET_OK ? " registered" : " not registered"));
        if (rc != SWOFTY_ASSET_OK)
            report.refused++;
    }
    for (auto &f : x.folders) {
        if (!livery)
            break;
        std::filesystem::path dir(runtime::under_swofty("addons/" + f.addon + "/" + f.file));
        std::error_code ec;
        std::size_t n = 0;
        for (std::filesystem::recursive_directory_iterator it(dir, ec), end; !ec && it != end; it.increment(ec)) {
            if (!it->is_regular_file(ec))
                continue;
            std::string rel = std::filesystem::relative(it->path(), dir).generic_string();
            count_outcome(files::redirect(f.game_dir + rel, f.addon, f.file + rel, "livery", f.id, "boot"), report, paths);
            n++;
        }
        if (!n)
            report.lines.push_back("livery " + f.id + ": " + f.file + " holds no files; no texture redirected");
    }
    for (auto &o : x.owned)
        if (livery && o.owned)
            runtime::own_item(djb2("eSELivery" + o.label), addon_of(o.id), o.label);
    std::map<std::string, int> routed;
    for (auto &p : paths) {
        std::string w = files::winner(p);
        if (!w.empty())
            routed[w]++;
    }
    std::string summary;
    for (auto &[addon, n] : routed)
        summary += (summary.empty() ? "" : ", ") + std::to_string(n) + (livery ? " livery file" : " archive") +
                   (n == 1 ? "" : "s") + " redirected to " + addon;
    if (!summary.empty())
        report.summary = report.summary.empty() ? summary : report.summary + "; " + summary;
}

void apply_texts(Expansion &x, const char *registry, Report &report)
{
    auto it = x.texts.find(registry);
    if (it == x.texts.end() || it->second.empty())
        return;
    const auto &texts = it->second;
    const char *what = std::string_view(registry) == "content.package" ? " title text(s)" : " name text(s)";
    const SwoftyLang *lang = runtime::lang_table();
    if (!lang) {
        report.lines.push_back(std::string(registry) + ": " + std::to_string(texts.size()) + what +
                               " not set: the language table isn't up yet");
        return;
    }
    std::size_t set = 0;
    std::vector<std::string> layered, failed;
    for (auto &[tag, text] : texts) {
        if (lang->override_set("*", tag.c_str(), text.c_str()) == SWOFTY_ASSET_OK)
            set++;
        else if (registry::older::string_layer(runtime::older_store(), "swofty.core", tag, Value::object({{"*", Value(text)}})) ==
                 SWOFTY_ASSET_OK)
            layered.push_back(tag);
        else
            failed.push_back(tag);
    }
    auto list = [](const std::vector<std::string> &tags) {
        std::string out;
        for (std::size_t i = 0; i < tags.size(); i++)
            out += (i ? ", " : "") + tags[i];
        return out;
    };
    if (set && std::string_view(registry) != "content.package")
        report.lines.push_back(std::string(registry) + ": " + std::to_string(set) + what +
                               " set through the core's lang override (first " + texts.front().first + " = \"" +
                               texts.front().second + "\")");
    if (!layered.empty())
        report.lines.push_back(std::string(registry) + ": " + std::to_string(layered.size()) + what +
                               " registered as lang.string layers from swofty.core; the lang override isn't up yet and "
                               "reads them when it starts (" +
                               list(layered) + ")");
    if (!failed.empty())
        report.lines.push_back(std::string(registry) + ": " + std::to_string(failed.size()) + what + " not set (" + list(failed) +
                               ")");
}

struct SliceBoot {
    bool delivered = false;
    LogoReport made;
};

SliceBoot &slice_boot()
{
    static SliceBoot s;
    return s;
}

slices::Lowering lower_slices(Store &st)
{
    std::map<std::string, Value> keep;
    Lookup lookup = own_lookup(st, keep);
    std::vector<slices::Input> in;
    for (auto &id : in_load_order(st, slices::REGISTRY))
        in.push_back({id, lookup(slices::REGISTRY, id)});
    return slices::lower(in, [](const std::string &addon, const std::string &file) {
        uint64_t size = 0;
        std::wstring full = runtime::under_swofty("addons/" + addon + "/" + file);
        runtime::write_behind::settle(full);
        return runtime::file_size(full, &size) && size;
    });
}

void deliver_with_slices(const std::vector<LogoImage> &team_logos, Report &report, const slices::Lowering &sl)
{
    std::vector<LogoImage> all = team_logos;
    all.insert(all.end(), sl.images.begin(), sl.images.end());
    SliceBoot &b = slice_boot();
    b.made = {};
    if (all.empty())
        return;
    deliver_logos(all, b.made);
    b.delivered = true;
    for (auto &l : b.made.lines) {
        report.lines.push_back(l);
        swofty::log("[apply] %s", l.c_str());
    }
    report.refused += b.made.refused;
}

void apply_logos(Store &st, Expansion &x, Report &report)
{
    Live &live_teams = live();
    live_teams.manifest = x.logos;
    slices::Lowering sl = lower_slices(st);
    std::size_t from_data = 0, from_code = 0;
    for (auto &id : st.list("team.logo", ""))
        (st.from_data_file("team.logo", id) ? from_data : from_code)++;
    swofty::log("[apply] team.logo: %zu team logo record(s) from data files, %zu from code", from_data, from_code);
    if (x.logos.empty() && sl.images.empty())
        return;
    deliver_with_slices(x.logos, report, sl);
    report.lines.push_back("team.logo: " + std::to_string(x.logos.size()) + " logo slot(s) planned, " +
                           std::to_string(slice_boot().made.built) + " slice(s) built, " +
                           std::to_string(slice_boot().made.refused) + " refused");
}

// The per-box archive routes: team.garage, track.sponsors and content.box_assets. Each has its own env fence, cache
// folder and file prefix, so one registry's cleanup never removes another's archives.
struct BoxRoute {
    const char *registry, *env, *cache_addon, *prefix, *fence;
};

constexpr BoxRoute BOX_ROUTES[] = {
    {"team.garage", "SWOFTY_GARAGE_ART", "swofty.garage", "garage_", GARAGE_FENCE_LINE},
    {"track.sponsors", "SWOFTY_BOX_SPONSORS", "swofty.sponsors", "sponsors_", SPONSORS_FENCE_LINE},
    {"content.box_assets", "SWOFTY_BOX_ASSETS", "swofty.box_assets", "box_", BOX_ASSETS_FENCE_LINE},
};

const BoxRoute *box_route(std::string_view reg)
{
    for (auto &r : BOX_ROUTES)
        if (reg == r.registry)
            return &r;
    return nullptr;
}

// A ready archive of a content.box_assets record: its index is read and checked against the record's prefixes. The
// caller then redirects its game path to the addon's own file (no cache copy). False when the record is refused.
bool box_archive_checked(const GarageArt &g, const std::string &tag, Report &report)
{
    std::wstring path = runtime::under_swofty("addons/" + g.addon + "/" + g.archive);
    HANDLE h = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, 0, nullptr);
    LARGE_INTEGER size{};
    if (h == INVALID_HANDLE_VALUE || !GetFileSizeEx(h, &size)) {
        if (h != INVALID_HANDLE_VALUE)
            CloseHandle(h);
        report.refused++;
        report.lines.push_back(tag + " " + g.id + ": " + g.archive + " is not in swofty/addons/" + g.addon + "/");
        return false;
    }
    erpfile::Source src;
    src.size = uint64_t(size.QuadPart);
    src.read = [h](uint64_t off, size_t n, char *out) {
        LARGE_INTEGER at;
        at.QuadPart = LONGLONG(off);
        DWORD got = 0;
        return SetFilePointerEx(h, at, nullptr, FILE_BEGIN) && ReadFile(h, out, DWORD(n), &got, nullptr) && got == n;
    };
    erpfile::Archive a;
    std::string why;
    bool opened = erpfile::open(src, a, why);
    CloseHandle(h);
    if (!opened) {
        report.refused++;
        report.lines.push_back(tag + " " + g.id + ": " + g.archive + ": " + why);
        return false;
    }
    std::vector<BoxArchiveEntry> entries;
    for (auto &e : a.entries)
        entries.push_back(
            {e.name, std::string(e.mid.data(), strnlen(e.mid.data(), std::min<size_t>(16, e.mid.size()))), e.frags.size()});
    BoxArchiveCheck c = check_box_archive(entries, g.prefixes);
    if (c.outside) {
        report.refused++;
        report.lines.push_back(tag + " " + g.id + ": " + g.archive + " holds " + std::to_string(c.outside) +
                               " resource(s) outside its resources prefixes (first " + c.first_outside + ")");
        return false;
    }
    report.lines.push_back(tag + " " + g.id + ": " + g.archive + " holds " + std::to_string(c.resources) + " resource(s), " +
                           std::to_string(c.streamed) + " texture surface(s) with a streaming descriptor (3 fragments)");
    return true;
}

struct GarageSource {
    std::vector<garage::Input> inputs;
    std::string outside, file; // file: the cached archive's name, empty when nothing is built
};

GarageSource garage_source(const GarageArt &g, const std::string &prefix, bool descriptor)
{
    GarageSource out;
    std::vector<garage::Input> &inputs = out.inputs;
    std::filesystem::path root(runtime::under_swofty("addons/" + g.addon + "/" + g.folder));
    std::error_code ec;
    for (std::filesystem::recursive_directory_iterator it(root, ec), end; !ec && it != end; it.increment(ec)) {
        if (!it->is_regular_file(ec))
            continue;
        std::string rel = std::filesystem::relative(it->path(), root).generic_string();
        if (garage::texture_file(rel))
            inputs.push_back({rel, runtime::read_file(it->path().wstring(), size_t(512) << 20)});
    }
    std::sort(inputs.begin(), inputs.end(), [](const garage::Input &a, const garage::Input &b) { return a.rel < b.rel; });
    for (auto &in : inputs)
        if (out.outside.empty() &&
            !box_name_allowed(g.root + in.rel.substr(0, in.rel.size() - garage::extension_of(in.rel).size()), g.prefixes))
            out.outside = in.rel;
    if (inputs.empty() || !out.outside.empty())
        return out;
    uint64_t key = 0xcbf29ce484222325ull;
    auto mix = [&key](const std::string &t) {
        for (unsigned char c : t) {
            key ^= c;
            key *= 0x100000001b3ull;
        }
        key ^= 0xff;
        key *= 0x100000001b3ull;
    };
    mix(g.root);
    mix(g.srgb ? "srgb" : "linear");
    mix(descriptor ? "descriptor" : "resident");
    for (auto &in : inputs) {
        mix(in.rel);
        mix(in.bytes);
    }
    out.file = prefix + runtime::hex16(key).substr(2) + ".erp";
    return out;
}

// Each record's textures packed into one archive (or its ready archive) and listed first in its cars' groups.
void apply_garages(Expansion &x, Report &report, std::string_view reg = "team.garage")
{
    const BoxRoute *route = box_route(reg);
    if (!route)
        return;
    bool any = false;
    for (auto &g : x.garages)
        any = any || g.registry == reg;
    if (!any)
        return;
    const char *CACHE_ADDON = route->cache_addon;
    const std::string prefix = route->prefix;
    const std::string tag(reg);
    char art[8] = {};
    DWORD art_len = GetEnvironmentVariableA(route->env, art, sizeof art);
    bool art_on = art_len && art_len < sizeof art && garage_art_enabled(art);
    if (!art_on)
        report.lines.push_back(route->fence);
    char desc[8] = {};
    DWORD desc_len = GetEnvironmentVariableA("SWOFTY_GARAGE_DESC", desc, sizeof desc);
    bool descriptor = !(desc_len && desc_len < sizeof desc && desc[0] == '0');
    std::string dir = "addons/" + std::string(CACHE_ADDON) + "/";
    CreateDirectoryW(runtime::under_swofty("addons").c_str(), nullptr);
    CreateDirectoryW(runtime::under_swofty(dir).c_str(), nullptr);
    std::set<std::string> keep;
    std::set<std::string> missing;
    size_t to_build = 0, built_count = 0;
    for (auto &g : x.garages) {
        if (!art_on)
            break;
        if (g.registry != reg)
            continue;
        if (!g.archive.empty()) {
            if (!box_archive_checked(g, tag, report))
                continue;
            files::Outcome o = files::redirect(g.game_path, g.addon, g.archive, tag, g.id, "boot");
            if (o.refused()) {
                report.refused++;
                report.lines.push_back(o.line);
                continue;
            }
            if (g.kind == "scene" || g.kind == "world") {
                std::error_code fec;
                runtime::write_behind::settle(runtime::under_swofty("addons/" + g.addon + "/" + g.archive));
                auto size = std::filesystem::file_size(runtime::under_swofty("addons/" + g.addon + "/" + g.archive), fec);
                std::size_t kept = 0;
                for (auto &group : g.groups) {
                    int rc = runtime::group_extend_box(group, g.game_path, fec ? 0 : uint64_t(size), g.box);
                    std::string said = rc == SWOFTY_ASSET_OK ? " lists " + g.game_path + " first in box " + g.box + "'s sessions"
                                                             : std::string(" not extended (the manifest is already parsed)");
                    report.lines.push_back(tag + " " + g.id + ": " + group + said);
                    kept += rc == SWOFTY_ASSET_OK;
                }
                if (!kept)
                    report.refused++;
                continue;
            }
            std::size_t attached = 0;
            for (auto &group : g.groups) {
                int rc = runtime::group_extend(group, g.game_path);
                report.lines.push_back(
                    tag + " " + g.id + ": " + group +
                    (rc == SWOFTY_ASSET_OK ? " lists " + g.game_path : " not extended (the manifest is already parsed)"));
                attached += rc == SWOFTY_ASSET_OK;
            }
            if (!attached)
                report.refused++;
            report.lines.push_back(tag + " " + g.id + ": " + g.game_path + " -> swofty/addons/" + g.addon + "/" + g.archive +
                                   ", " + std::to_string(attached) + " of " + std::to_string(g.groups.size()) +
                                   " group(s) extended");
            continue;
        }
        GarageSource source = garage_source(g, prefix, descriptor);
        const std::vector<garage::Input> &inputs = source.inputs;
        const std::string &file = source.file;
        if (inputs.empty()) {
            report.refused++;
            report.lines.push_back(tag + " " + g.id + ": " + g.folder + " holds no .dds or .png file in swofty/addons/" +
                                   g.addon + "/");
            continue;
        }
        if (!source.outside.empty()) {
            report.refused++;
            report.lines.push_back(tag + " " + g.id + ": " + source.outside +
                                   " would name a resource outside its resources prefixes");
            continue;
        }
        std::error_code exists_ec;
        // A build that packed nothing leaves a marker: it is tried again, but not announced or counted.
        auto unbuilt = [&](const std::string &name) {
            const std::wstring at = runtime::under_swofty(dir) + runtime::wide(name);
            return !std::filesystem::exists(at, exists_ec) && !std::filesystem::exists(at + L".none", exists_ec);
        };
        if (!to_build && unbuilt(file)) {
            for (auto &other : x.garages) {
                if (other.registry != reg || !other.archive.empty())
                    continue;
                GarageSource s = garage_source(other, prefix, descriptor);
                if (!s.file.empty() && unbuilt(s.file))
                    missing.insert(s.file);
            }
            to_build = missing.size();
            swofty::log("[teams] %s: %zu archive(s) have to be built before the game goes on; each can take some time",
                        tag.c_str(), to_build);
        }
        DWORD t0 = GetTickCount();
        cached_archives::Obtained got = cached_archives::obtain(
            runtime::under_swofty(dir), file, {}, true, [&](const std::filesystem::path &to, uint64_t &, std::string &why) {
                const DWORD began = GetTickCount();
                garage::Built built = garage::build(inputs, g.root, g.srgb, descriptor,
                                                    [] { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); });
                for (auto &l : built.lines)
                    report.lines.push_back(tag + " " + g.id + ": " + l);
                report.refused += built.refused;
                if (built.erp.empty()) {
                    keep.insert(file + ".none");
                    runtime::write_file(runtime::under_swofty(dir) + runtime::wide(file + ".none"), "none");
                    return why = "no texture could be packed", false;
                }
                if (!runtime::write_file(to.wstring(), built.erp))
                    return why = file + " could not be written", false;
                const std::string nth =
                    missing.erase(file) ? " (" + std::to_string(++built_count) + " of " + std::to_string(to_build) + ")" : "";
                swofty::log("[teams] %s %s: built %s%s in %lu ms", tag.c_str(), g.id.c_str(), file.c_str(), nth.c_str(),
                            static_cast<unsigned long>(GetTickCount() - began));
                return true;
            });
        if (!got.damaged.empty())
            report.lines.push_back(tag + " " + g.id + ": " + got.damaged);
        if (got.use == cached_archives::Use::stock) {
            report.refused++;
            report.lines.push_back(tag + " " + g.id + ": " + got.why + "; nothing applied");
            continue;
        }
        bool reused = got.use == cached_archives::Use::reused;
        uint64_t have = got.written.size;
        keep.insert(file);
        files::Outcome o = files::redirect(g.game_path, CACHE_ADDON, file, tag, g.id, "boot");
        if (o.refused()) {
            report.refused++;
            report.lines.push_back(o.line);
            continue;
        }
        std::size_t attached = 0;
        for (auto &group : g.groups) {
            int rc = runtime::group_extend(group, g.game_path);
            report.lines.push_back(
                tag + " " + g.id + ": " + group +
                (rc == SWOFTY_ASSET_OK ? " lists " + g.game_path : " not extended (the manifest is already parsed)"));
            attached += rc == SWOFTY_ASSET_OK;
        }
        if (!attached)
            report.refused++;
        report.lines.push_back(tag + " " + g.id + ": " + std::to_string(inputs.size()) + " texture file(s) of " + g.folder +
                               " in " + file + " (" + std::to_string(have >> 20) + " MB, " +
                               (reused ? "cached archive reused" : "built") + " in " + std::to_string(GetTickCount() - t0) +
                               " ms), " + g.game_path + " -> swofty/addons/" + CACHE_ADDON + "/" + file + ", " +
                               std::to_string(attached) + " of " + std::to_string(g.groups.size()) + " group(s) extended");
    }
    WIN32_FIND_DATAW fd;
    HANDLE h = FindFirstFileW((runtime::under_swofty(dir) + runtime::wide(prefix + "*")).c_str(), &fd);
    if (h != INVALID_HANDLE_VALUE) {
        do {
            std::string n = runtime::narrow(fd.cFileName);
            if (!keep.count(n))
                DeleteFileW((runtime::under_swofty(dir) + runtime::wide(n)).c_str());
        } while (FindNextFileW(h, &fd));
        FindClose(h);
    }
}

void set_up_dresser()
{
    Live &l = live();
    l.log = [](const std::string &line) { swofty::log("[teams] %s", line.c_str()); };
    l.identity = [](const std::string &id) -> const Value * {
        static std::map<std::string, Value> keep;
        auto rec = registry::store().get("team.identity", id);
        if (rec.status != registry::Status::ok)
            return nullptr;
        return &(keep[id] = rec.value);
    };
    l.stat_of = [](const std::string &id) -> int64_t {
        int64_t got = ids::store().get("team.identity", id).id;
        if (got >= 0)
            return got;
        auto rec = registry::store().get("team.identity", id);
        return rec.status == registry::Status::ok && rec.value["stat_id"].is_int() ? rec.value["stat_id"].as_int() : -1;
    };
    l.record = &runtime::team_record_of;
    l.character_stat = [](const std::string &label) -> int64_t {
        const SwoftyDb *t = runtime::db_table();
        SwoftyDbCursor c{};
        SwoftyDbValue v{};
        if (!t || !t->row || !t->cell || label.empty() || t->row("entrants.characters", label.c_str(), &c) != SWOFTY_ASSET_OK ||
            t->cell(&c, "stat_id", &v) != SWOFTY_ASSET_OK)
            return -1;
        return v.i;
    };
    runtime::team_record_inserted([](uint16_t stat, uint8_t *record) { redress(stat, record); });
    career::ops::teams::dresser() = &dress_slot;
}

void release_database()
{
    State &s = state();
    settle_ahead();
    s.boot.reset();
    s.plan.reset();
    s.db.reset();
}

class Rows : public Applier {
public:
    explicit Rows(const char *registry) : registry_(registry) {}
    const char *registry() const override { return registry_; }
    Applies applies() const override { return Applies::boot; }

    std::size_t database_keys(Store &st) override
    {
        std::lock_guard g(mu);
        if (!has_records(st))
            return 0;
        Expansion &x = plan_run(st);
        auto it = x.fresh.find(registry_);
        return it == x.fresh.end() ? 0 : it->second;
    }

    bool counts_off_thread() const override { return true; }

    bool may_count(Store &st) override
    {
        std::lock_guard g(mu);
        return has_records(st);
    }

    void forget_count() override
    {
        std::lock_guard g(mu);
        state().plan.reset();
    }

    void boot(Store &st, Report &report) override
    {
        std::lock_guard g(mu);
        State &s = state();
        if (!has_records(st))
            return;
        if (!db::staging().available()) {
            settle_ahead();
            for (auto &id : st.list(registry_, ""))
                if (id.rfind("game/", 0) != 0 && lowers(st, registry_, id))
                    report.refused++;
            report.lines.push_back("the game database is not reachable at this boot; no rows applied");
            return;
        }
        bool first = !s.boot;
        if (first)
            run_boot(st);
        if (first)
            for (auto &l : s.boot_lines) {
                report.lines.push_back(l);
                if (l.rfind(CLASH_PREFIX, 0) == 0)
                    moments::status("", l);
            }
        Expansion &x = *s.boot;
        std::size_t staged = 0;
        for (auto &w : x.engine.writes()) {
            if (w.registry != registry_)
                continue;
            const char *type = tag_name(w.tag);
            if (!*type) {
                report.lines.push_back(w.path + ": tag " + std::to_string(w.tag) + " stores nothing; not staged");
                continue;
            }
            staged += db::staging().set(w.owner, w.registry, w.path, type, w.text);
        }
        report.applied = int(x.records[registry_]);
        report.refused = int(x.refused[registry_]);
        if (first)
            report_left_out(x);
        for (auto &addon : s.refused[registry_]) {
            report.refused++;
            report.lines.push_back(addon + ": left out for room (see the [registry] room line)");
        }
        report.lines.push_back(std::to_string(staged) + " database record(s) staged");
        for (auto &l : x.lines[registry_])
            report.lines.push_back(l);
        if (std::string_view(registry_) == "engine_sound")
            redirect_bundles(st, x, report);
        if (std::string_view(registry_) == "livery" || std::string_view(registry_) == "helmet" ||
            std::string_view(registry_) == "suit" || std::string_view(registry_) == "gloves" ||
            std::string_view(registry_) == "driver.head")
            apply_liveries(x, report, registry_);
        apply_texts(x, registry_, report);
        if (std::string_view(registry_) == "team.identity")
            apply_logos(st, x, report);
        if (box_route(registry_))
            apply_garages(x, report, registry_);
        if (std::string_view(registry_) == "rules.drs")
            publish_drs(st, x);
        if (std::string_view(registry_) == "session.points")
            publish_points(st, x);
        if (staged) {
            std::string records = std::to_string(staged) + " database record" + (staged == 1 ? "" : "s");
            report.summary = report.summary.empty() ? records : report.summary + "; " + records;
        }
        if (std::string_view(registry_) == ROW_REGISTRIES[std::size(ROW_REGISTRIES) - 1])
            release_database();
    }

private:
    const char *registry_;
};

// ui.option: the stock options' tag lists seeded as "game/<option>" records, and at boot every record's tags turned into
// `set` operations on the option's tag rows in the game database (option_tags.hpp), staged like the content rows.
class Options : public Applier {
public:
    const char *registry() const override { return "ui.option"; }
    Applies applies() const override { return Applies::boot; }

    void prepare(Store &st) override
    {
        std::lock_guard g(mu);
        if (seeded_)
            return;
        Database &d = database();
        if (!d.ok)
            return;
        seeded_ = true;
        rows::Base base = base_of(d);
        option_tags::Read read = [&base](const std::string &path) -> std::optional<std::string> {
            auto r = base(gvdb::fnv64(path));
            if (!r)
                return std::nullopt;
            return r->text;
        };
        std::size_t n = 0;
        for (auto &o : option_tags::stock_options(read)) {
            st.add_base("ui.option", o.name, option_tags::stock_record(o));
            n++;
        }
        st.stock_loaded("ui.option", true);
        swofty::log("[apply] ui.option: %zu stock option record(s) declared from the game database", n);
    }

    void boot(Store &st, Report &report) override
    {
        std::lock_guard g(mu);
        std::vector<option_tags::Want> wants;
        std::vector<std::string> order = st.order();
        auto rank = [&order](const std::string &addon) {
            auto it = std::find(order.begin(), order.end(), addon);
            return it == order.end() ? std::size_t(0) : std::size_t(it - order.begin()) + 1;
        };
        for (auto &id : st.list("ui.option", "")) {
            registry::Record rec = st.get("ui.option", id);
            if (rec.status != registry::Status::ok || !rec.value["id"].is_string())
                continue;
            option_tags::Want w;
            w.record = id;
            w.option = std::string(rec.value["id"].as_string());
            w.exact = id.rfind("game/", 0) == 0;
            if (w.exact && rec.origins.empty())
                continue;
            const Value &tags = rec.value["restriction_tags"];
            for (std::size_t i = 0; i < tags.size(); i++)
                if (tags[i].is_string())
                    w.tags.emplace_back(tags[i].as_string());
            w.owner = w.exact ? std::string() : addon_of(id);
            if (w.exact)
                for (auto &[pointer, addon] : rec.origins)
                    if (rank(addon) >= rank(w.owner))
                        w.owner = addon;
            if (w.owner.empty())
                continue;
            wants.push_back(std::move(w));
        }
        if (wants.empty())
            return;
        Database &d = database();
        if (!d.ok || !db::staging().available()) {
            report.lines.push_back("the game database is not reachable at this boot; no option tags applied");
            report.refused = int(wants.size());
            return;
        }
        read_edits(d);
        rows::Engine engine(base_of(d));
        option_tags::Result res = option_tags::apply_wants(engine, wants);
        std::size_t staged = 0;
        for (auto &w : engine.writes()) {
            const char *type = tag_name(w.tag);
            if (*type)
                staged += db::staging().set(w.owner, w.registry, w.path, type, w.text);
        }
        report.applied = res.options;
        report.refused = res.refused;
        for (auto &l : res.lines)
            report.lines.push_back(l);
        report.lines.push_back(std::to_string(res.options) + " option(s): " + std::to_string(res.added) + " tag(s) added, " +
                               std::to_string(res.removed) + " removed; " + std::to_string(staged) +
                               " database record(s) staged");
        if (res.options)
            report.summary = std::to_string(res.added) + " tag" + (res.added == 1 ? "" : "s") + " added" +
                             (res.removed ? ", " + std::to_string(res.removed) + " removed" : "");
    }

private:
    bool seeded_ = false;
};

class Constructors : public Applier {
public:
    const char *registry() const override { return "team.constructor"; }
    Applies applies() const override { return Applies::boot; }

    void prepare(Store &st) override
    {
        std::lock_guard g(mu);
        ensure_stock(st);
        if (!has_records(st))
            release_database();
    }

    void boot(Store &st, Report &report) override
    {
        std::lock_guard g(mu);
        ensure_stock(st);
        std::map<std::string, Value> keep;
        Lookup lookup = own_lookup(st, keep);
        TeamRefs refs = refs_of(st, lookup);
        report.applied = refs.constructors;
        report.refused = refs.constructors_refused;
        for (auto &l : refs.lines)
            report.lines.push_back(l);
    }
};

class Logos : public Applier {
public:
    const char *registry() const override { return "team.logo"; }
    Applies applies() const override { return Applies::read; }
    void install_read(Store &st, Report &report) override
    {
        std::lock_guard g(mu);
        std::map<std::string, Value> keep;
        Lookup lookup = own_lookup(st, keep);
        for (auto &id : in_load_order(st, "team.logo")) {
            const Value *rec = lookup("team.logo", id);
            if (!rec)
                continue;
            int images = 0, bad = 0;
            for (const char *context : LOGO_CONTEXTS) {
                const Value &v = (*rec)["images"][context];
                if (v.is_string()) {
                    uint64_t size = 0;
                    bool found = runtime::file_size(
                                     runtime::under_swofty("addons/" + addon_of(id) + "/" + std::string(v.as_string())), &size) &&
                                 size;
                    images++;
                    if (!found) {
                        bad++;
                        report.lines.push_back("team.logo " + id + ": " + context + " image " + std::string(v.as_string()) +
                                               " is not in swofty/addons/" + addon_of(id) + "/");
                    }
                } else if (v.is_object()) {
                    images++;
                }
            }
            if (bad)
                report.refused++;
            else
                report.applied++;
            report.lines.push_back("team.logo " + id + ": " + std::to_string(images) + " image(s)");
        }
    }
};

class Slices : public Applier {
public:
    const char *registry() const override { return slices::REGISTRY; }
    Applies applies() const override { return Applies::boot; }

    void boot(Store &st, Report &report) override
    {
        std::lock_guard g(mu);
        SliceBoot &b = slice_boot();
        bool delivered = b.delivered;
        LogoReport made = b.made;
        b = {};
        slices::Lowering sl = lower_slices(st);
        if (sl.images.empty() && !sl.refused)
            return;
        if (!delivered) {
            Report own;
            deliver_with_slices({}, own, sl);
            for (auto &l : own.lines)
                report.lines.push_back(l);
            made = slice_boot().made;
            slice_boot() = {};
        }
        report.applied = sl.applied;
        report.refused += sl.refused + made.refused;
        for (auto &l : sl.lines)
            if (l.find(": not applied: ") != std::string::npos || l.find(": contested") != std::string::npos)
                report.lines.push_back(l);
            else
                swofty::log("[registry] %s", l.c_str());
        if (made.archives)
            report.summary = std::to_string(sl.arrays.size()) + (sl.arrays.size() == 1 ? " array" : " arrays") + " grown in " +
                             std::to_string(made.archives) + (made.archives == 1 ? " archive" : " archives") +
                             (made.overlay ? ", as overlay archives" : "");
        else if (sl.applied)
            report.summary = "no archive built";
    }
};

class Boxes : public Applier {
public:
    const char *registry() const override { return "era.box"; }
    Applies applies() const override { return Applies::read; }
    void install_read(Store &st, Report &report) override
    {
        std::map<std::string, Value> keep;
        Lookup lookup = own_lookup(st, keep);
        Plan plan;
        BaseImage base_image = box_base_image(st, lookup);
        for (auto &id : in_load_order(st, "era.box"))
            if (const Value *rec = lookup("era.box", id))
                lower_box(id, *rec, lookup, plan, base_image);
        const SwoftyEra *era = runtime::era_table();
        const SwoftyLang *lang = runtime::lang_table();
        slices::Lowering provided = lower_slices(st);
        std::set<std::string> stock;
        for (auto &id : in_load_order(st, "content.package"))
            if (const Value *rec = lookup("content.package", id); rec && (*rec)["entrant_list"].is_string())
                stock.insert(std::string((*rec)["entrant_list"].as_string()));
        for (auto &b : plan.boxes) {
            if (std::string why = slices::missing_slice(b.image, provided.provided, b.entrant_list, stock); !why.empty())
                swofty::log("[era] box %s: %s", b.entrant_list.c_str(), why.c_str());
            if (!b.literal.empty() && lang)
                lang->override_set("*", b.title.c_str(), b.literal.c_str());
            SwoftyEraBox d{sizeof d, b.entrant_list.c_str(), b.title.c_str(), b.image.c_str(),
                           b.order,  b.time_trial.c_str(),   b.only};
            int rc = era ? era->add_box(&d) : SWOFTY_ASSET_UNAVAILABLE;
            if (rc == SWOFTY_ASSET_OK)
                report.applied++;
            else
                report.refused++;
            report.lines.push_back(
                "era.box " + b.id + ": " + b.entrant_list +
                (b.time_trial.empty() ? std::string() : " (Time Trial " + b.time_trial + ")") +
                (b.only == 1   ? " (Grand Prix only)"
                 : b.only == 2 ? " (Time Trial only)"
                               : "") +
                (rc == SWOFTY_ASSET_OK ? " registered" : " not registered (a box for it exists or the picker is off)"));
        }
        for (auto &l : plan.lines)
            report.lines.push_back(l);
    }
};

}

void undress_teams(const char *why)
{
    std::size_t n = undress_all(why ? why : "");
    if (n)
        swofty::log("[teams] %zu dressed team record(s) back in their own names, colours, base and principal (%s)", n,
                    why ? why : "");
}

std::string worn_team(uint16_t stat)
{
    std::lock_guard g(live_mutex());
    auto it = live().wears.find(stat);
    return it == live().wears.end() ? std::string() : it->second;
}

namespace {

struct Packages {
    std::map<std::string, Value> keep;
    Lookup lookup;
    std::vector<std::pair<std::string, const Value *>> list;
};

void collect_packages(Packages &p)
{
    Store &st = registry::store();
    p.lookup = store_lookup(st, p.keep);
    for (auto &id : in_load_order(st, "content.package"))
        p.list.push_back({id, p.lookup("content.package", id)});
}

}

std::optional<std::vector<std::string>> box_world_tracks(const std::string &name)
{
    if (!box_worlds_on() || !own_worlds_on())
        return std::nullopt;
    return world_tracks_on_disk(name);
}

DrsBox drs_for_box(const std::string &entrant_list, const std::string &host)
{
    Packages p;
    collect_packages(p);
    DrsPick pick;
    {
        std::lock_guard g(drs_mu);
        pick = drs_pick(entrant_list, p.list, drs_groups, host);
    }
    return {pick.group ? pick.group->label : std::string(), pick.line};
}

WarmersBox tyre_warmers_for_box(const std::string &entrant_list, const std::string &host)
{
    Packages p;
    collect_packages(p);
    WarmersPick pick = tyre_warmers_pick(entrant_list, p.list, host);
    return {pick.warmers, pick.line};
}

RevLightsBox rev_lights_for_box(const std::string &entrant_list)
{
    Packages p;
    collect_packages(p);
    RevLightsPick pick = rev_lights_pick(entrant_list, p.list, p.lookup);
    return {pick.engine, pick.line};
}

FuelRules fuel_rules_for_box(const std::string &entrant_list)
{
    Packages p;
    collect_packages(p);
    return fuel_rules_pick(entrant_list, p.list);
}

WeekendBox weekend_for_box(const std::string &entrant_list, const std::string &host)
{
    Packages p;
    collect_packages(p);
    WeekendPick pick = weekend_pick(entrant_list, p.list, host.c_str());
    return {pick.time_limit_s, pick.weekend_mode, pick.line};
}

BoxOptionsPick box_options_for_box(const std::string &entrant_list)
{
    Packages p;
    collect_packages(p);
    return box_options_pick(entrant_list, p.list);
}

SetupLocksPick setup_locks_for_box(const std::string &entrant_list)
{
    Packages p;
    collect_packages(p);
    return setup_locks_pick(entrant_list, p.list);
}

GridBox grid_for_box(const std::string &entrant_list)
{
    Packages p;
    collect_packages(p);
    GridPick pick = grid_pick(entrant_list, p.list);
    return {pick.rule, pick.line};
}

size_t seats_for_box(const std::string &entrant_list)
{
    Packages p;
    collect_packages(p);
    return package_seats(entrant_list, p.list);
}

Composed composed_lists(const std::string &entrant_list)
{
    Packages p;
    collect_packages(p);
    Composed out;
    for (auto &[id, rec] : p.list) {
        if (!rec || !(*rec)["entrant_list"].is_string() || (*rec)["entrant_list"].as_string() != entrant_list)
            continue;
        const Value &from = (*rec)["from_lists"];
        for (std::size_t i = 0; from.is_array() && i < from.size(); i++)
            if (from[i].is_string() && !from[i].as_string().empty())
                out.lists.emplace_back(from[i].as_string());
        out.drivers_by_seat = (*rec)["drivers_by_seat"].is_bool() && (*rec)["drivers_by_seat"].as_bool();
        break;
    }
    return out;
}

VideosPick videos_for_box(const std::string &entrant_list)
{
    Packages p;
    collect_packages(p);
    return videos_pick(entrant_list, p.list);
}

bool any_video_redirect()
{
    Packages p;
    collect_packages(p);
    for (auto &[id, rec] : p.list)
        if (rec && (*rec)["videos"].is_array() && (*rec)["videos"].size())
            return true;
    return false;
}

bool any_grid_rule()
{
    Packages p;
    collect_packages(p);
    for (auto &[id, rec] : p.list)
        if (rec && (*rec)["rules"]["grid"].is_object())
            return true;
    return false;
}

QualiTyresBox quali_tyres_for_box(const std::string &entrant_list)
{
    Packages p;
    collect_packages(p);
    QualiTyresPick pick = quali_tyres_pick(entrant_list, p.list);
    return {pick.mask, pick.line};
}

bool any_quali_tyres()
{
    Packages p;
    collect_packages(p);
    for (auto &[id, rec] : p.list)
        if (rec && (*rec)["entrant_list"].is_string() &&
            quali_tyres_pick(std::string((*rec)["entrant_list"].as_string()), {{id, rec}}).mask)
            return true;
    return false;
}

PointsBox points_for_box(const std::string &entrant_list, const std::string &host)
{
    Packages p;
    collect_packages(p);
    PointsPick pick;
    {
        std::lock_guard g(points_mu);
        pick = points_pick(entrant_list, p.list, points_systems, host);
    }
    PointsBox box;
    box.line = pick.line;
    if (pick.system) {
        box.found = true;
        box.label = pick.system->label;
        box.full = pick.system->full;
        box.reduced = pick.system->reduced;
        box.bonus = pick.system->bonus;
        box.rule = pick.system->rule;
        box.id = pick.rule;
    }
    return box;
}

TyreChangeBox tyre_change_for_box(const std::string &entrant_list, const std::string &host)
{
    Packages p;
    collect_packages(p);
    TyreChangePick pick = tyre_change_pick(entrant_list, p.list, host);
    return {pick.required, pick.line};
}

CareerBox career_box_now(const registry::Context &ctx, bool safety_car) { return career_box(registry::store(), ctx, safety_car); }

void start_boot_ahead()
{
    if (ahead_off()) {
        swofty::log("[apply] boot ahead: SWOFTY_BOOT_AHEAD=0, so the boot expansion runs inside the database load");
        return;
    }
    auto job = std::make_shared<AheadJob>();
    {
        std::lock_guard g(ahead_mu);
        if (ahead_job)
            return;
        ahead_job = job;
    }
    try {
        std::thread([job] { run_ahead(job); }).detach();
    } catch (const std::system_error &) {
        std::lock_guard g(ahead_mu);
        if (ahead_job == job)
            ahead_job.reset();
        swofty::log("[apply] boot ahead: no worker thread, so the boot expansion runs inside the database load");
    }
}

void register_appliers()
{
    static std::once_flag once;
    std::call_once(once, [] {
        for (const char *reg : ROW_REGISTRIES)
            make<Rows>(reg);
        make<Boxes>();
        make<Options>();
        make<Constructors>();
        make<Logos>();
        make<Slices>();
        register_box_ui();
        tracks::register_appliers();
        tracks::register_box_appliers();
        register_vehicle_override();
        set_up_dresser();
    });
}

}
