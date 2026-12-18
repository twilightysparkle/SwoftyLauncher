#pragma once
#include <array>
#include <cstdint>
#include <functional>
#include <map>
#include <set>
#include <string>
#include <string_view>
#include <vector>

#include <swofty/json.hpp>

#include "platform.hpp"
#include "status.hpp"
#include "ue.hpp"

// career.looks: the car look of a season career, written through reflection and put back to stock by the restore command.
// No hook is needed (two optional ones serve the car writes, see set_setup_hooks): assets load through the game's own loader (UKismetSystemLibrary::LoadAsset_Blocking, called through ProcessEvent
// on the game thread, once per write when a set is applied, so apply at the confirm dialog, not during a race), names come
// from UKismetStringLibrary::Conv_StringToName, and the writes are the data of properties found by reflection. A plain set
// writes class default objects and archetypes only, never a live instance. A set with "follow": true also writes live
// instances (see FOLLOW_MS): soft paths always, object pointers only with "live_hard": true. The main menu is restored by
// the restore command only; a following set also restores itself when the career unloads, and a new career in the same
// run gets no look until a new set is sent.
//
// A look set is {"set": "<id>", "writes": [{"class", "property", "asset", "class_asset"?}]}: `class` is a class's name
// ("CarActor", "BP_WheelFront_A_Right_C"), every class default object and archetype of it and of its subclasses gets
// `property` set to `asset` (a path under /Game/Swofty/Seasons/): a soft path property gets the asset's name, an
// object property gets the loaded object. `exact` limits it to objects of exactly that class (a parent class's subclasses
// keep their own values); `class_asset` is the class's own asset path, loaded first when the class is not in memory yet.
//
// "follow": true keeps the set on (see FOLLOW_MS): live instances get the look too, soft paths always and object pointers
// only with "live_hard": true, and only once an instance has been seen finished (loaded, initialised, not dying) on two
// passes in a row. An object pointer is never written into a disregard-for-GC holder (see gc_blind) unless the set has
// "unscanned_hard": true, the old path kept as a fallback. A pointer to a team materials data asset is redirected into
// the stock data asset's map (see redirect) unless the set has "map_redirect": false, which writes the pointers as before. A following set restores itself when the career is unloaded (the game's event manager gone for
// CAREER_GONE_MS in a row after it was seen). The destructor restores too, but the shipped core never destroys its Looks (Live
// is a leaked singleton), so teardown does not restore; the restore command works as before.
namespace f1m {

namespace looks {
inline constexpr const char *ASSET_ROOT = "/Game/Swofty/Seasons/";
inline constexpr size_t MAX_WRITES = 64;
// FSoftObjectPath: FTopLevelAssetPath (package FName, asset FName), then the sub path FString. A TSoftObjectPtr puts a
// weak pointer (8 bytes) before it.
inline constexpr uint32_t PATH_SIZE = 32, SOFT_PTR_SIZE = 48, SOFT_PTR_PATH = 16, NAMES_SIZE = 16, TARGET_MAX = 32;
inline constexpr int64_t CHECK_MS = 100, SLOW_CHECK_MS = 500, SLOW_PASS_US = 2000, PENDING_TIMEOUT_MS = 120000;
// A set with "follow": true stays on: every FOLLOW_MS (FOLLOW_SLOW_MS when a pass is slow) the object array is scanned and
// every object of a written class that does not hold the look gets it, class defaults and archetypes always, live
// instances except the gate's exempt class. Needed because the game reloads Blueprint classes and spawns its cars after a
// write made at the menu.
inline constexpr int64_t FOLLOW_MS = 50, FOLLOW_SLOW_MS = 250, CAREER_GONE_MS = 500, FOLLOW_LOG_MS = 2000;
// A tick that took longer than HITCH_SECONDS came out of a load or a world change; a following set writes nothing again
// for HITCH_HOLD_MS after one, so no write lands while the game is still settling. A following set that has stayed on
// TRUST_MS is trusted (the guard's marker is cleared).
inline constexpr float HITCH_SECONDS = 0.5f;
inline constexpr int64_t HITCH_HOLD_MS = 400, TRUST_MS = 90000;
// The "cars" gate of a set: only CarActor-derived objects block the write, except instances of exactly CAR_EXEMPT (the
// menu's placed cutscene cars). Wheels and the material controller do not block; no gate means every live instance of a
// written class blocks.
inline constexpr const char *GATE_CARS = "cars", *CAR_BASE = "CarActor", *CAR_EXEMPT = "CutsceneCar_C";
// The car setup hooks (see Looks::set_setup_hooks): the CarActor properties the relay serves, the class a write's class
// derives from to be written into each car's own component, how many setups a set logs, how many component writes it
// keeps for the restore.
inline constexpr const char *CAR_DA_PATH = "CarDataAssetObject", *CAR_DA = "CarDataAsset", *COMPONENT_BASE = "ActorComponent";
inline constexpr size_t SETUP_LOG_MAX = 24, SETUP_WRITES_MAX = 512;
inline constexpr int64_t REPAIR_MIN_MS = 300;
// Each car's mesh materials are logged once, SLOT_DELAY_MS after its setup (the car's own controller sets its livery after
// the setup returns), for at most SLOT_LOG_MAX cars per set, SLOT_WATCH_MAX waiting, SLOT_ARRAY_MAX slots per component.
inline constexpr int64_t SLOT_DELAY_MS = 3000;
inline constexpr size_t SLOT_LOG_MAX = 48, SLOT_WATCH_MAX = 256, SLOT_ARRAY_MAX = 16;
// Each car's map state is logged when its setup loads its car data asset, for at most STATE_LOG_MAX setups per set.
inline constexpr size_t STATE_LOG_MAX = 48;
// A car's setup gives the stock data assets of redirected writes the season paths again at once (see Looks::resync_known);
// the first RESYNC_LOG_MAX that had to write are logged.
inline constexpr size_t RESYNC_LOG_MAX = 24;
} // namespace looks

class Looks {
public:
    Looks(Platform &p, const Reflection &r, uintptr_t process_event) : p_(p), r_(r), process_event_(process_event) {}

