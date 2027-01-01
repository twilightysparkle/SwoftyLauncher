#include "core.hpp"

#include <algorithm>
#include <chrono>
#include <filesystem>
#include <memory>
#include <optional>

#include <swofty/json.hpp>

#include "clock.hpp"
#include "crash.hpp"
#include "live.hpp"
#include "log.hpp"
#include "plugins.hpp"
#include "paths.hpp"
#include "queue.hpp"
#include "ws.hpp"

#include "../common/sha256.h"

namespace f1m {

namespace {

constexpr size_t SMALL_FILE = 1u << 16;
// The page's own core, as its calls name it (core/std/native.js).
constexpr std::string_view PAGE_CORE = "swofty.core";

struct Pending {
    Reply reply;
};

void done_from_plugin(SwoftyF1mStatus status, const void *data, size_t size, void *user)
{
    std::unique_ptr<Pending> p(static_cast<Pending *>(user));
    Status s{static_cast<Code>(status.code), status.reason ? status.reason : ""};
    if (status.code < SWOFTY_F1M_OK || status.code > SWOFTY_F1M_FAILED)
        s = Status::failed("the plugin answered an unknown status " + std::to_string(status.code));
    std::string result = data && size ? std::string(static_cast<const char *>(data), size) : std::string();
    if (!result.empty()) {
        swofty::json::Error err;
        swofty::json::parse(result, &err);
        if (!err.ok())
            result = swofty::json::dump(swofty::json::Value(result));
    }
    p->reply(s, result);
}

// A name a bridge connection may serve: an addon-style id (two or more dot-separated parts of a-z, 0-9, _ and -) whose
// first part is not one of the core's own event families, so its events (<name>.<event>) can't pass for the core's.
bool servable(std::string_view name)
{
    if (name.empty() || name.size() > 64 || name.find('.') == std::string_view::npos || name.front() == '.' ||
        name.back() == '.' || name.find("..") != std::string_view::npos)
        return false;
    for (char ch : name)
        if (!((ch >= 'a' && ch <= 'z') || (ch >= '0' && ch <= '9') || ch == '_' || ch == '-' || ch == '.'))
            return false;
    std::string_view family = name.substr(0, name.find('.'));
    for (std::string_view own : {"game", "career", "race", "track", "plugin", "connection"})
        if (family == own)
            return false;
    return true;
}

// The `career` and `own` of an import.
Status import_as(const swofty::json::Value &args, ImportAs *as)
{
    const auto &career = args["career"], &own = args["own"];
    if (!career.is_null() && (!career.is_string() || !valid_career_id(career.as_string())))
        return Status::refused("an import's career is a CareerID, 32 hex digits");
    if (!own.is_null() && !own.is_bool())
        return Status::refused("an import's own is true or false");
    as->career = std::string(career.as_string());
    as->own = own.as_bool();
    return Status::good();
}

// What puts a driver into another car, and the order for one.
constexpr const char *LINE_UP = "race.control.line_up", *CAR_DRIVER = "car_driver";

// The orders of a car's set-up screen, which go to another player's game as one car_setup.
bool changes_setup(std::string_view command)
{
    for (std::string_view c :
         {"tyre_select", "fuel_load", "run_plan", "setup_update", "setup_preview", "setup_best", "setup_cancel", "setup_submit"})
        if (command == c)
            return true;
    return false;
}

} // namespace

// On an exe that is not a known file a row also needs this many bytes after its site inside the section.
constexpr uintptr_t TWIN_WINDOW = 32;
constexpr const char *TICK_ROW = "ue.game_engine_tick";

int Core::start(const Env &env)
{
    if (retry_.joinable()) {
        {
            std::lock_guard<std::mutex> lock(retry_m_);
            retry_stop_ = true;
        }
        retry_cv_.notify_all();
        retry_.join();
    }
    env_ = env;
    sha_ = env.exe_sha256;

    grant_ = read_grant(read_file(env.native_dir / "session.json", SMALL_FILE), env.now);
    grant_ok_ = grant_.state == GrantState::fresh;
    bool opened = false;
    if (grant_ok_ && !grant_.grant.log.empty())
        opened = log().open(from_utf8(grant_.grant.log) / "native.log");
    if (!opened && !env.saved_dir.empty())
        opened = log().open(env.saved_dir / "Swofty" / "native.log");

    std::string_view loader = env.loader_log;
    while (!loader.empty()) {
        auto nl = loader.find('\n');
        auto one = loader.substr(0, nl);
        if (!one.empty())
            log().line("loader: %.*s", static_cast<int>(one.size()), one.data());
        if (nl == std::string_view::npos)
            break;
        loader.remove_prefix(nl + 1);
    }
    log().line("swofty std native %s (std %s, plugin api %d) started", NATIVE_VERSION, STD_VERSION, SWOFTY_F1M_API_VERSION);
    log().line("exe %s, sha256 %s (hashed in %.2f s)", utf8(env.exe).c_str(), sha_.c_str(), env.hash_seconds);

    // First of all: the menu's Continue opens the autosave.
    if (std::string line = live().set_saved_dir(env.saved_dir); !line.empty())
        log().line("%s", line.c_str());

    const auto *known = known_build(sha_);
    const auto *twin = known || !env.image_size ? nullptr : twin_build(env.image_size, env.pe_timestamp);
    build_ = known ? known->name : twin ? std::string(twin->name) + " (other file)" : "";
    if (known)
        log().line("build: %s, a build the core knows", known->name);
    else if (twin)
        log().line("build: the exe differs from %s (sha256 %s) but its image has the same SizeOfImage and PE timestamp; only the "
                   "fault guards (track.guard, heap.guard, sql.guard) may be on, each only where every row matches once",
                   twin->name, sha_.substr(0, 16).c_str());
    else
        log().line("build: unknown (known: %s); every capability is unavailable: build, and the core touches nothing "
                   "in the game",
                   known_build_names().c_str());

    std::string why;
    auto arm_text = read_file(env.native_dir / "arm.json", SMALL_FILE);
    auto arm = arm_text ? parse_arm(*arm_text, &why) : std::nullopt;
    std::error_code off_ec;
    if (arm && std::filesystem::exists(env.native_dir / "native.off", off_ec)) {
        log().line("native.off is in %s: nothing is armed, no hook goes in", utf8(env.native_dir).c_str());
        arm.reset();
        why = "native.off";
    }
    if (arm) {
        arm_ = std::move(*arm);
        live().set_backups(from_utf8(arm_.backups));
        std::string caps;
        for (const auto &c : arm_.capabilities)
            caps += (caps.empty() ? "" : ", ") + c;
        log().line("arm.json: %s", caps.c_str());
        for (const auto &[addon, list] : arm_.addons) {
            std::string l;
            for (const auto &c : list)
                l += (l.empty() ? "" : ", ") + c;
            log().line("  %s asks for %s", addon.c_str(), l.c_str());
        }
    } else {
        log().line("arm.json: %s; nothing is armed", arm_text ? why.c_str() : "missing");
    }
    log().line("session: %s (%s)%s", grant_state_name(grant_.state), grant_.why.c_str(),
               grant_ok_ && !grant_.grant.capabilities.empty() ? "" : "; session-scoped calls are refused");
    if (grant_ok_)
        for (const auto &c : grant_.grant.capabilities)
            log().line("  granted %s for this session", c.c_str());
    log().line("log: %s", log().path().empty() ? "(no file: neither the session folder nor the Saved folder opened)"
                                               : utf8(log().path()).c_str());

    {
        std::string bad;
        auto text = read_file(env.native_dir / "plugins.json", SMALL_FILE);
        auto listed = text ? parse_plugins(*text, &bad) : std::nullopt;
        if (text && !listed)
            log().line("plugins.json: %s; no plugin is loaded", bad.c_str());
        plugins().set(listed ? std::move(*listed) : PluginsFile{}, env.track_slot_list);
    }

    conflict_ = find_conflict(env.exe.parent_path(), env.paks_dir, env.port_answers, community_port());
    if (!conflict_.name.empty())
        log().line("conflict: %s is installed (%s); every capability is unavailable while it is", conflict_.name.c_str(),
                   conflict_.where.c_str());

    {
        std::lock_guard<std::mutex> lock(rows_m_);
        rows_.clear();
    }
    scan_build_ = known ? known : twin;
    twin_ = twin != nullptr;
    std::set<std::string> retry_ids;
    if (known || twin) {
        int found = 0, missing = 0;
        std::map<std::string, RowResult> scanned;
        for (auto &r : scan_rows(nullptr)) {
            if (twin_ && r.why.empty() && r.address)
                r.why = twin_why(r);
            if (r.why.empty())
                found++;
            else
                missing++;
            if (r.why == ROW_NO_MATCH)
                retry_ids.insert(r.id);
            scanned[r.id] = std::move(r);
        }
        {
            std::lock_guard<std::mutex> lock(rows_m_);
            rows_ = std::move(scanned);
        }
        log().line("rows: %d of %d resolve on this build", found, found + missing);
        for (const auto &[id, r] : rows_)
            if (!r.why.empty())
                log().line("  %s: %s", id.c_str(), r.why.c_str());
    }

    if (env.track_slots) {
        std::string added;
        for (const auto &t : env.track_slot_list)
            added += (added.empty() ? "" : ", ") + t.name + "=" + std::to_string(t.id);
        log().line("track.slots (the loader, before the game started): %s%s%s", env.track_slots->c_str(),
                   added.empty() ? "" : "; ERaceTrack gained ", added.c_str());
    }

    crash::reset();
    auto &cc = crash::context();
    crash::set_text(cc.build, sizeof cc.build, known ? known->name : "unknown");
    crash::set_text(cc.exe_sha, sizeof cc.exe_sha, sha_.substr(0, 16).c_str());
    std::string caps_text, slots_text;
    for (const auto &c : arm_.capabilities)
        caps_text += (caps_text.empty() ? "" : ",") + c;
    for (const auto &t : env.track_slot_list)
        slots_text += (slots_text.empty() ? "" : ",") + t.name + "=" + std::to_string(t.id);
    crash::set_text(cc.caps, sizeof cc.caps, caps_text.c_str());
    crash::set_text(cc.slots, sizeof cc.slots, slots_text.c_str());
    {
        SwoftySha256 h;
        swofty_sha256_init(&h);
        std::string armed = arm_text ? *arm_text : std::string();
        swofty_sha256_update(&h, armed.data(), armed.size());
        char hex[65];
        swofty_sha256_hex(&h, hex);
        hex[16] = 0;
        crash::set_text(cc.arm_hash, sizeof cc.arm_hash, arm_text ? hex : "");
    }

    TableInputs &in = inputs_;
    in = TableInputs();
    in.build = build_;
    in.twin = twin != nullptr;
    in.conflict = conflict_.name;
    in.arm = arm_;
    const auto off = [](const std::string &v) { return v == "off" || v == "0"; };
    if (off(env.replays_env))
        in.held["race.puppet.replays"] = "SWOFTY_F1M_REPLAYS turns it off";
    if (off(env.ers_limit_env))
        in.held["race.rules.ers_limit"] = "SWOFTY_F1M_ERS_LIMIT turns it off";
    if (off(env.release_cards_env))
        in.held["race.control.release_cards"] = "SWOFTY_F1M_RELEASE_CARDS turns it off";
    live().write_start_fuel(env.start_fuel_env == "1");
    live().stock_skipped_wear(off(env.ers_wear_env));
    if (off(env.ers_wear_env))
        log().line("race.rules: ERS wear of simulated sessions is left to the game: SWOFTY_F1M_ERS_WEAR");
    live().allow_messages(!off(env.messages_env));
    if (off(env.messages_env))
        log().line("race.puppet: messages of the host's race are off: SWOFTY_F1M_MESSAGES");
    live().allow_render_check(!off(env.render_check_env));
    if (off(env.render_check_env))
        log().line("render data check: off, SWOFTY_F1M_RENDER_CHECK");
    if (env.track_slots)
        in.loader["track.slots"] = *env.track_slots;
    in.on_demand = arm_.armed(ON_DEMAND) && !off(env.api_env);
    if (off(env.api_env))
        log().line("api: off, SWOFTY_F1M_API; an addon has only what arm.json lists for it");
    in.row_missing = [this](const std::string &row) -> std::string {
        std::lock_guard<std::mutex> lock(rows_m_);
        auto it = rows_.find(row);
        return it == rows_.end() ? std::string("not in the database") : it->second.why;
    };
    table_.compute(in);
    if (arm_.armed("track.ai_base") && arm_.track_bases.empty())
        table_.set_unavailable("track.ai_base", "no track_slots entry names a base track");
    live().set_track_bases(arm_.track_bases);
    if (env.saved_dir.empty())
        for (const char *c : {SWOFTY_F1M_CAP_CAREER_IMPORT_FILE, SWOFTY_F1M_CAP_CAREER_IMPORT_IN_PLACE})
            table_.set_unavailable(c, "the game's save folder is not known");
    if (arm_.armed("career.looks")) {
        auto guard = std::make_unique<LooksGuard>(env.saved_dir.empty() ? std::filesystem::path() : env.saved_dir / "Swofty", [] {
            return std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::system_clock::now().time_since_epoch())
                .count();
        });
        std::string paused = guard->start(env.native_dir, env.looks_env);
        if (!paused.empty())
            log().line("career.looks: paused: %s", paused.c_str());
        else if (guard->strikes() > 0)
            log().line("career.looks: trying again after %d strike(s)", guard->strikes());
        live().set_looks_guard(std::move(guard));
        live().set_looks_env(env.looks_env);
    }
    live().start(
        env.platform, rows_, table_, [this](std::string_view event, const std::string &json) { emit(event, json); },
        [](const std::string &line) { log().line("%s", line.c_str()); }, build_);
    for (const auto &[name, s] : table_.all()) {
        log().line("capability %s: %s", name.c_str(), text(s).c_str());
        auto row = rows_.find(s.reason);
        if (!s.ok() && row != rows_.end() && !row->second.why.empty())
            log().line("  refused on %s: %s: %s", build_.c_str(), s.reason.c_str(), row->second.why.c_str());
    }
    if (in.on_demand)
        for (const auto &[name, s] : table_.all_offered())
            if (s.ok() && !table_.status(name).ok())
                log().line("capability %s: ready, its hooks go in at the first call", name.c_str());
    if (game_queue().available())
        log().line("game thread queue: on (drained on UGameEngine::Tick)");
    else
        log().line("game thread queue: unavailable: %s", game_queue().post(nullptr).reason.c_str());

