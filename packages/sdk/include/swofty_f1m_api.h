/* SPDX-License-Identifier: MIT */
#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The C ABI of Swofty Std native for F1 Manager 2024: what swofty\native\swofty_std.dll offers the plugins addons ship
   with operations.native in swofty.json. Every plugin gets every table, with nothing to list or ask for. A feature puts
   its hooks in the game when the first addon uses it, so one nobody uses changes nothing.

   Conventions, as in swofty_api.h: each table starts with its size and version, and later versions only add
   entries at the end, so a plugin reads an entry only when the table's size covers it (SWOFTY_F1M_HAS). Every call
   answers a SwoftyF1mStatus; its reason is a string the core keeps for the life of the process. A call that needs the
   game thread is queued and answers through its completion callback, on the game thread; the status it returns at
   once is SWOFTY_F1M_OK when it was queued. Events are called on the game thread unless the table says otherwise.

   The core knows the calling plugin by the address its call returns to. A compiler can turn the last call of a function
   into a jump, and the call is then refused as coming from no addon. The C++ headers in swofty_f1m/ see to that; build C
   that calls the tables itself with -fno-optimize-sibling-calls. */

#define SWOFTY_F1M_API_VERSION 1

enum {
    SWOFTY_F1M_OK = 0,
    /* The capability can't run in this game: an unknown build, a conflicting mod, or a site its database does not prove
       on this build. The reason says which ("build", "conflicting mod <name>", the row's id). */
    SWOFTY_F1M_UNAVAILABLE = 1,
    /* The game is in a state where the call is unsafe (days advancing, a save running, a loading screen), or another
       addon has the feature ("in use by <addon id>"); try again later. */
    SWOFTY_F1M_BUSY = 2,
    /* The call is not allowed: a bad argument, a feature a multiplayer room has, or an order the game itself would
       refuse. */
    SWOFTY_F1M_REFUSED = 3,
    /* The call ran and failed; the reason has the detail. */
    SWOFTY_F1M_FAILED = 4,
};

typedef struct SwoftyF1mStatus {
    int code;
    const char *reason;
} SwoftyF1mStatus;

#define SWOFTY_F1M_CAP_GAME "game"
#define SWOFTY_F1M_CAP_CAREER_LIVE "career.live"
#define SWOFTY_F1M_CAP_CAREER_IMPORT_FILE "career.import_file"
#define SWOFTY_F1M_CAP_CAREER_IMPORT_IN_PLACE "career.import_in_place"
#define SWOFTY_F1M_CAP_CAREER_HUMANS "career.humans"
#define SWOFTY_F1M_CAP_CAREER_FLOW "career.flow"
// Reported beside career.flow, for the pipe's advance and advance_to with {"after_save": true}: busy while the game saves, or
// has had an autosave to start for less than 3 s. The hello then lists after_save in advance_args.
#define SWOFTY_F1M_CAP_CAREER_FLOW_AFTER_SAVE "career.flow.after_save"
#define SWOFTY_F1M_CAP_CAREER_LOOKS "career.looks"
#define SWOFTY_F1M_CAP_RACE_RULES "race.rules"
#define SWOFTY_F1M_CAP_RACE_READ "race.read"
#define SWOFTY_F1M_CAP_RACE_CONTROL "race.control"
#define SWOFTY_F1M_CAP_RACE_PUPPET "race.puppet"
#define SWOFTY_F1M_CAP_TRACK_SLOTS "track.slots"