    // Writes a look set. Restores a set applied before first. busy while a live instance of any written class exists;
    // failed (nothing written, anything written put back) when a class, property or asset is missing or a read-back
    // differs.
    Status apply(std::string_view json, std::string *result);
    // Called on every engine tick: while a set is pending, counts the live instances (every CHECK_MS), applies on the
    // first count of zero, expires after PENDING_TIMEOUT_MS. now_ms is any steady clock.
    void tick(int64_t now_ms);
    bool pending() const { return pending_; }
    // True while an applied set follows the game (needs a tick on every engine tick, not only while pending).
    bool following() const { return applied_ && follow_; }
    ~Looks();
    void on_career(std::function<bool()> f) { career_ = std::move(f); }
    void on_session(std::function<bool()> f) { session_ = std::move(f); }
    void on_log(std::function<void(const std::string &)> f) { log_ = std::move(f); }
    // The reason a look set is refused (the self-healing guard's pause or a switch), "" when sets are allowed. A pause
    // refuses a set only: restore, probe and status work as always.
    void on_pause(std::function<std::string()> f) { pause_ = std::move(f); }
    // A following set went on / was trusted (stayed on TRUST_MS) or put back; the guard keeps a marker between them.
    void on_applied(std::function<void()> f) { applied_cb_ = std::move(f); }
    void on_trusted(std::function<void()> f) { trusted_cb_ = std::move(f); }
    // The engine tick that just ended took `delta` seconds of game time or more than HITCH_SECONDS to come.
    void hitch(int64_t now_ms) { last_hitch_ms_ = now_ms; }
    // Puts the stock values back (a no-op when nothing is applied). Always runs, also with live instances: a restore
    // only changes what the next spawn reads.
    Status restore(std::string *result);
    // Reads only (no call into the game, no write): for each {class, property, exact?} of a set, the class and
    // property as found (type, size, offset), and every object of the class with its object flags and item flags, so
    // the flag constants can be checked against the live object array before the first write.
    Status probe(std::string_view json, std::string *result) const;
    // {applied, set, writes: [{class, property, targets, stock}]}: "stock" is whether every target holds its stock
    // value now, read back from the game.
    std::string status_json();
    bool applied() const { return applied_; }