    if (retry_ids.count(TICK_ROW) && !(env.retry_interval_ms > 0 && env.retry_limit_ms > 0))
        blame_ue4ss();
    if (!retry_ids.empty() && env.retry_interval_ms > 0 && env.retry_limit_ms > 0) {
        {
            std::lock_guard<std::mutex> lock(retry_m_);
            retry_stop_ = false;
        }
        retry_ = std::thread([this] { retry_rows(); });
    }

    if (env.bridge) {
        bridge_ = std::make_unique<Bridge>([this](const Call &c, Reply r) { dispatch(c, std::move(r)); },
                                           [this] { return hello_json(); });
        bridge_->on_closed([this](uint64_t conn) { closed(conn); });
        std::string bwhy;
        uint16_t port = bridge_->start(env.first_port, env.last_port, &bwhy);
        if (port)
            log().line("bridge: ws://127.0.0.1:%u%s", static_cast<unsigned>(port), Bridge::HELLO_PATH);
        else
            log().line("bridge: off, %s", bwhy.c_str());
    }
    return 0;
}

void Core::stop()
{
    {
        std::lock_guard<std::mutex> lock(retry_m_);
        retry_stop_ = true;
    }
    retry_cv_.notify_all();
    if (retry_.joinable())
        retry_.join();
    if (bridge_)
        bridge_->stop();
    bridge_.reset();
}

