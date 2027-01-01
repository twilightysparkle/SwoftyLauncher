#pragma once
#include <cstdint>
#include <filesystem>
#include <functional>
#include <map>
#include <atomic>
#include <condition_variable>
#include <memory>
#include <mutex>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <thread>
#include <vector>

#include <swofty/json.hpp>
#include <swofty_f1m_api.h>

#include "arm.hpp"
#include "bridge.hpp"
#include "capabilities.hpp"
#include "conflicts.hpp"
#include "page_log.hpp"
#include "platform.hpp"
#include "sites.hpp"
#include "status.hpp"

// Swofty Std native's core: everything swofty_std.dll does at start, with what it reads of the game and the system
// handed in (win.cpp gathers it in the game; the host tests make their own), so it runs the same on the host.
namespace f1m {

inline constexpr const char *NATIVE_VERSION = "1.0.0";
inline constexpr const char *STD_VERSION = "1.1";

// The data of a race.local_command the core makes from a page's: `args` is JSON, and `at` the time the page gave the
// press, which the room hands back for the page to know its order by.
std::string order_event(int64_t car, const char *command, const std::string &args, const swofty::json::Value &at);

struct Env {
    // The game's exe and swofty\native beside it.
    std::filesystem::path exe;
    std::filesystem::path native_dir;
    // F1Manager24/Content/Paks, for the conflict check.
    std::filesystem::path paks_dir;
    // The game's Saved folder (%LOCALAPPDATA%\F1Manager24\Saved), where the log goes without a session folder;
    // empty when unknown.
    std::filesystem::path saved_dir;
    std::string exe_sha256;
    uint32_t image_size = 0;
    uint32_t pe_timestamp = 0;
    int64_t now = 0;
    // The exe's image, for the rows; never read on an unknown build.
    std::vector<Section> sections;
    std::function<bool(uint16_t)> port_answers;
    std::string loader_log;
    double hash_seconds = 0;
    // track.slots as the loader left it before the game started (boot.h): nullopt when arm.json does not list it, else
    // "ok" or "unavailable: <why>", with the names it added to ERaceTrack.
    std::optional<std::string> track_slots;
    std::vector<TrackSlot> track_slot_list;
    uint16_t first_port = Bridge::FIRST_PORT;
    uint16_t last_port = Bridge::LAST_PORT;
    bool bridge = true;
    // SWOFTY_F1M_LOOKS from the environment: "off" or "0" keeps career.looks from writing anything; a comma list of
    // "noredirect", "norelay" and "nosetup" turns those parts of it off (Looks::set_env).
    std::string looks_env;
    // SWOFTY_F1M_MESSAGES and SWOFTY_F1M_REPLAYS from the environment: "off" or "0" keeps this game from telling what
    // happens in the host's race, or from sharing replays, whatever a room asks for.
    std::string messages_env, replays_env;
    // SWOFTY_F1M_ERS_LIMIT from the environment: "off" or "0" leaves the grid penalties for ERS units to the game, also in
    // a season without ERS.
    std::string ers_limit_env;
    // SWOFTY_F1M_ERS_WEAR from the environment: "off" or "0" leaves the wear of ERS units in simulated sessions to the
    // game, also in a season without ERS.
    std::string ers_wear_env;
    // SWOFTY_F1M_RENDER_CHECK: "off" or "0" leaves the render data check out (render_check.hpp).
    std::string render_check_env;
    // SWOFTY_F1M_RELEASE_CARDS from the environment: "off" or "0" lets the game note another player's car sent out on the
    // pit card of its player's second car, as it does alone.
    std::string release_cards_env;
    // SWOFTY_F1M_API from the environment: "off" or "0" leaves an addon only the capabilities the launcher armed for it.
    std::string api_env;
    // SWOFTY_F1M_ROOM_START_FUEL from the environment: "1" starts another player's car in a race with the fuel that
    // player chose; anything else only logs what each car starts with.
    std::string start_fuel_env;
    // Scans the rows (only those named, when given) in place of the exe's image, for the host tests.
    std::function<std::vector<RowResult>(const std::set<std::string> *only)> scan;
    // A row with a signature for this build that did not match is scanned again every retry_interval_ms for up to
    // retry_limit_ms, on a thread of the core's own.
    int retry_interval_ms = 250;
    int retry_limit_ms = 60000;
    // The game's memory, calls and hooks (win.cpp's); nullptr where there is no game, so no hook goes in.
    Platform *platform = nullptr;
};

class Core {
public:
    ~Core() { stop(); }
    // 0 once it is up (also on an unknown build, where every capability is unavailable).
    int start(const Env &env);
    void stop();

