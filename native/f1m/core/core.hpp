#pragma once
#include <cstdint>
#include <filesystem>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include <swofty_f1m_api.h>

#include "arm.hpp"
#include "bridge.hpp"
#include "capabilities.hpp"
#include "conflicts.hpp"
#include "platform.hpp"
#include "sites.hpp"
#include "status.hpp"

// Swofty Std native's core: everything swofty_std.dll does at start, with what it reads of the game and the system
// handed in (win.cpp gathers it in the game; the host tests make their own), so it runs the same on the host.
namespace f1m {

inline constexpr const char *NATIVE_VERSION = "1.0.0";
inline constexpr const char *STD_VERSION = "1.1";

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
    // The game's memory, calls and hooks (win.cpp's); nullptr where there is no game, so no hook goes in.
    Platform *platform = nullptr;
};

class Core {
public:
    // 0 once it is up (also on an unknown build, where every capability is unavailable).
    int start(const Env &env);
    void stop();

    Status status(std::string_view capability) const { return table_.status(capability); }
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
    // Whether a native plugin's call may run (no addon check: plugins are the player's own native code).
    Status check_plugin_call(std::string_view capability, std::string_view method) const;

    Status serve(const std::string &name, SwoftyF1mServeFn fn, void *user);
    Status unserve(const std::string &name);
    // Drops every service whose function `owned` claims (a plugin's, as the core unloads it).
    size_t unserve_where(const std::function<bool(void *fn)> &owned);
    // Events to plugins, and to the bridge's clients but `except`. A plugin's callback runs on the thread that emits
    // (the game thread for the game's events).
    Status emit(std::string_view event, std::string_view json, uint64_t except = 0);
    uint32_t subscribe(const std::string &event, SwoftyF1mEventFn fn, void *user);
    bool unsubscribe(uint32_t token);

private:
    // A capability method that passed its checks, on Live.
    void run(const Call &call, Reply reply);
    // The core methods (capability ""): hello, capabilities, local_command, serve, emit.
    void core_method(const Call &call, Reply reply);
    void closed(uint64_t conn);

    Env env_;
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
    std::mutex subs_m_;
    std::map<uint32_t, Subscriber> subs_;
    uint32_t next_token_ = 1;
};

Core &core();

// The table a plugin gets at load, naming it.
const SwoftyF1mHost *host_for(const char *plugin);

} // namespace f1m
