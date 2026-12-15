#pragma once
#include <cstdint>
#include <functional>
#include <map>
#include <string>
#include <string_view>
#include <vector>

#include <swofty/json.hpp>

#include "platform.hpp"
#include "status.hpp"
#include "ue.hpp"

// career.looks: the car look of a season career, written through reflection and put back to stock by the restore command.
// No hook: assets load through the game's own loader (UKismetSystemLibrary::LoadAsset_Blocking, called through ProcessEvent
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
// passes in a row. A following set restores itself when the career is unloaded (the game's event manager gone for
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
// The "cars" gate of a set: only CarActor-derived objects block the write, except instances of exactly CAR_EXEMPT (the
// menu's placed cutscene cars). Wheels and the material controller do not block; no gate means every live instance of a
// written class blocks.
inline constexpr const char *GATE_CARS = "cars", *CAR_BASE = "CarActor", *CAR_EXEMPT = "CutsceneCar_C";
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
    };

    struct Census {
        std::map<std::string, size_t> tally;
        size_t live = 0, blocking = 0, exempt = 0;
        std::vector<std::string> blockers;
        std::vector<std::pair<uintptr_t, int32_t>> exempt_objects;
    };

    struct Shape {
        bool hard = false, soft_ptr = false;
        uint32_t size = 0;
        uint8_t look[looks::TARGET_MAX] = {};
        uintptr_t loaded = 0;
        int32_t loaded_index = -1, loaded_serial = 0;
        std::string loaded_name, loaded_class;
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
    // A hard pointer is only written when its value is a live object in a valid slot, not garbage, with a class, and neither
    // the holder nor the value sits in a garbage collection cluster.
    bool pointer_problem(uintptr_t holder, int32_t holder_index, uintptr_t value, std::string *why) const;
    Status apply_now(const swofty::json::Value &in, std::vector<Write> writes, bool gate_cars, bool follow, std::string *result);
    // One scan of the object array of a following set: gives every object of a written class that lacks the look the look
    // (a new target, with the stock value it held), writes again a target the game set back, logs what changed.
    void follow_pass(int64_t now_ms);
    bool follow_ready(size_t w);
    void drop(const std::string &why);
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
    bool gate_cars_ = false, pending_gate_ = false, follow_ = false, live_hard_ = false;
    std::vector<Shape> shapes_;
    int64_t follow_ms_ = looks::FOLLOW_MS, last_follow_ms_ = 0, last_follow_log_ms_ = 0, last_follow_us_ = 0;
    size_t follow_added_ = 0, follow_rewritten_ = 0, follow_skipped_ = 0, follow_logged_ = 0, follow_last_logged_ = 0;
    std::function<void(const std::string &)> log_;
    std::function<bool()> session_, career_;
    bool career_seen_ = false;
    int64_t career_null_ms_ = 0, last_follow_census_ms_ = 0;
    size_t follow_unfinished_ = 0, follow_waiting_ = 0;
    std::map<uintptr_t, int32_t> seen_;
};

} // namespace f1m