    // Live put the car setup hooks in: `relay` the call in CarActor_Setup that TryLoads the car data asset from the actor's
    // CarDataAssetObject (car.setup.da_call), `setup` the end of CarActor_Setup (car.setup.func), `tryload`
    // FSoftObjectPath::TryLoad. With the relay a set's CarActor writes of CarDataAssetObject and CarDataAsset are not
    // written anywhere: each car's setup loads the set's car data asset in place of its own path, and the stock path when
    // that is not a CarDataAsset ("setup_relay": false keeps the class default writes). With `setup` an object pointer
    // write of a component class (BP_CarMaterialController_C.TeamMaterialData) that is not redirected (see redirect) is
    // written into each new car's own component right after its setup, where the collector traces it, and not into the
    // class defaults ("setup_materials": false keeps the class default writes).
    void set_setup_hooks(bool relay, bool setup, uintptr_t tryload);
    // The FSoftObjectPath CarActor_Setup loads instead of `path` (an actor's CarDataAssetObject), 0 for `path` itself.
    uintptr_t car_da_path(uintptr_t path);
    // Whether what that load gave back is a car data asset the setup may keep; false loads `path` after all.
    bool car_da_loaded(uintptr_t path, uintptr_t obj);
    // CarActor_Setup of `actor` returned: its components of a setup write's class get the look.
    void car_setup(uintptr_t actor);
    void car_setup_pre(uintptr_t actor);
    // A car's data asset load is about to be served: the first of a burst runs one follow pass at once (no hitch hold, no
    // cadence wait) so the stock team material maps hold the season paths before the cars' controllers read them.
    void repair_now(int64_t now_ms);
    // SWOFTY_F1M_LOOKS from the environment, a comma list: "noredirect", "norelay" and "nosetup" turn the team material
    // redirect, the car data asset relay and the setup write off for every set, whatever the set says (an A/B switch
    // for a test box; "off" is the guard's).
    void set_env(std::string_view env);

private:
    struct Write {
        std::string cls, property, asset, class_asset;
        bool exact = false;
    };
    struct Target {
        uintptr_t object = 0, address = 0;
        int32_t index = -1, serial = 0;
        uint32_t size = 0;
        std::string cls;
        uint8_t stock[looks::TARGET_MAX] = {}, look[looks::TARGET_MAX] = {};
        size_t write = 0;
        // An object property's stock value: the object, its slot and serial, names and path, to know it is still alive
        // at the restore (the class default may have held the only reference) or to load it again by path.
        uintptr_t stock_obj = 0;
        int32_t stock_index = -1, stock_serial = 0;
        std::string stock_name, stock_class, stock_path;
        // A value of a stock data asset's soft map (see redirect), not a property of a holder.
        bool entry = false;
        uint8_t key = 0;
    };

    struct Census {
        std::map<std::string, size_t> tally;
        size_t live = 0, blocking = 0, exempt = 0;
        std::vector<std::string> blockers;
        std::vector<std::pair<uintptr_t, int32_t>> exempt_objects;
    };

    struct Shape {
        bool hard = false, soft_ptr = false;
        uint32_t size = 0, offset = 0, prop_size = 0;
        // An object property's class: a value that is not a live object of it is dangling.
        uintptr_t want_class = 0;
        uint8_t look[looks::TARGET_MAX] = {};
        uintptr_t loaded = 0;
        int32_t loaded_index = -1, loaded_serial = 0;
        std::string loaded_name, loaded_class;
        // A redirected write (see redirect): the stock data assets' class, map and paths, and the season asset's soft
        // path names per key.
        bool redirect = false;
        std::string map_class;
        SoftMap map;
        std::set<std::string> stock_paths;
        std::map<uint8_t, std::array<uint8_t, looks::NAMES_SIZE>> entries;
        // Served by a car setup hook (see set_setup_hooks), so no class default or archetype gets it; `setup` writes it into
        // each car's own component, loading `path` (the asset's FSoftObjectPath) again when the loaded asset is gone.
        bool hooked = false, setup = false;
        std::array<uint8_t, looks::PATH_SIZE> path{};
    };
    // A component of a live car the setup hook wrote, with what it held, for the restore.
    struct SetupWrite {
        uintptr_t object = 0, address = 0, stock = 0, look = 0;
        int32_t index = -1;
        uint64_t print = 0;
        size_t write = 0;
    };