std::vector<RowResult> Core::scan_rows(const std::set<std::string> *only)
{
    if (env_.scan)
        return env_.scan(only);
    return resolve_rows(*scan_build_, env_.sections, only);
}

std::string Core::twin_why(const RowResult &r) const
{
    for (const auto &s : env_.sections) {
        auto begin = reinterpret_cast<uintptr_t>(s.start);
        if (r.address >= begin && r.address + TWIN_WINDOW <= begin + s.size)
            return {};
    }
    return "the bytes after its site run past the section";
}

void Core::blame_ue4ss()
{
    auto found = find_ue4ss(env_.exe.parent_path());
    if (found.name.empty())
        return;
    std::string reason = "conflicting mod " + ue4ss_reason();
    auto changed = table_.explain_row(TICK_ROW, reason);
    log().line("conflict: %s is installed (%s); it detours UGameEngine::Tick, so %s never matches", found.name.c_str(),
               found.where.c_str(), TICK_ROW);
    for (const auto &name : changed)
        log().line("capability %s: %s", name.c_str(), text(table_.status(name)).c_str());
}

void Core::retry_rows()
{
    std::set<std::string> pending;
    {
        std::lock_guard<std::mutex> lock(rows_m_);
        for (const auto &[id, r] : rows_)
            if (r.why == ROW_NO_MATCH)
                pending.insert(id);
    }
    std::map<std::string, uintptr_t> seen;
    const auto begin = now_ms();
    int retries = 0;
    while (!pending.empty()) {
        {
            std::unique_lock<std::mutex> lock(retry_m_);
            if (retry_cv_.wait_for(lock, std::chrono::milliseconds(env_.retry_interval_ms), [this] { return retry_stop_; }))
                return;
        }
        if (now_ms() - begin >= env_.retry_limit_ms)
            break;
        retries++;
        std::map<std::string, RowResult> adopted;
        for (auto &r : scan_rows(&pending)) {
            if (!pending.count(r.id))
                continue;
            if (r.why.empty() && r.address)
                r.why = twin_ ? twin_why(r) : std::string();
            if (r.why == ROW_NO_MATCH) {
                seen.erase(r.id);
            } else if (!r.why.empty()) {
                log().line("row %s: %s on retry %d; not scanned again", r.id.c_str(), r.why.c_str(), retries);
                std::lock_guard<std::mutex> lock(rows_m_);
                rows_[r.id].why = r.why;
                pending.erase(r.id);
            } else if (seen.count(r.id) && seen[r.id] == r.address) {
                log().line("row %s resolved after %d retries", r.id.c_str(), retries);
                pending.erase(r.id);
                adopted[r.id] = std::move(r);
            } else {
                seen[r.id] = r.address;
            }
        }
        if (adopted.empty())
            continue;
        {
            std::lock_guard<std::mutex> lock(rows_m_);
            for (const auto &[id, r] : adopted)
                rows_[id] = r;
        }
        auto looked = table_.recheck(inputs_);
        if (arm_.armed("track.ai_base") && arm_.track_bases.empty())
            table_.set_unavailable("track.ai_base", "no track_slots entry names a base track");
        live().rows_resolved(adopted);
        for (const auto &name : looked)
            log().line("capability %s: %s (after a row resolved late)", name.c_str(), text(table_.status(name)).c_str());
        if (game_queue().available())
            log().line("game thread queue: on (drained on UGameEngine::Tick)");
    }
    for (const auto &id : pending)
        log().line("row %s still unresolved after %g s", id.c_str(), env_.retry_limit_ms / 1000.0);
    if (pending.count(TICK_ROW))
        blame_ue4ss();
}