    Status status(std::string_view capability) const { return table_.status(capability); }
    // What a call may have: status(), or ready to go in at the first call.
    Status offered(std::string_view capability) const { return table_.offered(capability); }
    const CapabilityTable &table() const { return table_; }
    const Arm &arm() const { return arm_; }
    // The session grant, when session.json was fresh.
    const Grant *grant() const { return grant_ok_ ? &grant_.grant : nullptr; }
    const std::string &build_sha() const { return sha_; }
    // The names the loader added to ERaceTrack, in id order.
    const std::vector<TrackSlot> &track_slots() const { return env_.track_slot_list; }
    std::filesystem::path log_path() const;
    uint16_t port() const { return bridge_ ? bridge_->port() : 0; }

    std::string hello_json() const;
    // [{"name", "id"}] of the names track.slots added to ERaceTrack, empty unless it is ok (the hello's track_slots
    // and track.slots.list).
    std::string track_slots_json() const;
    // A call from the bridge.
    void dispatch(const Call &call, Reply reply);
    // Whether a call of `addon` may run, on the bridge connection `conn` (0: a plugin's). The first call that needs a
    // capability takes it into use, which puts its hooks in the game. A method that changes the game makes the addon the
    // one that has the capability, until release() or until its last connection closes. In a room only the room's addon
    // may, and another one has the calls room_call() names.
    Status admit(std::string_view capability, std::string_view method, const std::string &addon, uint64_t conn,
                 bool plugin = false);
    // Takes a capability into use without a call, for a subscription to its events.
    Status take(std::string_view capability);
    // Whether the launcher started this game for a multiplayer room.
    bool in_room() const { return grant() && !grant()->capabilities.empty(); }
    // The launcher switched the API on for this start (ON_DEMAND in arm.json).
    bool api_on() const { return inputs_.on_demand; }
    // Whether the DLL `name` may load: with the API on only one plugins.json lists.
    bool may_load(std::string_view name) const;
    // Refused for a call that `addon` may not make in the room this game was started for; ok without a room.
    Status room_allows(std::string_view capability, std::string_view method, std::string_view addon) const;
    // Whose a call that changes the career or its slots is: `addon`'s, or nobody's in a multiplayer room.
    std::string career_caller(const std::string &addon) const { return in_room() || !inputs_.on_demand ? std::string() : addon; }
    // Gives back what `addon` has of the capability; every one with an empty name.
    void release(std::string_view capability, const std::string &addon);

    Status serve(const std::string &name, SwoftyF1mServeFn fn, void *user);
    Status unserve(const std::string &name);
    // Drops every service and subscription whose function `owned` claims (a plugin's, as the core unloads it), and answers
    // how many.
    size_t unserve_where(const std::function<bool(void *fn)> &owned);
    // Events to plugins, and to the bridge's clients but `except`. A plugin's callback runs on the thread that emits
    // (the game thread for the game's events).
    Status emit(std::string_view event, std::string_view json, uint64_t except = 0);
    uint32_t subscribe(const std::string &event, SwoftyF1mEventFn fn, void *user);
    bool unsubscribe(uint32_t token);

private:
    friend struct CoreCalls;
    // A capability method that passed its checks, on Live.
    void run(const Call &call, Reply reply);
    // The core methods (capability ""): hello, capabilities, local_command, serve, emit.
    void core_method(const Call &call, Reply reply);
    void closed(uint64_t conn);
    std::vector<RowResult> scan_rows(const std::set<std::string> *only);
    std::string twin_why(const RowResult &r) const;
    void retry_rows();
    void blame_ue4ss();

    Env env_;
    const SwoftyF1mKnownBuild *scan_build_ = nullptr;
    bool twin_ = false;
    TableInputs inputs_;
    mutable std::mutex rows_m_;
    std::thread retry_;
    std::mutex retry_m_;
    std::condition_variable retry_cv_;
    bool retry_stop_ = false;
    std::string sha_;
    std::string build_;
    Arm arm_;
    GrantRead grant_;
    bool grant_ok_ = false;
    Conflict conflict_;
    std::map<std::string, RowResult> rows_;
    CapabilityTable table_;
    std::unique_ptr<Bridge> bridge_;
    std::mutex serve_m_;
    std::map<std::string, std::pair<SwoftyF1mServeFn, void *>> served_;
    // Names bridge connections serve, and the connection.
    std::map<std::string, uint64_t> relayed_;
    struct Subscriber {
        std::string event;
        SwoftyF1mEventFn fn;
        void *user;
    };
    // Who has a capability, and over which connections (0: a plugin, which never closes).
    struct Holder {
        std::string addon;
        std::set<uint64_t> conns;
    };
    std::mutex hold_m_;
    std::map<std::string, Holder, std::less<>> held_;
    std::mutex use_m_;
    PageLog page_log_;
    std::mutex subs_m_;
    std::map<uint32_t, Subscriber> subs_;
    uint32_t next_token_ = 1;
};

Core &core();

// The table a plugin gets at load, naming it.
const SwoftyF1mHost *host_for(const char *plugin);

} // namespace f1m