    static Status parse(const swofty::json::Value &in, std::vector<Write> *out, bool *gate_cars);
    static Status select_targets(const swofty::json::Value &in, std::vector<Write> *writes);
    bool dying(uintptr_t obj, int32_t index) const;
    bool unfinished(uintptr_t obj) const;
    void career_gone();
    Census census(const std::vector<Write> &writes, bool gate_cars) const;
    std::string census_text(const Census &c) const;
    std::string cutscene_readback(const Census &c, const std::vector<Write> &writes) const;
    bool in_session() const { return session_ && session_(); }
    // A hard pointer is only written when its value is a live object in a valid slot, not garbage, with a class, neither
    // the holder nor the value sits in a garbage collection cluster, and the collector traces the holder (gc_blind).
    bool pointer_problem(uintptr_t holder, int32_t holder_index, uintptr_t value, std::string *why) const;
    // The holder's slot is below ObjFirstGCIndex (or that does not read): the collector never reads the references a
    // disregard-for-GC object holds, so a pointer written into it (Default__CarActor, Default__CutsceneCar) keeps nothing
    // alive and dangles once the value's other holders are gone. Such a target gets no hard pointer: the game resolves
    // the soft path of the set itself (ACarActor's setup loads CarDataAssetObject when CarDataAsset is null).
    bool gc_blind(int32_t holder_index, std::string *why = nullptr) const;
    // An object pointer that is not empty, not the look and not a live object of the property's class: memory the game
    // freed (a class default that inherited a pointer from one the collector never read). The follow pass clears it.
    bool dangling(const Shape &s, uintptr_t value) const;
    // What a follow pass compares between two sightings of a live object: the item serial is 0 for most objects (it is
    // only set once a weak pointer is made) and a freed address is soon reused, so the class, name and outer count too.
    uint64_t fingerprint(uintptr_t obj, int32_t index) const;
    Status apply_now(const swofty::json::Value &in, std::vector<Write> writes, bool gate_cars, bool follow, std::string *result);
    // One scan of the object array of a following set: gives every object of a written class that lacks the look the look
    // (a new target, with the stock value it held), writes again a target the game set back, logs what changed.
    void follow_pass(int64_t now_ms);
    bool follow_ready(size_t w);
    // An object pointer write whose value is a data asset with a TMap<team, TSoftObjectPtr> (TeamMaterials) is redirected
    // instead of written: the holders keep their stock data asset, and that asset's map values for the keys the season
    // asset has get the season asset's soft paths. The game's own readers (Map_Find, then an async load of the soft path)
    // then load the season materials, live cars included; no pointer is written. Fills `shape` and appends one entry
    // target per value to `out`; false (and `why`) when the write cannot be redirected and is written as a pointer.
    bool redirect(const Write &w, size_t index, uintptr_t loaded, uintptr_t inner, const std::vector<Target> &holders,
                  Shape *shape, std::vector<Target> *out, std::string *why);
    // Gives a stock data asset of a redirected write that holds stock values (a reload after travel) the look again.
    size_t follow_redirect(size_t w, uintptr_t obj, int32_t index, std::map<uintptr_t, size_t> &known, std::vector<Target> *added,
                           size_t *rewrote);
    // Every object pointer of a written property in memory: null, the look, another live object, or dangling (a pointer
    // whose object is not in its slot any more); names the dangling holders. Logged at apply and at the first career state.
    std::string pointer_check() const;
    void drop(const std::string &why);
    // Whether the relay serves an actor of class `cls`.
    bool relay_serves(uintptr_t cls) const;
    // The loaded asset of a setup write, loaded again with TryLoad when it is gone; 0 (and `why`) when it cannot be.
    uintptr_t setup_object(size_t w, std::string *why);
    // Whether a map value target is still a value of its data asset's map: the asset alive in its slot and the value's
    // address one of its map's elements with the same key. A data asset the game freed and loaded again (even into the
    // same slot and address) has a new element array, so the old address is not written.
    bool entry_live(const Target &t, std::map<uintptr_t, std::vector<MapEntry>> *cache = nullptr) const;
    // Puts back what the setup hook wrote into components that are still alive and still hold it.
    void put_back_setup(std::string *drift);
    // Whether two values of a target are the same; a map value compares its path only (the game fills the weak pointer
    // once it resolves it).
    static bool same(const Target &t, const uint8_t *a, const uint8_t *b);
    void note(const std::string &line) const;
    bool call(uintptr_t object, uintptr_t function, std::vector<uint8_t> &params);
    bool fname(const std::string &text, uint64_t *out);
    uintptr_t load(const std::string &path, std::string *why, bool ours = true);
    bool alive(uintptr_t object, int32_t index, int32_t serial, const std::string &name, const std::string &cls) const;
    // The bytes a target gets back: its stock bytes, an object property's stock object checked alive or loaded again by
    // its path first. false (and `why`) when it cannot be verified: nothing is written then.
    bool stock_bytes(const Target &t, uint8_t *out, std::map<std::string, uintptr_t> &reloaded, std::string *why);
    // Puts every target back; those it could not (a stock object gone and not loadable) stay targets and are named in
    // `failed`.
    void put_back(std::string *drift, std::vector<std::string> *failed);
    // Class defaults of a written class that hold the look but are not targets (a class loaded after the set copied it
    // from its parent); with `fix` they get the stock value back. Returns how many.
    size_t sweep(bool fix);