std::filesystem::path Core::log_path() const { return log().path(); }

std::string Core::track_slots_json() const
{
    swofty::json::Array list;
    if (table_.status(SWOFTY_F1M_CAP_TRACK_SLOTS).ok())
        for (const auto &t : env_.track_slot_list) {
            swofty::json::Object o;
            o["name"] = t.name;
            o["id"] = t.id;
            for (const auto &a : plugins().tracks())
                if (a.id == t.id) {
                    o["key"] = std::string(a.key);
                    o["title"] = std::string(a.name);
                    o["addon"] = std::string(a.addon);
                    o["version"] = std::string(a.version);
                    o["hash"] = std::string(a.hash);
                }
            list.emplace_back(std::move(o));
        }
    return swofty::json::dump(swofty::json::Value(std::move(list)));
}

std::string Core::hello_json() const
{
    swofty::json::Object o;
    o["name"] = std::string("swofty-std-native");
    o["version"] = std::string(NATIVE_VERSION);
    o["std"] = std::string(STD_VERSION);
    o["api"] = static_cast<int64_t>(SWOFTY_F1M_API_VERSION);
    o["build"] = build_.empty() ? std::string("unknown") : build_;
    o["available"] = true;
    swofty::json::Error err;
    o["capabilities"] = swofty::json::parse(table_.json(), &err);
    o["track_slots"] = swofty::json::parse(track_slots_json(), &err);
    swofty::json::Object g;
    g["state"] = std::string(grant_state_name(grant_.state));
    swofty::json::Array caps;
    if (grant_ok_)
        for (const auto &c : grant_.grant.capabilities)
            caps.emplace_back(c);
    g["capabilities"] = std::move(caps);
    o["session"] = std::move(g);
    // What both import methods take besides the image; a core without the field ignores them.
    swofty::json::Array import_args;
    import_args.emplace_back(std::string("career"));
    import_args.emplace_back(std::string("own"));
    o["import_args"] = std::move(import_args);
    // What career.flow advance and advance_to take on this build.
    if (table_.offered(SWOFTY_F1M_CAP_CAREER_FLOW_AFTER_SAVE).ok()) {
        swofty::json::Array advance_args;
        advance_args.emplace_back(std::string("after_save"));
        o["advance_args"] = std::move(advance_args);
    }
    // This core sends race.standing and takes race.puppet stand.
    o["stands"] = true;
    return swofty::json::dump(swofty::json::Value(std::move(o)));
}

Status Core::take(std::string_view capability)
{
    if (Status now = table_.status(capability); now.ok() || !inputs_.on_demand)
        return now;
    if (Status s = table_.offered(capability); !s.ok())
        return s;
    std::lock_guard<std::mutex> lock(use_m_);
    if (table_.use(capability)) {
        live().capabilities_changed();
        log().line("capability %s: in use: %s", std::string(capability).c_str(), text(table_.status(capability)).c_str());
    }
    return table_.status(capability);
}

bool Core::may_load(std::string_view name) const { return !api_on() || plugins().named(name); }

Status Core::room_allows(std::string_view capability, std::string_view method, std::string_view addon) const
{
    if (!inputs_.on_demand || !in_room() || addon == ROOM_ADDON)
        return Status::good();
    const RoomCall who = room_call(capability, method);
    if (who == RoomCall::open || (who == RoomCall::listed && arm_.allows(addon, capability)) ||
        (who == RoomCall::page && addon == PAGE_CORE))
        return Status::good();
    return Status::refused("not in a room: " + std::string(capability) + (capability.empty() ? "" : ".") + std::string(method) +
                           " belongs to the multiplayer room this game was started for");
}

Status Core::admit(std::string_view capability, std::string_view method, const std::string &addon, uint64_t conn, bool plugin)
{
    if (Status s = room_allows(capability, method, addon); !s.ok())
        return s;
    if (!inputs_.on_demand)
        return table_.check_call(capability, method, arm_, plugin ? nullptr : &addon, grant());
    if (Status s = table_.offered(capability); !s.ok() && !table_.status(capability).ok())
        return s;
    const auto *def = capability_def(capability);
    const bool changes = claims(capability, method) || (def && def->needs_grant(method));
    if (changes && addon.empty())
        return Status::refused("the call names no addon");
    if (changes && in_room() && !arm_.allows(addon, held_with(capability)))
        return Status::refused(addon + " did not list " + std::string(capability) + " in its native permissions");
    if (Status s = take(capability); !s.ok())
        return s;
    if (Status s = table_.check_ready(capability, method); !s.ok() || in_room() || shared_method(method))
        return s;
    // Lifting another addon's hold is no less a change; without one there is nothing to have.
    const bool lifts = capability == SWOFTY_F1M_CAP_CAREER_FLOW && method == "release";
    if (!changes && !lifts)
        return Status::good();
    std::lock_guard<std::mutex> lock(hold_m_);
    const std::string held(armed_with(held_with(capability)));
    if (lifts && !held_.count(held))
        return Status::good();
    Holder &h = held_[held];
    if (!h.addon.empty() && h.addon != addon)
        return Status::busy("in use by " + h.addon);
    if (lifts)
        return Status::good();
    if (h.addon.empty())
        log().line("%s has %s", addon.c_str(), held.c_str());
    h.addon = addon;
    h.conns.insert(conn);
    return Status::good();
}

void Core::release(std::string_view capability, const std::string &addon)
{
    std::lock_guard<std::mutex> lock(hold_m_);
    std::erase_if(held_, [&](const auto &e) {
        const bool gone = e.second.addon == addon && (capability.empty() || e.first == armed_with(held_with(capability)));
        if (gone)
            log().line("%s gave %s back", addon.c_str(), e.first.c_str());
        return gone;
    });
}

