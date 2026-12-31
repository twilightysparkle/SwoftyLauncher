// The plugin ABI's tables (swofty_f1m_api.h) over the core. Every game-touching entry first asks the capability table
// (the capability's status, the rows the method needs, and for a session-scoped method the session grant), then runs
// on Live; queued calls answer through their done callback, and only when the entry itself answered ok.
#include <cstring>
#include <list>
#include <mutex>

#include "core.hpp"
#include "live.hpp"
#include "log.hpp"
#include "mixin.hpp"
#include "plugins.hpp"
#include "queue.hpp"
#include "ue_table.hpp"

namespace f1m {

namespace {

// The plugin an entry was called from. Only an entry itself may ask: its return address is in the plugin's image.
#define CALLER f1m::plugins().at(reinterpret_cast<uintptr_t>(__builtin_return_address(0)))

Status allowed(const Plugin *caller, const char *capability, const char *method)
{
    return core().admit(capability, method, caller ? caller->addon : std::string(), 0, true);
}

std::string career_caller(const Plugin *caller) { return core().career_caller(caller ? caller->addon : std::string()); }

const Plugin NO_PLUGIN;

Status known(const Plugin *caller)
{
    return caller ? Status::good() : Status::refused("the call does not come from a plugin the core loaded");
}

SwoftyF1mStatus write_json(const Status &s, const std::string &out, char *json, size_t cap, size_t *len)
{
    if (len)
        *len = s.ok() ? out.size() : 0;
    if (json && cap)
        json[0] = 0;
    if (!s.ok())
        return to_c(s);
    if (!json || cap <= out.size())
        return to_c(Status::refused("the JSON needs " + std::to_string(out.size() + 1) + " bytes"));
    std::memcpy(json, out.data(), out.size() + 1);
    return to_c(s);
}

// An entry the core has no code for yet: its checks, then unavailable: the row it waits on.
SwoftyF1mStatus pending(const Plugin *caller, const char *capability, const char *method, const char *row)
{
    Status s = allowed(caller, capability, method);
    return to_c(s.ok() ? Status::unavailable(row) : s);
}

Live::Done answer(SwoftyF1mDoneFn done, void *user)
{
    return [done, user](const Status &s, std::string result) {
        if (done)
            done(to_c(s), result.data(), result.size(), user);
    };
}

SwoftyF1mStatus game_capability(const char *name) { return to_c(core().offered(name ? name : "")); }

SwoftyF1mStatus game_state(char *json, size_t cap, size_t *len)
{
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_GAME, "state");
    return write_json(s, s.ok() ? live().last_state() : std::string(), json, cap, len);
}

SwoftyF1mStatus game_subscribe(const char *event, SwoftyF1mEventFn fn, void *user, uint32_t *token)
{
    if (token)
        *token = 0;
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_GAME, "subscribe");
    if (!s.ok())
        return to_c(s);
    if (!event || !*event || !fn)
        return to_c(Status::refused("a subscription needs an event and a function"));
    if (const auto cap = capability_of_event(event); !cap.empty() && core().api_on())
        if (Status on = core().take(cap); !on.ok())
            return to_c(on);
    uint32_t t = core().subscribe(event, fn, user);
    if (token)
        *token = t;
    return to_c(Status::good());
}

SwoftyF1mStatus game_unsubscribe(uint32_t token)
{
    return to_c(core().unsubscribe(token) ? Status::good() : Status::refused("no subscription has that token"));
}

SwoftyF1mStatus game_post(SwoftyF1mJobFn job, void *user)
{
    if (!job)
        return to_c(Status::refused("no job"));
    const auto at = reinterpret_cast<uintptr_t>(job);
    return to_c(game_queue().post([job, user, at, owner = plugins().at(at)] {
        if (plugins().at(at) == owner)
            job(user);
    }));
}

const char *game_build() { return intern(core().build_sha()); }

const char *game_session_nonce()
{
    const Plugin *from = CALLER;
    const Grant *g = core().grant();
    // It lets a connection serve and speak as the launcher, so in a room only the room's addon has it.
    const bool mine = !core().api_on() || !core().in_room() || (from && from->addon == ROOM_ADDON);
    return intern(g && mine ? g->nonce : std::string());
}

int game_granted(const char *capability)
{
    const Grant *g = core().grant();
    return g && capability && g->covers(capability);
}

void game_log(const char *line)
{
    if (!line)
        return;
    const Plugin *from = CALLER;
    log().line("%s: %s", from ? from->addon.c_str() : "plugin", line);
}

SwoftyF1mStatus game_release(const char *capability)
{
    const Plugin *from = CALLER;
    Status s = known(from);
    if (s.ok())
        core().release(capability ? capability : "", from->addon);
    return to_c(s);
}