    Platform &p_;
    Reflection r_;
    uintptr_t process_event_;
    uintptr_t conv_ = 0, conv_cdo_ = 0, load_ = 0, load_cdo_ = 0;
    bool applied_ = false;
    size_t strays_ = 0;
    std::string set_;
    std::vector<Write> writes_;
    std::vector<Target> targets_;
    bool pending_ = false;
    std::string pending_json_, pending_set_, state_, reason_;
    std::vector<Write> pending_writes_;
    int64_t check_ms_ = looks::CHECK_MS, last_pass_us_ = 0, pending_at_ms_ = 0, last_check_ms_ = 0, last_census_ms_ = 0;
    size_t min_alive_ = 0;
    bool gate_cars_ = false, pending_gate_ = false, follow_ = false, live_hard_ = false, unscanned_hard_ = false,
         map_redirect_ = true;
    std::vector<Shape> shapes_;
    int64_t follow_ms_ = looks::FOLLOW_MS, last_follow_ms_ = 0, last_follow_log_ms_ = 0, last_follow_us_ = 0;
    size_t follow_added_ = 0, follow_rewritten_ = 0, follow_skipped_ = 0, follow_logged_ = 0, follow_last_logged_ = 0;
    std::function<void(const std::string &)> log_;
    std::function<bool()> session_, career_;
    std::function<std::string()> pause_;
    std::function<void()> applied_cb_, trusted_cb_;
    int64_t last_hitch_ms_ = 0, trust_since_ms_ = 0, repair_ms_ = 0;
    bool in_follow_ = false;
    struct EntryState {
        size_t held = 0, stale = 0, gone = 0, total = 0;
    };
    EntryState entry_state() const;
    bool trust_pending_ = false;
    void trust();
    bool career_seen_ = false, career_logged_ = false;
    int64_t career_null_ms_ = 0, last_follow_census_ms_ = 0;
    size_t follow_unfinished_ = 0, follow_waiting_ = 0;
    std::map<uintptr_t, uint64_t> seen_;
    size_t follow_scrubbed_ = 0;
    bool relay_hook_ = false, setup_hook_ = false, relay_on_ = false, setup_on_ = false;
    uintptr_t tryload_ = 0;
    uint32_t relay_offset_ = 0;
    // The relay's FSoftObjectPath: the game reads it while it loads, so it lives here, written only by an apply.
    alignas(16) std::array<uint8_t, looks::PATH_SIZE> relay_path_{};
    std::string relay_asset_;
    std::vector<size_t> relay_writes_;
    uintptr_t relay_object_ = 0;
    size_t relay_cleared_ = 0;
    size_t relay_loads_ = 0, relay_fallbacks_ = 0, relay_calls_ = 0, relay_skips_ = 0, setups_ = 0, setup_written_ = 0,
           setup_logged_ = 0;
    std::vector<SetupWrite> setup_writes_;
    std::set<std::string> setup_classes_logged_;
    struct SlotWatch {
        uintptr_t actor = 0;
        int32_t index = -1, serial = 0;
        int64_t due_ms = 0;
    };
    std::vector<SlotWatch> slot_watch_;
    size_t slots_logged_ = 0, states_logged_ = 0;
    int64_t last_follow_steady_ms_ = 0;
    static int64_t steady_ms();
    std::string map_state() const;
    void resync_known(const char *at);
    bool follow_due_ = false;
    size_t resyncs_ = 0, resync_logged_ = 0;
    void log_state(const char *at, uintptr_t actor);
    void log_slots(int64_t now_ms);
    std::string car_slots(uintptr_t actor) const;
    std::string material_text(uintptr_t material) const;
    // The stock data assets of redirected writes the last follow pass saw, and how many map values it kept.
    std::set<uintptr_t> follow_assets_seen_;
    size_t follow_values_ = 0, follow_values_logged_ = 0;
    bool env_no_redirect_ = false, env_no_relay_ = false, env_no_setup_ = false;
    std::string env_;
};

} // namespace f1m