void Core::dispatch(const Call &call, Reply reply)
{
    if (call.capability.empty()) {
        core_method(call, std::move(reply));
        return;
    }
    if (call.capability.rfind("plugin:", 0) == 0) {
        std::string name = call.capability.substr(7);
        std::pair<SwoftyF1mServeFn, void *> served{nullptr, nullptr};
        std::optional<uint64_t> relay;
        {
            std::lock_guard<std::mutex> lock(serve_m_);
            auto it = served_.find(name);
            if (it != served_.end())
                served = it->second;
            auto r = relayed_.find(name);
            if (r != relayed_.end())
                relay = r->second;
        }
        if (relay && in_room() && call.addon != ROOM_ADDON) {
            reply(Status::refused("not in a room: " + call.capability +
                                  " belongs to the multiplayer room this game was started for"),
                  {});
            return;
        }
        if (relay && bridge_) {
            bridge_->forward(*relay, call, std::move(reply));
            return;
        }
        if (!served.first) {
            reply(Status::unavailable("no plugin serves " + name), {});
            return;
        }
        served.first(call.method.c_str(), call.args.c_str(), done_from_plugin, new Pending{std::move(reply)}, served.second);
        return;
    }
    Status s = admit(call.capability, call.method, call.addon, call.conn);
    if (!s.ok()) {
        reply(s, {});
        return;
    }
    run(call, std::move(reply));
}

std::string order_event(int64_t car, const char *command, const std::string &args, const swofty::json::Value &at)
{
    std::string s = "{\"car\":" + std::to_string(car) + ",\"command\":\"" + command + "\",\"args\":" + args;
    return s + (at.is_null() ? "" : ",\"at\":" + swofty::json::dump(at)) + "}";
}

void Core::core_method(const Call &call, Reply reply)
{
    const std::string &m = call.method;
    if (Status s = room_allows({}, m, call.addon); !s.ok()) {
        reply(s, {});
        return;
    }
    if (m == "hello" || m == "capabilities") {
        reply(Status::good(), hello_json());
        return;
    }
    swofty::json::Error err;
    const swofty::json::Value args = swofty::json::parse(call.args, &err);
    if (m == "local_command") {
        // Orders are told to whoever drives cars for others; with race.control not in use nobody does.
        if (inputs_.on_demand && !table_.status(SWOFTY_F1M_CAP_RACE_CONTROL).ok()) {
            reply(Status::good(), {});
            return;
        }
        Status s = admit(SWOFTY_F1M_CAP_RACE_CONTROL, m, call.addon, call.conn);
        const auto *car = args.find("car");
        if (s.ok() && (!args["command"].is_string() || !car || !(car->is_int() || car->is_null())))
            s = Status::refused("local_command takes {\"car\": n | null, \"command\": \"<name>\", \"args\": ...}");
        const std::string name(args["command"].as_string());
        // The page knows the seat of its player's pick and not the car.
        if (s.ok() && name == CAR_DRIVER && car->is_null()) {
            const Status on = table_.status(LINE_UP);
            s = on.ok() ? live().driver_picked(swofty::json::dump(args["args"]),
                                               [this, conn = call.conn](int32_t n, std::string v) {
                                                   if (n >= 0)
                                                       emit("race.local_command",
                                                            "{\"car\":" + std::to_string(n) + ",\"command\":\"" + CAR_DRIVER +
                                                                "\",\"args\":" + v + "}",
                                                            conn);
                                               })
                        : Status::good();
            reply(s, {});
            return;
        }
        if (!s.ok() || !car->is_int()) {
            reply(s.ok() ? emit("race.local_command", call.args, call.conn) : s, {});
            return;
        }
        auto order = [this, n = car->as_int(), at = args["at"], conn = call.conn](const char *command) {
            return [this, n, at, conn, command](std::string v) {
                if (!v.empty())
                    emit("race.local_command", order_event(n, command, v, at), conn);
            };
        };
        if (name == "radio" && live().keeps_answers()) {
            reply(s, {});
            return;
        }
        auto n = static_cast<int32_t>(car->as_int());
        if (name == "fuel_load" && args["args"]["fuel"].is_number())
            live().fuel_asked(n, args["args"]["fuel"].as_double(),
                              args["args"]["laps"].is_number() ? std::optional(args["args"]["laps"].as_double()) : std::nullopt);
        s = name.starts_with("strategy") || changes_setup(name)
                ? live().setup_changed(n, name == "setup_submit", order("car_setup"))
                : emit("race.local_command", call.args, call.conn);
        reply(s, {});
        return;
    }
    if (m == "listen") {
        if (!args["event"].is_string()) {
            reply(Status::refused("listen takes {\"event\": \"<name>\"}"), {});
            return;
        }
        const std::string_view cap = inputs_.on_demand ? capability_of_event(args["event"].as_string()) : std::string_view();
        reply(cap.empty() ? Status::good() : take(cap), {});
        return;
    }
    if (m == "release") {
        if (!args["capability"].is_string()) {
            reply(Status::refused("release takes {\"capability\": \"<name>\"}"), {});
            return;
        }
        release(args["capability"].as_string(), call.addon);
        reply(Status::good(), {});
        return;
    }
    if (m == "log") {
        // Only the page's core over its bridge connection; a plugin has no connection.
        if (call.addon != PAGE_CORE || !call.conn) {
            reply(Status::refused("log is the page's own"), {});
            return;
        }
        const std::string level = args["level"].is_string() ? std::string(args["level"].as_string()) : std::string();
        if ((level != "info" && level != "warn" && level != "error") || !args["source"].is_string() ||
            !args["text"].is_string()) {
            reply(Status::refused("log takes {\"level\": \"info\" | \"warn\" | \"error\", \"source\": \"..\", \"text\": \"..\"}"),
                  {});
            return;
        }
        page_log_.take(level, args["source"].as_string(), args["text"].as_string(), std::chrono::steady_clock::now(),
                       [](const std::string &line) { log().put(line); });
        reply(Status::good(), {});
        return;
    }
    if (m == "screen") {
        if (!args["id"].is_string()) {
            reply(Status::refused("screen takes {\"id\": \"<the screen the page shows>\"}"), {});
            return;
        }
        live().page_screen(args["id"].as_string(), call.conn);
        reply(Status::good(), {});
        return;
    }
    if (m == "page_free") {
        if (!args["free"].is_bool()) {
            reply(Status::refused("page_free takes {\"free\": true | false}"), {});
            return;
        }
        live().page_free(args["free"].as_bool(), call.conn);
        reply(Status::good(), {});
        return;
    }
    if (m == "serve") {
        std::string name(args["name"].as_string());
        Status s = Status::good();
        if (!bridge_ || !call.conn)
            s = Status::refused("serve is for a bridge connection");
        else if (!servable(name))
            s = Status::refused(
                "serve takes {\"name\": \"<addon-style id>\", \"nonce\": \"<the session's>\"}; game, career, race, "
                "track, plugin and connection are the core's");
        else if (!grant())
            s = Status::refused(
                "serving needs a fresh session grant; the launcher writes one when it starts the game for a room");
        else if (args["nonce"].as_string() != grant()->nonce)
            s = Status::refused("the nonce is not this session's");
        if (s.ok()) {
            std::lock_guard<std::mutex> lock(serve_m_);
            if (served_.count(name) || relayed_.count(name))
                s = Status::refused(name + " is served already");
            else
                relayed_[name] = call.conn;
        }
        if (s.ok())
            log().line("bridge: connection %llu serves plugin:%s", static_cast<unsigned long long>(call.conn), name.c_str());
        reply(s, s.ok() ? "{\"name\":" + swofty::json::dump(swofty::json::Value(name)) + "}" : std::string());
        return;
    }
    if (m == "emit") {
        std::vector<std::string> names;
        {
            std::lock_guard<std::mutex> lock(serve_m_);
            for (const auto &[n, conn] : relayed_)
                if (conn == call.conn)
                    names.push_back(n);
        }
        std::string name(args["name"].as_string());
        std::string_view event = args["event"].as_string();
        Status s = Status::good();
        if (names.empty())
            s = Status::refused("emit is for a connection that serves a name");
        else if (name.empty() && names.size() > 1)
            s = Status::refused("this connection serves several names; say which with \"name\"");
        else if (!name.empty() && std::find(names.begin(), names.end(), name) == names.end())
            s = Status::refused("this connection does not serve " + name);
        else if (event.empty())
            s = Status::refused("emit takes {\"event\": \"<name>\", \"data\": ...}");
        if (s.ok()) {
            const auto *data = args.find("data");
            s = emit((name.empty() ? names.front() : name) + "." + std::string(event),
                     data ? swofty::json::dump(*data) : std::string(), call.conn);
        }
        reply(s, {});
        return;
    }
    reply(Status::refused("unknown core method " + m), {});
}