const swofty::json::Value *option(const Plugin &p, const char *id) { return p.options.find(id ? id : ""); }

Status no_option(const char *id, const char *kind)
{
    return Status::refused("the addon has no " + std::string(kind) + " option \"" + (id ? id : "") + "\"");
}

SwoftyF1mStatus settings_json(char *json, size_t cap, size_t *len)
{
    const Plugin *from = CALLER;
    Status s = known(from);
    return write_json(s, s.ok() ? swofty::json::dump(swofty::json::Value(from->options)) : std::string(), json, cap, len);
}

SwoftyF1mStatus settings_toggle(const char *id, int *out)
{
    const Plugin *from = CALLER;
    if (Status s = known(from); !s.ok())
        return to_c(s);
    const auto *v = option(*from, id);
    if (!v || !v->is_bool() || !out)
        return to_c(no_option(id, "toggle"));
    *out = v->as_bool();
    return to_c(Status::good());
}

SwoftyF1mStatus settings_number(const char *id, double *out)
{
    const Plugin *from = CALLER;
    if (Status s = known(from); !s.ok())
        return to_c(s);
    const auto *v = option(*from, id);
    if (!v || !v->is_number() || !out)
        return to_c(no_option(id, "number"));
    *out = v->as_double();
    return to_c(Status::good());
}

SwoftyF1mStatus settings_text(const char *id, char *out, size_t cap, size_t *len)
{
    const Plugin *from = CALLER;
    Status s = known(from);
    const auto *v = s.ok() ? option(*from, id) : nullptr;
    if (s.ok() && (!v || !v->is_string()))
        s = no_option(id, "text or choice");
    return write_json(s, s.ok() ? std::string(v->as_string()) : std::string(), out, cap, len);
}

SwoftyF1mStatus storage_table_read(const char *path, void *buf, size_t cap, size_t *len)
{
    const Plugin *from = CALLER;
    Status s = known(from);
    return to_c(s.ok() ? storage_read(*from, path ? path : "", buf, cap, len) : s);
}

SwoftyF1mStatus storage_table_write(const char *path, const void *data, size_t len)
{
    const Plugin *from = CALLER;
    Status s = known(from);
    return to_c(s.ok() ? storage_write(*from, path ? path : "", data, len, false) : s);
}

SwoftyF1mStatus storage_table_append(const char *path, const void *data, size_t len)
{
    const Plugin *from = CALLER;
    Status s = known(from);
    return to_c(s.ok() ? storage_write(*from, path ? path : "", data, len, true) : s);
}

SwoftyF1mStatus storage_table_remove(const char *path)
{
    const Plugin *from = CALLER;
    Status s = known(from);
    return to_c(s.ok() ? storage_remove(*from, path ? path : "") : s);
}

SwoftyF1mStatus storage_table_list(const char *dir, char *buf, size_t cap, size_t *len)
{
    const Plugin *from = CALLER;
    Status s = known(from);
    std::string names;
    if (s.ok())
        s = storage_list(*from, dir ? dir : "", &names);
    return write_json(s, names, buf, cap, len);
}

bool has_tracks() { return core().status(SWOFTY_F1M_CAP_TRACK_SLOTS).ok(); }

uint32_t tracks_count() { return has_tracks() ? static_cast<uint32_t>(plugins().tracks().size()) : 0; }

const SwoftyF1mTrack *tracks_at(uint32_t index) { return index < tracks_count() ? &plugins().tracks()[index] : nullptr; }

const SwoftyF1mTrack *tracks_by_id(int32_t id)
{
    for (uint32_t i = 0; i < tracks_count(); i++)
        if (plugins().tracks()[i].id == id)
            return &plugins().tracks()[i];
    return nullptr;
}

const SwoftyF1mTrack *tracks_by_key(const char *key)
{
    for (uint32_t i = 0; key && i < tracks_count(); i++)
        if (std::strcmp(plugins().tracks()[i].key, key) == 0)
            return &plugins().tracks()[i];
    return nullptr;
}

const char *paths_addon_dir()
{
    const Plugin *from = CALLER;
    return intern((from ? *from : NO_PLUGIN).dir);
}

const char *paths_data_dir()
{
    const Plugin *from = CALLER;
    return intern((from ? *from : NO_PLUGIN).data);
}

SwoftyF1mStatus career_export(SwoftyF1mDoneFn done, void *user)
{
    const Plugin *caller = CALLER;
    Status s = allowed(caller, SWOFTY_F1M_CAP_CAREER_LIVE, "export");
    return to_c(s.ok() ? live().career_export(answer(done, user), nullptr, career_caller(caller)) : s);
}