#define SWOFTY_F1M_EVENT_STATE_CHANGED "state_changed"
#define SWOFTY_F1M_EVENT_CAREER_LOADED "career_loaded"
#define SWOFTY_F1M_EVENT_CAREER_UNLOADED "career_unloaded"
#define SWOFTY_F1M_EVENT_DAY_ADVANCED "day_advanced"
#define SWOFTY_F1M_EVENT_WEEKEND_STAGE_CHANGED "weekend_stage_changed"
#define SWOFTY_F1M_EVENT_SESSION_STARTED "session_started"
#define SWOFTY_F1M_EVENT_SESSION_ENDED "session_ended"
#define SWOFTY_F1M_EVENT_CONTINUE_PRESSED "continue_pressed"
#define SWOFTY_F1M_EVENT_ADVANCED "advanced"
#define SWOFTY_F1M_EVENT_DEADLINE_HANDLED "deadline_handled"
#define SWOFTY_F1M_EVENT_RACE_TICK "race.tick"
#define SWOFTY_F1M_EVENT_RACE_POSE "race.pose"
#define SWOFTY_F1M_EVENT_RACE_LOCAL_COMMAND "race.local_command"
#define SWOFTY_F1M_EVENT_RACE_PUPPET_FEED "race.puppet_feed"

/* What a queued call answers: its status, and its result (JSON text, or the career's bytes for an export) which the
   callback copies if it keeps it. */
typedef void (*SwoftyF1mDoneFn)(SwoftyF1mStatus status, const void *data, size_t size, void *user);
/* An event: its name and its data as JSON text. */
typedef void (*SwoftyF1mEventFn)(const char *event, const char *json, void *user);
typedef void (*SwoftyF1mJobFn)(void *user);

/* Whether a table read through a pointer `t` has the entry `field`. */
#define SWOFTY_F1M_HAS(t, type, field) ((t) && (t)->size >= offsetof(type, field) + sizeof((t)->field))

/* The game: capabilities, state, events and the game thread. Table version 1.
   capability: the status of a capability by name (SWOFTY_F1M_CAP_*).
   state: game.state() as JSON ({ build, screen, career_loaded, team_id, day, advancing, saving, weekend_stage,
   in_session }) into json (cap bytes, NUL-terminated); *len gets the length it needs.
   subscribe / unsubscribe: an event callback (SWOFTY_F1M_EVENT_*), called on the game thread. Unsubscribe on the game
   thread too, for example in a post job: from another thread the callback may still run once afterwards, so keep what
   user points at until then.
   post: runs job on the game thread at the next engine tick.
   build: the running exe's SHA-256, 64 hex digits.
   session_nonce: the nonce of the session grant the launcher wrote for this start, "" without one.
   granted: 1 when the session grant covers the capability.
   log: a line in the core's log, which ends up in the launcher's session folder. Any thread.
   Version 2:
   release: gives back what the calling addon holds of a capability (career.live, career.flow, career.humans,
   race.control, race.puppet). The first call that changes the game through one of them takes it for the addon, and
   until it is released another addon's gets SWOFTY_F1M_BUSY. Reading never takes one. */
#define SWOFTY_F1M_GAME_VERSION 2
typedef struct SwoftyF1mGame {
    uint32_t size;
    uint32_t version;
    SwoftyF1mStatus (*capability)(const char *name);
    SwoftyF1mStatus (*state)(char *json, size_t cap, size_t *len);
    SwoftyF1mStatus (*subscribe)(const char *event, SwoftyF1mEventFn fn, void *user, uint32_t *token);
    SwoftyF1mStatus (*unsubscribe)(uint32_t token);
    SwoftyF1mStatus (*post)(SwoftyF1mJobFn job, void *user);
    const char *(*build)(void);
    const char *(*session_nonce)(void);
    int (*granted)(const char *capability);
    void (*log)(const char *line);
    SwoftyF1mStatus (*release)(const char *capability);
} SwoftyF1mGame;

#define SWOFTY_F1M_IMPORT_LIVE 0
#define SWOFTY_F1M_IMPORT_RELOAD 1