void Core::closed(uint64_t conn)
{
    live().closed(conn);
    {
        std::lock_guard<std::mutex> lock(hold_m_);
        std::erase_if(held_, [&](auto &e) { return e.second.conns.erase(conn) != 0 && e.second.conns.empty(); });
    }
    std::lock_guard<std::mutex> lock(serve_m_);
    const bool served = !relayed_.empty();
    for (auto it = relayed_.begin(); it != relayed_.end();) {
        if (it->second == conn) {
            log().line("bridge: plugin:%s is no longer served (its connection closed)", it->first.c_str());
            it = relayed_.erase(it);
        } else {
            ++it;
        }
    }
    if (served && relayed_.empty())
        live().frame_limit(false);
}

void Core::run(const Call &call, Reply reply)
{
    swofty::json::Error err;
    const swofty::json::Value args = swofty::json::parse(call.args, &err);
    auto queued = [reply](const Status &st, std::string result) { reply(st, result); };
    const std::string &cap = call.capability, &m = call.method;
    std::string result;
    Status s = Status::refused("unknown method " + cap + "." + m);
    if (cap == SWOFTY_F1M_CAP_GAME && m == "state") {
        s = live().game_state(queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_TRACK_SLOTS && m == "list") {
        result = track_slots_json();
        s = Status::good();
    } else if (cap == SWOFTY_F1M_CAP_RACE_READ && m == "frame") {
        s = live().frame(&result);
    } else if (cap == SWOFTY_F1M_CAP_RACE_READ && m == "session_start") {
        s = live().session_start(&result);
    } else if (cap == SWOFTY_F1M_CAP_RACE_READ && m == "debug_read") {
        s = live().debug_read(call.args, &result);
    } else if (cap == SWOFTY_F1M_CAP_RACE_CONTROL && m == "set_controllers") {
        s = live().set_controllers(call.args, &result, call.conn);
    } else if (cap == SWOFTY_F1M_CAP_RACE_CONTROL && m == "gate_arm") {
        const auto *armed = args.find("armed");
        if (!armed || !armed->is_bool()) {
            reply(Status::refused("gate_arm takes {\"armed\": true | false}"), {});
            return;
        }
        s = live().gate_arm(armed->as_bool(), queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_RACE_CONTROL && m == "gate_state") {
        s = live().gate_state(queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_RACE_CONTROL && m == "gate_release") {
        s = live().gate_release(false, "released by the host", queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_RACE_CONTROL && m == "no_pause_layers") {
        s = live().no_pause_layers(call.args, call.conn);
    } else if (cap == SWOFTY_F1M_CAP_RACE_CONTROL && m == "practice_drivers") {
        const Status on = table_.status("race.control.practice_drivers");
        s = on.ok() ? live().practice_drivers(call.args, call.conn) : on;
    } else if (cap == SWOFTY_F1M_CAP_RACE_CONTROL && m == "line_up") {
        const Status on = table_.status(LINE_UP);
        s = on.ok() ? live().line_up(call.args, queued) : on;
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_RACE_CONTROL && m == "session_setup") {
        const auto *on = args.find("on");
        s = on && on->is_bool() ? live().session_setup(on->as_bool(), call.conn)
                                : Status::refused("session_setup takes {\"on\": true | false}");
    } else if (cap == SWOFTY_F1M_CAP_RACE_CONTROL && m == "practice_setups") {
        const auto *on = args.find("on");
        const Status has = table_.status("race.control.practice_setups");
        s = !on || !on->is_bool() ? Status::refused("practice_setups takes {\"on\": true | false}")
            : has.ok()            ? live().practice_setups(on->as_bool(), call.conn)
                                  : has;
    } else if (cap == SWOFTY_F1M_CAP_RACE_CONTROL && m == "setup_answer") {
        const auto *car = args.find("car");
        const auto *ok = args.find("ok");
        if (!car || !car->is_int() || !ok || !ok->is_bool()) {
            reply(Status::refused("setup_answer takes {\"car\": n, \"args\": <what its car_setup said>, \"ok\": bool}"), {});
            return;
        }
        s = live().setup_answer(static_cast<int32_t>(car->as_int()), ok->as_bool(), swofty::json::dump(args["args"]), queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_RACE_CONTROL && m == "frame_limit") {
        const auto *on = args.find("on");
        if (!on || !on->is_bool()) {
            reply(Status::refused("frame_limit takes {\"on\": true | false}"), {});
            return;
        }
        // Under the lock, so that a launcher that closes now takes the limit with it (closed).
        std::lock_guard<std::mutex> lock(serve_m_);
        s = on->as_bool() && relayed_.empty() ? Status::unavailable("no launcher is connected")
                                              : live().frame_limit(on->as_bool(), call.conn);
    } else if (cap == SWOFTY_F1M_CAP_RACE_CONTROL && m == "command") {
        const auto *car = args.find("car");
        if (!car || !(car->is_int() || car->is_null()) || !args["command"].is_string()) {
            reply(Status::refused("command takes {\"car\": n | null, \"command\": \"<name>\", \"args\": ...}"), {});
            return;
        }
        const auto n = car->is_null() ? NO_CAR : static_cast<int32_t>(car->as_int());
        const Status seats = table_.status(LINE_UP);
        if (args["command"].as_string() == CAR_DRIVER)
            s = seats.ok() ? live().car_driver(n, swofty::json::dump(args["args"]), queued) : seats;
        else
            s = live().command(n, args["command"].as_string(), swofty::json::dump(args["args"]), queued, call.conn);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && (m == "begin" || m == "end")) {
        s = live().puppet(m == "begin", call.conn, args["frees"].is_bool() && args["frees"].as_bool());
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "knowledge") {
        if (!args["on"].is_bool()) {
            reply(Status::refused("knowledge takes {\"on\": true | false}"), {});
            return;
        }
        const Status has = table_.status("race.puppet.knowledge");
        s = has.ok() ? live().knowledge(args["on"].as_bool(), call.conn) : has;
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "feedback") {
        if (!args["on"].is_bool()) {
            reply(Status::refused("feedback takes {\"on\": true | false}"), {});
            return;
        }
        const Status has = table_.status("race.puppet.feedback");
        s = has.ok() ? live().feedback(args["on"].as_bool(), call.conn) : has;
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "messages") {
        if (!args["on"].is_bool()) {
            reply(Status::refused("messages takes {\"on\": true | false}"), {});
            return;
        }
        const Status has = table_.status("race.puppet.events");
        s = has.ok() ? live().messages(args["on"].as_bool(), call.conn) : has;
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && (m == "host_state" || m == "hold_start" || m == "restart_camera")) {
        if (!args["on"].is_bool()) {
            reply(Status::refused(m + " takes {\"on\": true | false}"), {});
            return;
        }
        const Status has = table_.status(m == "restart_camera" ? "race.puppet.restart_camera" : "race.puppet.start");
        const bool on = args["on"].as_bool();
        const bool renews = on && m == "hold_start" && args["renews"].is_bool() && args["renews"].as_bool();
        s = !has.ok()           ? has
            : m == "hold_start" ? live().hold_start(on, call.conn, renews)
            : m == "host_state" ? live().host_state(on, call.conn)
                                : live().restart_camera(on, call.conn);
        if (s.ok() && renews)
            result = "{\"renewed_within_ms\":" + std::to_string(recording::Puppet::HOLD_RENEW_MS) + "}";
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "weather") {
        if (!args["on"].is_bool()) {
            reply(Status::refused("weather takes {\"on\": true | false}"), {});
            return;
        }
        const Status has = table_.status("race.puppet.weather");
        s = has.ok() ? live().weather(args["on"].as_bool(), call.conn) : has;
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && (m == "stints" || m == "tyres")) {
        if (!args["on"].is_bool()) {
            reply(Status::refused(std::string(m) + " takes {\"on\": true | false}"), {});
            return;
        }
        const Status has = table_.status("race.puppet." + std::string(m));
        const bool on = args["on"].as_bool();
        s = !has.ok() ? has : m == "stints" ? live().stints(on, call.conn) : live().tyres(on, call.conn);
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "replays") {
        if (!args["on"].is_bool()) {
            reply(Status::refused("replays takes {\"on\": true | false}"), {});
            return;
        }
        const Status has = table_.status("race.puppet.replays");
        s = has.ok() ? live().replays(args["on"].as_bool(), call.conn) : has;
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "replay") {
        s = live().replay_play(call.args, queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "replay_stop") {
        s = live().replay_stop(queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "laps") {
        if (!args["on"].is_bool()) {
            reply(Status::refused("laps takes {\"on\": true | false}"), {});
            return;
        }
        const Status has = table_.status("race.puppet.laps");
        s = has.ok() ? live().share_laps(args["on"].as_bool(), call.conn) : has;
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "keep_near") {
        if (!args["on"].is_bool()) {
            reply(Status::refused("keep_near takes {\"on\": true | false}"), {});
            return;
        }
        s = live().keep_near(args["on"].as_bool(), call.conn);
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "feed") {
        s = live().puppet_feed(queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "stand") {
        s = live().puppet_stand(call.args, queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "finish") {
        s = live().puppet_finish(call.args, queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "apply") {
        if (!args["frame"].is_object()) {
            reply(Status::refused("apply takes {\"frame\": <the host's race.tick>}"), {});
            return;
        }
        s = live().apply(swofty::json::dump(args["frame"]), queued, call.conn);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "incident_rows") {
        s = live().incident_rows_json(&result);
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "apply_incidents") {
        s = live().incident_rows_apply(swofty::json::dump(args), queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_RACE_PUPPET && m == "incidents") {
        if (!args["on"].is_bool()) {
            reply(Status::refused("incidents takes {\"on\": true | false}"), {});
            return;
        }
        s = live().incidents(args["on"].as_bool(), queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_CAREER_HUMANS && m == "set_human_teams") {
        s = live().set_human_teams(call.args, &result, call.conn);
    } else if (cap == SWOFTY_F1M_CAP_CAREER_HUMANS && m == "human_teams") {
        s = live().human_teams(&result);
    } else if (cap == SWOFTY_F1M_CAP_CAREER_HUMANS && m == "audit") {
        s = live().humans_audit(queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_CAREER_HUMANS && m == "handback") {
        s = live().humans_handback(call.args, queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_CAREER_FLOW && m == "views") {
        s = live().flow_views(queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_CAREER_FLOW && m == "hold") {
        s = live().flow_hold(std::string(args["reason"].as_string()), call.conn);
    } else if (cap == SWOFTY_F1M_CAP_CAREER_FLOW && m == "release") {
        s = live().flow_release(call.conn);
    } else if (cap == SWOFTY_F1M_CAP_CAREER_FLOW && m == "advance_to") {
        if (!args["day"].is_int()) {
            reply(Status::refused("advance_to takes {\"day\": n}"), {});
            return;
        }
        s = live().flow_advance_to(args["day"].as_int(), queued, args["after_save"].as_bool(false));
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_CAREER_FLOW && m == "advance") {
        s = live().flow_advance(queued, args["after_save"].as_bool(false));
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_CAREER_LOOKS && (m == "set" || m == "restore" || m == "status" || m == "probe")) {
        s = m == "set"       ? live().looks_apply(call.args, queued)
            : m == "restore" ? live().looks_restore(queued)
            : m == "probe"   ? live().looks_probe(call.args, queued)
                             : live().looks_status(queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_RACE_RULES && (m == "set" || m == "restore" || m == "status" || m == "probe")) {
        s = m == "set"       ? live().rules_set(call.args, queued)
            : m == "restore" ? live().rules_restore(queued)
            : m == "probe"   ? live().rules_probe(call.args, queued)
                             : live().rules_status(queued);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_CAREER_LIVE && m == "export") {
        auto stage = std::make_shared<ExportStage>();
        auto exported = [reply, stage](const Status &st, std::string bytes) {
            if (!st.ok()) {
                reply(st, {});
                return;
            }
            swofty::json::Object o;
            o["size"] = static_cast<int64_t>(bytes.size());
            o["bytes"] = ws::base64(reinterpret_cast<const uint8_t *>(bytes.data()), bytes.size());
            swofty::json::Error bad;
            if (std::string weekend = stage_json(*stage); !weekend.empty())
                o["weekend"] = swofty::json::parse(weekend, &bad);
            reply(st, swofty::json::dump(swofty::json::Value(std::move(o))));
        };
        s = live().career_export(exported, stage, career_caller(call.addon));
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_CAREER_LIVE && (m == "save_slot" || m == "load_slot")) {
        if (!args["name"].is_string()) {
            reply(Status::refused(m + " takes {\"name\": \"<slot>\"}"), {});
            return;
        }
        s = m == "save_slot" ? live().save_slot(args["name"].as_string(), queued, career_caller(call.addon))
                             : live().load_slot(args["name"].as_string(), queued, call.conn, career_caller(call.addon));
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_CAREER_IMPORT_FILE && m == "import") {
        std::string bytes;
        ImportAs as;
        if (Status st = import_as(args, &as); !st.ok()) {
            reply(st, {});
            return;
        }
        as.backup_for = career_caller(call.addon);
        if (!ws::unbase64(args["bytes"].as_string(), &bytes) || bytes.empty()) {
            reply(Status::refused("import takes {\"bytes\": \"<base64>\"}"), {});
            return;
        }
        s = live().import_file(std::move(bytes), queued, std::move(as), call.conn);
        if (s.ok())
            return;
    } else if (cap == SWOFTY_F1M_CAP_CAREER_LIVE && m == "import") {
        std::string bytes;
        std::string_view mode = args["mode"].as_string("live");
        ImportAs as;
        if (Status st = import_as(args, &as); !st.ok()) {
            reply(st, {});
            return;
        }
        as.backup_for = career_caller(call.addon);
        if (!ws::unbase64(args["bytes"].as_string(), &bytes) || bytes.empty()) {
            reply(Status::refused("import takes {\"bytes\": \"<base64>\", \"mode\": \"live\" | \"reload\" | \"in_place\"}"), {});
            return;
        }
        if (mode == "in_place") {
            as.by = career_caller(call.addon);
            s = live().import_in_place(std::move(bytes), queued, std::move(as), std::string(args["from"].as_string()), call.conn);
            if (!s.ok())
                reply(s, {});
            return;
        }
        s = live().career_import(std::move(bytes),
                                 mode == "reload" ? SWOFTY_F1M_IMPORT_RELOAD
                                 : mode == "live" ? SWOFTY_F1M_IMPORT_LIVE
                                                  : -1,
                                 queued, std::move(as), call.conn);
        if (s.ok())
            return;
    }
    reply(s, result);
}

Status Core::serve(const std::string &name, SwoftyF1mServeFn fn, void *user)
{
    if (name.empty() || !fn)
        return Status::refused("a service needs a name and a function");
    std::lock_guard<std::mutex> lock(serve_m_);
    if (served_.count(name) || relayed_.count(name))
        return Status::refused(name + " is served already");
    served_[name] = {fn, user};
    return Status::good();
}

Status Core::unserve(const std::string &name)
{
    std::lock_guard<std::mutex> lock(serve_m_);
    if (!served_.erase(name))
        return Status::refused(name + " is not served");
    return Status::good();
}

size_t Core::unserve_where(const std::function<bool(void *fn)> &owned)
{
    std::lock_guard<std::mutex> lock(serve_m_);
    size_t dropped = 0;
    for (auto it = served_.begin(); it != served_.end();) {
        if (owned(reinterpret_cast<void *>(it->second.first))) {
            it = served_.erase(it);
            dropped++;
        } else {
            ++it;
        }
    }
    std::lock_guard<std::mutex> subs(subs_m_);
    dropped += std::erase_if(subs_, [&](const auto &e) { return owned(reinterpret_cast<void *>(e.second.fn)); });
    return dropped;
}

Status Core::emit(std::string_view event, std::string_view json, uint64_t except)
{
    if (!json.empty()) {
        swofty::json::Error err;
        swofty::json::parse(json, &err);
        if (!err.ok())
            return Status::refused("the event's data is not JSON");
    }
    std::vector<Subscriber> to;
    {
        std::lock_guard<std::mutex> lock(subs_m_);
        for (const auto &[token, s] : subs_)
            if (s.event == event)
                to.push_back(s);
    }
    std::string ev(event), data(json.empty() ? std::string_view("null") : json);
    for (const auto &s : to)
        s.fn(ev.c_str(), data.c_str(), s.user);
    if (!bridge_)
        return Status::unavailable("bridge");
    bridge_->emit(event, json, except);
    return Status::good();
}

uint32_t Core::subscribe(const std::string &event, SwoftyF1mEventFn fn, void *user)
{
    std::lock_guard<std::mutex> lock(subs_m_);
    uint32_t token = next_token_++;
    subs_[token] = {event, fn, user};
    return token;
}

bool Core::unsubscribe(uint32_t token)
{
    std::lock_guard<std::mutex> lock(subs_m_);
    return subs_.erase(token) != 0;
}

Core &core()
{
    static Core *c = new Core;
    return *c;
}

} // namespace f1m