SwoftyF1mStatus career_import(const void *bytes, size_t size, int mode, SwoftyF1mDoneFn done, void *user)
{
    const Plugin *caller = CALLER;
    Status s = allowed(caller, SWOFTY_F1M_CAP_CAREER_LIVE, "import");
    if (s.ok() && (!bytes || !size))
        s = Status::refused("an import needs the image's bytes");
    if (!s.ok())
        return to_c(s);
    return to_c(live().career_import(std::string(static_cast<const char *>(bytes), size), mode, answer(done, user),
                                     {{}, false, career_caller(caller)}));
}

SwoftyF1mStatus career_slot(const Plugin *caller, const char *method, const char *name, SwoftyF1mDoneFn done, void *user)
{
    Status s = allowed(caller, SWOFTY_F1M_CAP_CAREER_LIVE, method);
    if (s.ok() && !name)
        s = Status::refused("a slot needs a name");
    if (!s.ok())
        return to_c(s);
    bool load = std::strcmp(method, "load_slot") == 0;
    return to_c(load ? live().load_slot(name, answer(done, user), 0, career_caller(caller))
                     : live().save_slot(name, answer(done, user), career_caller(caller)));
}
SwoftyF1mStatus career_save_slot(const char *name, SwoftyF1mDoneFn done, void *user)
{
    return career_slot(CALLER, "save_slot", name, done, user);
}
SwoftyF1mStatus career_load_slot(const char *name, SwoftyF1mDoneFn done, void *user)
{
    return career_slot(CALLER, "load_slot", name, done, user);
}
SwoftyF1mStatus flow_hold(const char *reason)
{
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_CAREER_FLOW, "hold");
    return to_c(s.ok() ? live().flow_hold(reason ? reason : "") : s);
}

SwoftyF1mStatus flow_release()
{
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_CAREER_FLOW, "release");
    return to_c(s.ok() ? live().flow_release() : s);
}

SwoftyF1mStatus flow_advance_to(int64_t day, SwoftyF1mDoneFn done, void *user)
{
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_CAREER_FLOW, "advance_to");
    return to_c(s.ok() ? live().flow_advance_to(day, answer(done, user)) : s);
}

SwoftyF1mStatus flow_advance(SwoftyF1mDoneFn done, void *user)
{
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_CAREER_FLOW, "advance");
    return to_c(s.ok() ? live().flow_advance(answer(done, user)) : s);
}

SwoftyF1mStatus flow_close_blockers(SwoftyF1mDoneFn, void *)
{
    return pending(CALLER, SWOFTY_F1M_CAP_CAREER_FLOW, "close_blockers", "career.flow.blocker_args");
}

SwoftyF1mStatus career_set_human_teams(const char *json)
{
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_CAREER_HUMANS, "set_human_teams");
    std::string result;
    return to_c(s.ok() ? live().set_human_teams(json ? json : "", &result) : s);
}

SwoftyF1mStatus career_human_teams(char *json, size_t cap, size_t *len)
{
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_CAREER_HUMANS, "human_teams");
    std::string out;
    if (s.ok())
        s = live().human_teams(&out);
    return write_json(s, out, json, cap, len);
}

SwoftyF1mStatus race_frame(char *json, size_t cap, size_t *len)
{
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_RACE_READ, "frame");
    std::string out;
    if (s.ok())
        s = live().frame(&out);
    return write_json(s, out, json, cap, len);
}

SwoftyF1mStatus race_set_controllers(const char *json)
{
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_RACE_CONTROL, "set_controllers");
    std::string result;
    return to_c(s.ok() ? live().set_controllers(json ? json : "", &result) : s);
}

SwoftyF1mStatus race_command(int32_t car, const char *command, const char *args, SwoftyF1mDoneFn done, void *user)
{
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_RACE_CONTROL, "command");
    return to_c(s.ok() ? live().command(car, command ? command : "", args ? args : "", answer(done, user)) : s);
}

SwoftyF1mStatus race_no_pause_layers(const char *json)
{
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_RACE_CONTROL, "no_pause_layers");
    return to_c(s.ok() ? live().no_pause_layers(json ? json : "") : s);
}

SwoftyF1mStatus puppet_begin()
{
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_RACE_PUPPET, "begin");
    return to_c(s.ok() ? live().puppet(true) : s);
}

SwoftyF1mStatus puppet_end()
{
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_RACE_PUPPET, "end");
    return to_c(s.ok() ? live().puppet(false) : s);
}

SwoftyF1mStatus puppet_apply(const char *frame, const char *)
{
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_RACE_PUPPET, "apply");
    if (s.ok() && !frame)
        s = Status::refused("apply needs the host's frame");
    return to_c(s.ok() ? live().apply(frame, [](const Status &, std::string) {}) : s);
}