/* The career (career.live and career.flow). Table version 1. Every call is queued for the game thread.
   export_live: the live career database's bytes, through the game's own export under the save handler's lock.
   import_live: replaces the live career with bytes, mode SWOFTY_F1M_IMPORT_LIVE or SWOFTY_F1M_IMPORT_RELOAD. A live import that touches what the game only rebuilds on load is refused with reload
   suggested.
   save_slot / load_slot: the game's own save and load into slots of the calling addon, which no other addon reaches. A
   name is 1 to 32 of a-z, 0-9, _ and -, and does not begin with mp-.
   import_live and load_slot back up the running career first, and the player's autosave when it is of another career, in
   the launcher's folder of career backups. When that fails they answer unavailable or failed and the career stays. The
   game autosaves the new career like any other.
   flow_hold / flow_release: keeps the player's Continue (reported as SWOFTY_F1M_EVENT_CONTINUE_PRESSED) instead of
   advancing, showing reason on the SWOFTY menu.
   flow_advance_to: runs days until `day` or until the game stops by itself (SWOFTY_F1M_EVENT_ADVANCED).
   flow_close_blockers: clears the known stall causes through the game's own paths.
   Version 2 (career.humans):
   set_human_teams: [team_id, ...] the game's AI stops managing, from the next day or career load on.
   human_teams: the team ids in effect now, as JSON into json (cap bytes); *len gets the length it needs.
   Version 3 (career.flow):
   flow_advance: runs days as the player's Continue does, until the game stops by itself; done gets
   {day, stopped_by} (SWOFTY_F1M_EVENT_ADVANCED), stopped_by "game" or "blocker". */
#define SWOFTY_F1M_CAREER_VERSION 3
typedef struct SwoftyF1mCareer {
    uint32_t size;
    uint32_t version;
    SwoftyF1mStatus (*export_live)(SwoftyF1mDoneFn done, void *user);
    SwoftyF1mStatus (*import_live)(const void *bytes, size_t size, int mode, SwoftyF1mDoneFn done, void *user);
    SwoftyF1mStatus (*save_slot)(const char *name, SwoftyF1mDoneFn done, void *user);
    SwoftyF1mStatus (*load_slot)(const char *name, SwoftyF1mDoneFn done, void *user);
    SwoftyF1mStatus (*flow_hold)(const char *reason);
    SwoftyF1mStatus (*flow_release)(void);
    SwoftyF1mStatus (*flow_advance_to)(int64_t day, SwoftyF1mDoneFn done, void *user);
    SwoftyF1mStatus (*flow_close_blockers)(SwoftyF1mDoneFn done, void *user);
    SwoftyF1mStatus (*set_human_teams)(const char *json);
    SwoftyF1mStatus (*human_teams)(char *json, size_t cap, size_t *len);
    SwoftyF1mStatus (*flow_advance)(SwoftyF1mDoneFn done, void *user);
} SwoftyF1mCareer;

/* The race (race.read, race.control and race.puppet). Table version 1. JSON in and out, in the shapes of
   STD-native.md.
   frame: one race.read snapshot into json (cap bytes); *len gets the length it needs.
   set_controllers: { "<car index>": "player" | "ai" | "remote" }, applied as the sim sets up its cars at each
   session load (a call during a running session applies from the next session); or { "teams": { "<career team id>":
   mode } }, which holds from the next sim step on: the core finds each team's cars in the session's own table and
   changes nothing while that does not read. A frame's cars then carry their "team_id".
   command: a team order to any car through the game's own handlers, queued; car -1 for a session-wide command
   (playback_rate, args {"value": rate}).
   no_pause_layers: [layers] whose modal screens stop pausing the sim while set; a layer is the game's pause layer id or
   a name: pit_options, strategy, notifications, car_modals. A list given over the bridge ends with its connection.
   A race.tick has a "recording" only while a controller map is set.
   puppet_apply: frame_json is the host's race.tick event with its "recording"; poses_json is unused. Needs
   race.puppet.writes to be ok too.
   puppet_end: a race that shows the host's already stands still from then on; this game never computes the rest of it.
   SWOFTY_F1M_EVENT_RACE_PUPPET_FEED says what it shows and why it stopped.
   puppet_*: race.puppet; set_controllers, command and no_pause_layers: race.control (see game.release). */