SwoftyF1mStatus puppet_incidents(int off)
{
    Status s = allowed(CALLER, SWOFTY_F1M_CAP_RACE_PUPPET, "incidents");
    return to_c(s.ok() ? live().incidents(off == 0, [](const Status &, std::string) {}) : s);
}

SwoftyF1mStatus bridge_emit(const char *event, const char *json)
{
    if (!event || !*event)
        return to_c(Status::refused("an event needs a name"));
    // The room's launcher and pages take the core's events for the game's.
    const Plugin *from = CALLER;
    if (core().api_on() && core().in_room() &&
        !(from && (from->addon == ROOM_ADDON || std::string_view(event).starts_with(from->addon + "."))))
        return to_c(Status::refused("not in a room: an addon sends only events that start with its id and a dot"));
    return to_c(core().emit(event, json ? json : ""));
}

SwoftyF1mStatus bridge_serve(const char *name, SwoftyF1mServeFn fn, void *user)
{
    const Plugin *from = CALLER;
    const std::string_view as = name ? name : "";
    if (from && as != from->addon && !as.starts_with(from->addon + "."))
        return to_c(Status::refused("a plugin serves its addon's id, or a name that starts with it and a dot"));
    return to_c(core().serve(std::string(as), fn, user));
}
SwoftyF1mStatus bridge_unserve(const char *name) { return to_c(core().unserve(name ? name : "")); }

const SwoftyF1mGame GAME = {
    sizeof(SwoftyF1mGame),
    SWOFTY_F1M_GAME_VERSION,
    game_capability,
    game_state,
    game_subscribe,
    game_unsubscribe,
    game_post,
    game_build,
    game_session_nonce,
    game_granted,
    game_log,
    game_release,
};

const SwoftyF1mCareer CAREER = {
    sizeof(SwoftyF1mCareer),
    SWOFTY_F1M_CAREER_VERSION,
    career_export,
    career_import,
    career_save_slot,
    career_load_slot,
    flow_hold,
    flow_release,
    flow_advance_to,
    flow_close_blockers,
    career_set_human_teams,
    career_human_teams,
    flow_advance,
};

const SwoftyF1mRace RACE = {
    sizeof(SwoftyF1mRace), SWOFTY_F1M_RACE_VERSION, race_frame,   race_set_controllers,
    race_command,          race_no_pause_layers,    puppet_begin, puppet_end,
    puppet_apply,          puppet_incidents,
};

const SwoftyF1mBridge BRIDGE = {sizeof(SwoftyF1mBridge), SWOFTY_F1M_BRIDGE_VERSION, bridge_emit, bridge_serve, bridge_unserve};

const SwoftyF1mSettings SETTINGS = {
    sizeof(SwoftyF1mSettings), SWOFTY_F1M_SETTINGS_VERSION, settings_json, settings_toggle, settings_number, settings_text};

const SwoftyF1mStorage STORAGE = {sizeof(SwoftyF1mStorage), SWOFTY_F1M_STORAGE_VERSION, storage_table_read, storage_table_write,
                                  storage_table_append,     storage_table_remove,       storage_table_list};

const SwoftyF1mTracks TRACKS = {
    sizeof(SwoftyF1mTracks), SWOFTY_F1M_TRACKS_VERSION, tracks_count, tracks_at, tracks_by_id, tracks_by_key};

const SwoftyF1mPaths PATHS = {sizeof(SwoftyF1mPaths), SWOFTY_F1M_PATHS_VERSION, paths_addon_dir, paths_data_dir};

} // namespace

const SwoftyF1mHost *host_for(const char *plugin)
{
    static std::mutex m;
    static std::list<SwoftyF1mHost> *hosts = new std::list<SwoftyF1mHost>;
    std::lock_guard<std::mutex> lock(m);
    const Plugin *mine = plugins().named(plugin ? plugin : "");
    hosts->push_back({sizeof(SwoftyF1mHost), SWOFTY_F1M_HOST_VERSION, intern(plugin ? plugin : ""), &GAME, &CAREER, &RACE,
                      &BRIDGE, intern(mine ? mine->addon : std::string()), &SETTINGS, &STORAGE, &TRACKS, ue_table(),
                      mixin_table(), &PATHS});
    return &hosts->back();
}

} // namespace f1m

extern "C" {
SWOFTY_F1M_EXPORT const SwoftyF1mGame *SwoftyF1mCoreGame(void) { return &f1m::GAME; }
SWOFTY_F1M_EXPORT const SwoftyF1mCareer *SwoftyF1mCoreCareer(void) { return &f1m::CAREER; }
SWOFTY_F1M_EXPORT const SwoftyF1mRace *SwoftyF1mCoreRace(void) { return &f1m::RACE; }
SWOFTY_F1M_EXPORT const SwoftyF1mBridge *SwoftyF1mCoreBridge(void) { return &f1m::BRIDGE; }
}