#define SWOFTY_F1M_RACE_VERSION 1
typedef struct SwoftyF1mRace {
    uint32_t size;
    uint32_t version;
    SwoftyF1mStatus (*frame)(char *json, size_t cap, size_t *len);
    SwoftyF1mStatus (*set_controllers)(const char *json);
    SwoftyF1mStatus (*command)(int32_t car, const char *command, const char *args_json, SwoftyF1mDoneFn done, void *user);
    SwoftyF1mStatus (*no_pause_layers)(const char *json);
    SwoftyF1mStatus (*puppet_begin)(void);
    SwoftyF1mStatus (*puppet_end)(void);
    SwoftyF1mStatus (*puppet_apply)(const char *frame_json, const char *poses_json);
    SwoftyF1mStatus (*puppet_incidents)(int off);
} SwoftyF1mRace;

/* A call from JS to a plugin's service: answer it through done, once, from any thread. */
typedef void (*SwoftyF1mServeFn)(const char *method, const char *args_json, SwoftyF1mDoneFn done, void *call, void *user);

/* The bridge to the JS std (std.native in game). Table version 1. Any thread.
   emit: an event to every connected page (std.native.on(event)).
   serve / unserve: answers std.native.call("plugin:<name>", method, args) with fn; `name` is the plugin's own. */
#define SWOFTY_F1M_BRIDGE_VERSION 1
typedef struct SwoftyF1mBridge {
    uint32_t size;
    uint32_t version;
    SwoftyF1mStatus (*emit)(const char *event, const char *json);
    SwoftyF1mStatus (*serve)(const char *name, SwoftyF1mServeFn fn, void *user);
    SwoftyF1mStatus (*unserve)(const char *name);
} SwoftyF1mBridge;

/* The calling addon's options, as the player set them. Table version 1. Any thread.
   json: every option's value, { "<id>": value }, into json (cap bytes); *len gets the length it needs.
   toggle / number / text: one option; SWOFTY_F1M_REFUSED for an id the addon does not have or a value of another type.
   An option changed in the launcher applies at the next start of the game. */
#define SWOFTY_F1M_SETTINGS_VERSION 1
typedef struct SwoftyF1mSettings {
    uint32_t size;
    uint32_t version;
    SwoftyF1mStatus (*json)(char *json, size_t cap, size_t *len);
    SwoftyF1mStatus (*toggle)(const char *id, int *out);
    SwoftyF1mStatus (*number)(const char *id, double *out);
    SwoftyF1mStatus (*text)(const char *id, char *out, size_t cap, size_t *len);
} SwoftyF1mSettings;

/* The calling addon's own files, in its data folder, which updates and restores leave alone. Table version 1. Any
   thread. A path is relative, with / between its parts; one that leaves the folder is refused.
   read: up to cap bytes into buf; *len gets the file's size. write replaces the file in one step, append adds to it.
   list: the names in a folder, one per line, folders with a / at the end. */
#define SWOFTY_F1M_STORAGE_VERSION 1
typedef struct SwoftyF1mStorage {
    uint32_t size;
    uint32_t version;
    SwoftyF1mStatus (*read)(const char *path, void *buf, size_t cap, size_t *len);
    SwoftyF1mStatus (*write)(const char *path, const void *data, size_t len);
    SwoftyF1mStatus (*append)(const char *path, const void *data, size_t len);
    SwoftyF1mStatus (*remove)(const char *path);
    SwoftyF1mStatus (*list)(const char *dir, char *buf, size_t cap, size_t *len);
} SwoftyF1mStorage;

/* The tracks addons added. Strings are the core's and live as long as the process. */
typedef struct SwoftyF1mTrack {
    /* The TrackID in the game and in careers of this install; another player's game may have another. */
    int32_t id;
    /* The track in every install: "<addon id>/<record key>". */
    const char *key;
    /* Its ERaceTrack enumerator, without the ERaceTrack:: part. */
    const char *enum_name;
    const char *name;
    const char *addon;
    const char *version;
    /* SHA-256 of the track's record and the files it uses, 64 hex digits: equal in two games that race the same track. */
    const char *hash;
} SwoftyF1mTrack;

/* The added tracks. Table version 1. Any thread.
   count: how many, 0 when the game could not take them (game.capability("track.slots") says why).
   at: the one at index, by id; the pointer stays good. by_id / by_key: NULL when there is none. */
#define SWOFTY_F1M_TRACKS_VERSION 1
typedef struct SwoftyF1mTracks {
    uint32_t size;
    uint32_t version;
    uint32_t (*count)(void);
    const SwoftyF1mTrack *(*at)(uint32_t index);
    const SwoftyF1mTrack *(*by_id)(int32_t id);
    const SwoftyF1mTrack *(*by_key)(const char *key);
} SwoftyF1mTracks;

/* An Unreal object. It is a slot and a serial number, never a pointer, so one whose object the engine has destroyed is
   refused instead of read. 0 is no object. */
typedef uint64_t SwoftyF1mObject;

/* A function hook: `args` is the function's parameter struct as JSON. A pre hook that returns 0 keeps the game's function
   from running; a post hook's return value is not used. On the game thread. */
typedef int (*SwoftyF1mFunctionFn)(SwoftyF1mObject self, const char *args_json, void *user);

/* The game's Unreal objects by name. Table version 1. Every entry but unhook is for the game thread (an event, a hook, or
   a game.post job); elsewhere it answers SWOFTY_F1M_BUSY.
   find: the first live object of a class ("RaceSimManager", without its U or A) and, when name is not NULL, of that name.
   all: every live object of a class or of one that derives from it: up to cap into out, *count gets how many there are.
   path: "/Script/RaceSim.RaceSimManager:Function" or an object's full path into out.
   get / set: a property by name, "A.B" into a struct and "A[2]" into an array, as JSON. set takes numbers, bools, enums,
   names and objects; it refuses a value that does not fit.
   call: a UFunction by name through ProcessEvent, its parameters by name in args_json; result_json gets the return value
   and out parameters.
   hook: pre and post (either may be NULL) around every ProcessEvent call of "/Script/<Package>.<Class>:<Function>".
   Hooks run by priority, highest first, then in load order. unhook: any thread.
   property: the address, size and Unreal type name of a property, for a plugin that reads it often. The address is good
   until the game thread returns to the engine. */
#define SWOFTY_F1M_UE_VERSION 1
typedef struct SwoftyF1mUe {
    uint32_t size;
    uint32_t version;
    SwoftyF1mStatus (*find)(const char *cls, const char *name, SwoftyF1mObject *out);
    SwoftyF1mStatus (*all)(const char *cls, SwoftyF1mObject *out, size_t cap, size_t *count);
    SwoftyF1mStatus (*path)(SwoftyF1mObject obj, char *out, size_t cap, size_t *len);
    SwoftyF1mStatus (*get)(SwoftyF1mObject obj, const char *property, char *json, size_t cap, size_t *len);
    SwoftyF1mStatus (*set)(SwoftyF1mObject obj, const char *property, const char *json);
    SwoftyF1mStatus (*call)(SwoftyF1mObject obj, const char *function, const char *args_json, char *result_json, size_t cap,
                            size_t *len);
    SwoftyF1mStatus (*hook)(const char *function, SwoftyF1mFunctionFn pre, SwoftyF1mFunctionFn post, void *user,
                            int32_t priority, uint32_t *token);
    SwoftyF1mStatus (*unhook)(uint32_t token);
    SwoftyF1mStatus (*property)(SwoftyF1mObject obj, const char *property, void **at, uint32_t *size, char *type,
                                size_t type_cap);
} SwoftyF1mUe;

/* Hooks on the game's native functions, for what no other table covers. Table version 1. Any thread.
   resolve: the address of a target: a row of the core's database ("race.sim_step"), or a byte pattern
   ("sig:48 8B ?? 05") that matches the game's code exactly once.
   wrap: calls handler in place of the target; *orig is what the handler calls to go on, with the target's own signature.
   Several addons may wrap one target: the highest priority runs first, then load order, and the game's function last.
   *orig is set before the hook goes in.
   unwrap: takes the calling addon's hook out of the chain. */
#define SWOFTY_F1M_MIXIN_VERSION 1
typedef struct SwoftyF1mMixin {
    uint32_t size;
    uint32_t version;
    SwoftyF1mStatus (*resolve)(const char *target, uintptr_t *out);
    SwoftyF1mStatus (*wrap)(const char *target, void *handler, int32_t priority, void **orig, uint32_t *token);
    SwoftyF1mStatus (*unwrap)(uint32_t token);
} SwoftyF1mMixin;

/* Where the calling addon's folders are, in UTF-8. The strings live as long as the process. Table version 1. Any thread.
   addon_dir: its installed files, read only. data_dir: what storage reads and writes. */
#define SWOFTY_F1M_PATHS_VERSION 1
typedef struct SwoftyF1mPaths {
    uint32_t size;
    uint32_t version;
    const char *(*addon_dir)(void);
    const char *(*data_dir)(void);
} SwoftyF1mPaths;

/* What the core hands a plugin at load. Table version 2; version 1 ended at bridge. */
#define SWOFTY_F1M_HOST_VERSION 2
typedef struct SwoftyF1mHost {
    uint32_t size;
    uint32_t version;
    /* The plugin's file name, such as "swofty.mp.dll". */
    const char *plugin;
    const SwoftyF1mGame *game;
    const SwoftyF1mCareer *career;
    const SwoftyF1mRace *race;
    const SwoftyF1mBridge *bridge;
    /* The id of the addon the plugin came with. */
    const char *addon;
    const SwoftyF1mSettings *settings;
    const SwoftyF1mStorage *storage;
    const SwoftyF1mTracks *tracks;
    const SwoftyF1mUe *ue;
    const SwoftyF1mMixin *mixin;
    const SwoftyF1mPaths *paths;
} SwoftyF1mHost;

typedef int (*SwoftyF1mPluginLoadFn)(const SwoftyF1mHost *host);
typedef void (*SwoftyF1mPluginUnloadFn)(void);
typedef const SwoftyF1mGame *(*SwoftyF1mCoreGameFn)(void);
typedef const SwoftyF1mCareer *(*SwoftyF1mCoreCareerFn)(void);
typedef const SwoftyF1mRace *(*SwoftyF1mCoreRaceFn)(void);
typedef const SwoftyF1mBridge *(*SwoftyF1mCoreBridgeFn)(void);

#if defined(_WIN32)
#define SWOFTY_F1M_EXPORT __declspec(dllexport)
#else
#define SWOFTY_F1M_EXPORT __attribute__((visibility("default")))
#endif

/* The core's exports. */
SWOFTY_F1M_EXPORT const SwoftyF1mGame *SwoftyF1mCoreGame(void);
SWOFTY_F1M_EXPORT const SwoftyF1mCareer *SwoftyF1mCoreCareer(void);
SWOFTY_F1M_EXPORT const SwoftyF1mRace *SwoftyF1mCoreRace(void);
SWOFTY_F1M_EXPORT const SwoftyF1mBridge *SwoftyF1mCoreBridge(void);

/* A plugin's exports: swofty_f1m_plugin_load runs once the core is up, on the loader's thread, and returns 0 to stay
   loaded; anything else, or a fault in it, unloads it, after swofty_f1m_plugin_unload and after the core drops the
   services it served. A plugin that stays loaded stays until the game exits, which calls neither. */
SWOFTY_F1M_EXPORT int swofty_f1m_plugin_load(const SwoftyF1mHost *host);
SWOFTY_F1M_EXPORT void swofty_f1m_plugin_unload(void);

#ifdef __cplusplus
}
#endif
