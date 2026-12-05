#pragma once
#include <atomic>
#include <cfloat>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <functional>
#include <mutex>
#include <string>
#include <vector>

#include <optional>

#include <swofty/systems/pitlane.hpp>

#include "swofty_api.h"

// The session operations of version 3 (swofty_api.h, SwoftySessionOps): the red flag shown outside races, the garages
// and their exit, and the session clock's red flag pause. Every offset and call is a KB row (re/db/structs/RedFlagSystem.h,
// research of the red flags lanes R1 and R2). Logic<Tag> keeps its state per tag so the host tests drive it through Env.
//
//   show:      RedFlagSystem state 0 -> countdown held at HOLD_S, state 1, RedFlagStatusChangedMessage {1}, RedFlagWaved {0}
//   hud:       state 1 sets the marshal zones to 4, which Sess_Flags_UpdateYellowReasons shows as a yellow (flags_yellow*,
//              CAUTION / SECTOR n). The race shows RED FLAG as the UI message flags_red (after red_flag_deployed) from its
//              safety car handler only, so show opens both through the core's UI message system and the core refuses
//              every flags_yellow* construction while the flag is held. A yellow already open at show is closed from the
//              registered copy the popup wrap keeps of each one the game builds. Withdraw closes and releases the two
//              before the reset and keeps refusing yellows for YELLOW_RELEASE_FRAMES frames after it, while the zones
//              and the cars' flags still read 4
//   withdraw:  RedFlagSystem vtable slot 11 (Sess_RedFlagSystem_Reset), which sets state 0 and posts {0}
//   garage:    Game_Garage_ReturnVehicleToGarage(entry, vehicle, virtualise 0): the car's entry in GarageSystem +0x1f8..+0x200
//              holds it through the holder at +0x58 or +0x68 (a 0x20-byte holder whose first qword is the CarLive, vehicle
//              id byte +0xe8); either level can be null
//   exit:      g_Sess_PitDecision_NextGarageReleaseTime = FLT_MAX holds the AI's garage release, re-asserted every frame
//              (Sess_PitDecision_Construct, the per-car reset and a .data1 body write 0 to it); 0 releases it. The player's
//              leave commands are refused by the cockpit wrap (session_flags.cpp); a leave already under way is sent
//              back once the player's pit status (g_Game_PitStatusNames) leaves the garage states 0 and 8..13
//   clock:     Sess_SessionTimeSystem_AddPauseReason / RemovePauseReason (RedFlagSystem +0x160, reason 4); both do
//              nothing for a clock in mode 2 (remote) or 3 (discarded), +0x28

namespace swofty_core::hooks::session_flags {

constexpr uintptr_t RF_STATE = 0x40, RF_COUNTDOWN = 0x48, RF_CLOCK = 0x160;
constexpr size_t RF_RESET_SLOT = 11;
constexpr uintptr_t GS_ENTRIES = 0x1f8, GS_ENTRIES_END = 0x200, ENTRY_HOLDERS[2] = {0x58, 0x68}, CAR_VEHICLE = 0xe8;
constexpr uintptr_t GS_PENDING_RETURN = 0x220;
constexpr uintptr_t PIT_RECORDS = 0x68, PIT_RECORD_STRIDE = 0x10, PIT_RECORD_STATE = 0x4;
constexpr uint32_t PIT_RECORD_CARS = 0x1b;
constexpr uintptr_t HOLDER_BUS = 0x8, BUS_ACTIVE = 0x68;
constexpr uintptr_t CLOCK_MODE = 0x28;
constexpr uint32_t CLOCK_LOCAL_MAX = 1;
constexpr uint8_t PIT_INACTIVE_IN_GARAGE = 0, PIT_PUSHED_INTO_GARAGE = 8, PIT_LEAVING_GARAGE = 13, PIT_UNKNOWN = 0xff;

// The garage cockpit's leave commands (Game_GarageCockpitViewModel_OnCommandRaised, djb2 of the command name).
constexpr uint32_t CMD_GO_TO_TRACK = 0xac456bd2, CMD_DRIVE_OUT = 0xfec10735, CMD_DRIVE_OUT_ALT = 0x74d7ea55,
                   CMD_PROGRAMME = 0x4dee2cc9, CMD_FADE_LEAVE = 0x14fae5a9;
inline constexpr const char *LEAVE_REFUSED = "Pit exit closed\nThe pit exit is closed. Wait in the garage until it opens.";

using Leave = swofty::pitlane::Leave;
using GarageLeave = swofty::pitlane::events::GarageLeave;

inline std::optional<Leave> leave_action(uint32_t hash)
{
    switch (hash) {
    case CMD_GO_TO_TRACK:
        return Leave::go_to_track;
    case CMD_DRIVE_OUT:
    case CMD_DRIVE_OUT_ALT:
        return Leave::drive_out;
    case CMD_PROGRAMME:
        return Leave::programme;
    case CMD_FADE_LEAVE:
        return Leave::flying_lap;
    default:
        return std::nullopt;
    }
}

inline void split_message(const char *message, std::string &title, std::string &body)
{
    std::string m(message);
    size_t nl = m.find('\n');
    title = nl == std::string::npos ? m : m.substr(0, nl);
    body = nl == std::string::npos ? std::string() : m.substr(nl + 1);
}
constexpr size_t MAX_ENTRIES = 64;
constexpr float HOLD_S = 1.0e9f, HOLD_FLOOR_S = 1.0e8f;
constexpr uint8_t PAUSE_RED_FLAG = 4;
constexpr uint32_t MAX_VEHICLE = 0x1f;

inline constexpr const char *VT_RED_FLAG_SYSTEM = "vt_Sess_RedFlagSystem";
inline constexpr const char *VT_STATUS_MESSAGE = "vt_Sess_RedFlagStatusChangedMessage";
inline constexpr const char *VT_WAVED_MESSAGE = "vt_Sess_RedFlagWavedMessage";
inline constexpr const char *POST = "Ne_Post_BusMessage";
inline constexpr const char *BUS = "g_Game_MessageBus";
inline constexpr const char *RETURN_TO_GARAGE = "Game_Garage_ReturnVehicleToGarage";
inline constexpr const char *RELEASE_TIME = "g_Sess_PitDecision_NextGarageReleaseTime";
inline constexpr const char *ADD_PAUSE = "Sess_SessionTimeSystem_AddPauseReason";
inline constexpr const char *REMOVE_PAUSE = "Sess_SessionTimeSystem_RemovePauseReason";

inline constexpr const char *HUD_RED = "flags_red";
inline constexpr const char *HUD_BANNER = "red_flag_deployed";
inline constexpr const char *HUD_YELLOW_PREFIX = "flags_yellow";
constexpr int YELLOW_RELEASE_FRAMES = 10;
constexpr int HUD_REOPEN_FRAMES = 60;

inline bool yellow_message(const char *id)
{
    return id && std::strncmp(id, HUD_YELLOW_PREFIX, std::strlen(HUD_YELLOW_PREFIX)) == 0;
}

enum class System { red_flag, garage, pit };

struct Env {
    std::function<bool(uintptr_t addr, void *out, size_t n)> read;
    std::function<bool(uintptr_t addr, const void *in, size_t n)> write;
    std::function<bool()> flow_thread;
    std::function<uintptr_t(const char *)> resolve;
    std::function<uintptr_t(System)> system;
    std::function<int32_t()> session_type;
    std::function<int32_t()> red_flag_option;
    std::function<bool(uint32_t &vehicle, uint8_t &pit_status)> player_pit;
    std::function<bool(GarageLeave &)> fire_leave;
    std::function<void(const std::string &title, const std::string &body)> popup;
    std::function<uint32_t(const char *id)> hud_open;
    std::function<bool(uint32_t)> hud_live;
    std::function<bool(uint32_t)> hud_close;
    std::function<int()> hud_close_yellow;
    std::function<uint64_t(uintptr_t fn, uintptr_t a, uintptr_t b, uintptr_t c)> call;
    std::function<void(const std::string &)> log;
};

inline bool race_session(int32_t type) { return type >= 15 && type <= 17; }

template <class Tag> struct Logic {
    enum class Op : uint8_t { show, withdraw, send, send_all, hold, pause, resume };
    struct Request {
        Op op;
        uint32_t a = 0, b = 0;
    };

    static inline Env deps;
    static inline std::recursive_mutex lock;
    static inline std::vector<Request> queued;
    static inline uintptr_t session = 0;
    static inline uintptr_t flag_system = 0;
    static inline uint32_t hud_red = 0, hud_banner = 0;
    static inline bool hud_up = false, hud_gone_logged = false;
    static inline int hud_reopen_wait = 0, hud_reopened = 0;
    static inline std::atomic<bool> yellow_held{false}, yellow_logged{false};
    static inline bool open_banner = false, hold_yellow = true;
    static inline int yellow_release = 0;
    static inline bool exit_held = false;
    static inline uint8_t player_was = PIT_UNKNOWN;
    static inline uintptr_t paused_clock = 0;

    template <class T> static T rd(uintptr_t a, T def = T{})
    {
        T v{};
        return a && deps.read && deps.read(a, &v, sizeof v) ? v : def;
    }
    template <class T> static bool wr(uintptr_t a, T v) { return a && deps.write && deps.write(a, &v, sizeof v); }
    static uintptr_t resolve(const char *name) { return deps.resolve ? deps.resolve(name) : 0; }
    static uintptr_t system(System s) { return deps.system ? deps.system(s) : 0; }
    static void note(const std::string &s)
    {
        if (deps.log)
            deps.log(s);
    }
    static bool on_flow() { return !deps.flow_thread || deps.flow_thread(); }

    static int queue(Op op, uint32_t a = 0, uint32_t b = 0)
    {
        std::lock_guard<std::recursive_mutex> g(lock);
        queued.push_back({op, a, b});
        return SWOFTY_ASSET_OK;
    }

    static int post(uintptr_t vtable, uint8_t value)
    {
        uintptr_t slot = resolve(BUS), fn = resolve(POST), holder = rd<uintptr_t>(slot), bus = rd<uintptr_t>(holder + HOLDER_BUS);
        if (!slot || !fn)
            return SWOFTY_ASSET_UNAVAILABLE;
        if (!bus || !rd<uint8_t>(bus + BUS_ACTIVE))
            return SWOFTY_ASSET_LATE;
        alignas(8) uint8_t msg[0x18] = {};
        std::memcpy(msg, &vtable, sizeof vtable);
        msg[0x10] = value;
        deps.call(fn, bus, reinterpret_cast<uintptr_t>(msg), 0);
        return SWOFTY_ASSET_OK;
    }

    static int show()
    {
        int32_t type = deps.session_type ? deps.session_type() : -1;
        if (type < 0)
            return SWOFTY_ASSET_LATE;
        if (race_session(type)) {
            note("[race-control] show_red_flag refused: session type " + std::to_string(type) +
                 " is a race; the game owns its red flag");
            return SWOFTY_REFUSED;
        }
        uintptr_t rfs = system(System::red_flag), status = resolve(VT_STATUS_MESSAGE), waved = resolve(VT_WAVED_MESSAGE);
        if (!status || !waved || !resolve(POST) || !resolve(BUS)) {
            note("[race-control] show_red_flag unavailable: the red flag messages or the bus do not resolve on this build");
            return SWOFTY_ASSET_UNAVAILABLE;
        }
        if (!rfs)
            return SWOFTY_ASSET_LATE;
        uint8_t state = rd<uint8_t>(rfs + RF_STATE, 0xff);
        if (state != 0) {
            note("[race-control] show_red_flag refused: the red flag is already in state " + std::to_string(state));
            return SWOFTY_REFUSED;
        }
        if (!wr<float>(rfs + RF_COUNTDOWN, HOLD_S) || !wr<uint8_t>(rfs + RF_STATE, 1))
            return SWOFTY_ASSET_INVALID;
        flag_system = rfs;
        int a = post(status, 1), b = post(waved, 0);
        note("[race-control] red flag shown in session type " + std::to_string(type) + " (status message " + std::to_string(a) +
             ", waved message " + std::to_string(b) + ")");
        open_hud();
        return SWOFTY_ASSET_OK;
    }

    static const char *hud_state(uint32_t token) { return token ? "open" : "not built"; }

    static bool hud_live(uint32_t token) { return token && deps.hud_live && deps.hud_live(token); }

    static bool hud_close(uint32_t &token)
    {
        bool closed = token && deps.hud_close && deps.hud_close(token);
        token = 0;
        return closed;
    }

    static void open_hud()
    {
        hud_close(hud_red);
        hud_close(hud_banner);
        yellow_logged = false;
        yellow_release = 0;
        yellow_held = hold_yellow;
        hud_up = true;
        hud_gone_logged = false;
        hud_reopen_wait = 0;
        hud_reopened = 0;
        int closed = hold_yellow && deps.hud_close_yellow ? deps.hud_close_yellow() : 0;
        if (open_banner && deps.hud_open)
            hud_banner = deps.hud_open(HUD_BANNER);
        if (deps.hud_open)
            hud_red = deps.hud_open(HUD_RED);
        note(std::string("[race-control] red flag hud: ") + HUD_RED + " " + hud_state(hud_red) + ", " + HUD_BANNER + " " +
             (open_banner ? hud_state(hud_banner) : "off") +
             (hold_yellow ? ", open yellow messages closed: " + std::to_string(closed) : " (yellow messages not held)"));
    }

    static void close_hud(bool release_now)
    {
        if (hud_up || hud_red || hud_banner) {
            bool red = hud_close(hud_red), banner = hud_close(hud_banner);
            note(std::string("[race-control] red flag hud closed: ") + HUD_RED + " " + (red ? "closed" : "already gone") + ", " +
                 HUD_BANNER + " " +
                 (banner        ? "closed"
                  : open_banner ? "already gone"
                                : "off"));
        }
        hud_up = false;
        hud_reopen_wait = 0;
        if (release_now) {
            yellow_release = 0;
            yellow_held = false;
        } else if (yellow_held) {
            yellow_release = YELLOW_RELEASE_FRAMES;
        }
    }

    static void drop_flag(bool release_now)
    {
        close_hud(release_now);
        flag_system = 0;
    }

    // While the flag is out: the game removes HUD messages when the HUD changes (the garage screen, for one), which
    // zeroes the held handle. The banner is a one-shot and is only forgotten; flags_red is opened again once the
    // player is out of the garage, at most every HUD_REOPEN_FRAMES frames.
    static void hud_tick()
    {
        if (!hud_up)
            return;
        if (hud_reopen_wait > 0)
            hud_reopen_wait--;
        if (hud_banner && !hud_live(hud_banner))
            hud_close(hud_banner);
        if (hud_red && hud_live(hud_red))
            return;
        if (hud_red) {
            hud_close(hud_red);
            if (!hud_gone_logged) {
                hud_gone_logged = true;
                note(std::string("[race-control] the game removed ") + HUD_RED +
                     " (the HUD changed); it opens again once the player is out of the garage");
            }
        }
        if (hud_reopen_wait > 0)
            return;
        uint32_t vehicle = 0;
        uint8_t pit = 0;
        if (deps.player_pit && deps.player_pit(vehicle, pit) && in_garage(pit))
            return;
        if (!deps.hud_open)
            return;
        hud_reopen_wait = HUD_REOPEN_FRAMES;
        hud_red = deps.hud_open(HUD_RED);
        if (hud_red && hud_reopened++ == 0)
            note(std::string("[race-control] ") + HUD_RED + " opened again while the red flag is out");
    }

    static void release_tick()
    {
        if (yellow_release > 0 && --yellow_release == 0)
            yellow_held = false;
    }

    static bool watches(const char *id) { return yellow_message(id); }

    static bool refuses(const char *id)
    {
        if (!yellow_held.load(std::memory_order_relaxed) || !yellow_message(id))
            return false;
        if (!yellow_logged.exchange(true))
            note(std::string("[race-control] '") + std::string(id).substr(0, 64) +
                 "' refused while the red flag is held (the zones' red flag reads as a yellow; further refusals are not logged)");
        return true;
    }

    static int withdraw()
    {
        if (!flag_system)
            return SWOFTY_ASSET_LATE;
        uintptr_t rfs = system(System::red_flag), vt = resolve(VT_RED_FLAG_SYSTEM);
        if (rfs != flag_system) {
            drop_flag(true);
            return SWOFTY_ASSET_LATE;
        }
        if (!vt || rd<uintptr_t>(rfs) != vt) {
            note("[race-control] withdraw_red_flag unavailable: the RedFlagSystem vtable does not resolve or does not match");
            return SWOFTY_ASSET_UNAVAILABLE;
        }
        uintptr_t reset = rd<uintptr_t>(vt + RF_RESET_SLOT * 8);
        if (!reset)
            return SWOFTY_ASSET_UNAVAILABLE;
        close_hud(false);
        deps.call(reset, rfs, 0, 0);
        flag_system = 0;
        note("[race-control] red flag withdrawn");
        return SWOFTY_ASSET_OK;
    }

    template <class F> static void each_car(uintptr_t gs, F &&f)
    {
        uintptr_t b = rd<uintptr_t>(gs + GS_ENTRIES), e = rd<uintptr_t>(gs + GS_ENTRIES_END);
        if (!b || e <= b || (e - b) % 8 || (e - b) / 8 > MAX_ENTRIES)
            return;
        for (uintptr_t at = b; at < e; at += 8) {
            uintptr_t entry = rd<uintptr_t>(at);
            if (!entry)
                continue;
            for (uintptr_t h : ENTRY_HOLDERS) {
                uintptr_t holder = rd<uintptr_t>(entry + h);
                if (!holder)
                    continue;
                uintptr_t car = rd<uintptr_t>(holder);
                if (car)
                    f(entry, uint32_t(rd<uint8_t>(car + CAR_VEHICLE, 0xff)));
            }
        }
    }

    // The pause menu's Return to Garage (Game_InGameMenuVM_OnReturnToGarage) refuses a car whose pit lane record
    // (PitLaneSystem +0x68, 0x10 per car, state +4) reads 0 or 9 to 12, and a car whose return is already pending
    // (GarageSystem +0x220). Returning such a car anyway fades the player to black and waits for an entry into the
    // garage that never comes. nullptr when the game would take the car.
    static const char *refusal(uintptr_t gs, uint32_t vehicle, uint32_t &pit)
    {
        pit = PIT_UNKNOWN;
        uintptr_t lane = system(System::pit);
        uintptr_t rec = lane && vehicle < PIT_RECORD_CARS ? rd<uintptr_t>(lane + PIT_RECORDS + vehicle * PIT_RECORD_STRIDE) : 0;
        if (!rec || (rec & 3) || !deps.read || !deps.read(rec + PIT_RECORD_STATE, &pit, sizeof pit) || pit > 15) {
            pit = PIT_UNKNOWN;
            return "its pit lane record does not read";
        }
        if (pit == PIT_INACTIVE_IN_GARAGE || (pit >= 9 && pit <= 12))
            return "it is already in its garage";
        if (rd<uint8_t>(gs + GS_PENDING_RETURN, 0xff) == vehicle)
            return "a Return to Garage is already pending for it";
        return nullptr;
    }

    static int send(uint32_t vehicle)
    {
        if (vehicle > MAX_VEHICLE)
            return SWOFTY_ASSET_INVALID;
        uintptr_t gs = system(System::garage), fn = resolve(RETURN_TO_GARAGE);
        if (!fn)
            return SWOFTY_ASSET_UNAVAILABLE;
        if (!gs)
            return SWOFTY_ASSET_LATE;
        uintptr_t found = 0;
        each_car(gs, [&](uintptr_t entry, uint32_t v) {
            if (v == vehicle && !found)
                found = entry;
        });
        if (!found) {
            note("[pitlane] send_to_garage: vehicle " + std::to_string(vehicle) + " has no garage entry");
            return SWOFTY_ASSET_INVALID;
        }
        uint32_t pit = 0;
        if (const char *why = refusal(gs, vehicle, pit)) {
            note("[pitlane] send_to_garage: vehicle " + std::to_string(vehicle) + " not sent: " + why + " (pit status " +
                 (pit == PIT_UNKNOWN ? std::string("unknown") : std::to_string(pit)) + ")");
            return SWOFTY_REFUSED;
        }
        deps.call(fn, found, vehicle, 0);
        note("[pitlane] vehicle " + std::to_string(vehicle) + " sent to its garage");
        return SWOFTY_ASSET_OK;
    }

    static int send_all()
    {
        uintptr_t gs = system(System::garage), fn = resolve(RETURN_TO_GARAGE);
        if (!fn)
            return SWOFTY_ASSET_UNAVAILABLE;
        if (!gs)
            return SWOFTY_ASSET_LATE;
        int n = 0, skipped = 0;
        std::string which;
        each_car(gs, [&](uintptr_t entry, uint32_t v) {
            if (v > MAX_VEHICLE)
                return;
            uint32_t pit = 0;
            if (refusal(gs, v, pit)) {
                skipped++;
                which += (which.empty() ? "" : ", ") + std::to_string(v) + " (pit status " +
                         (pit == PIT_UNKNOWN ? std::string("unknown") : std::to_string(pit)) + ")";
                return;
            }
            deps.call(fn, entry, v, 0);
            n++;
        });
        reassert_hold();
        note("[pitlane] " + std::to_string(n) + " cars sent to their garages" +
             (skipped ? ", " + std::to_string(skipped) + " skipped (the game's Return to Garage refuses them): " + which : ""));
        if (n)
            return SWOFTY_ASSET_OK;
        return skipped ? int(SWOFTY_REFUSED) : int(SWOFTY_ASSET_LATE);
    }

    static int hold(bool held)
    {
        uintptr_t at = resolve(RELEASE_TIME);
        if (!at)
            return SWOFTY_ASSET_UNAVAILABLE;
        if (!wr<float>(at, held ? FLT_MAX : 0.0f))
            return SWOFTY_ASSET_INVALID;
        exit_held = held;
        player_was = PIT_UNKNOWN;
        note(std::string("[pitlane] garage exit ") + (held ? "held" : "released"));
        return SWOFTY_ASSET_OK;
    }

    static void reassert_hold()
    {
        uintptr_t at = resolve(RELEASE_TIME);
        if (exit_held && rd<float>(at) != FLT_MAX)
            wr<float>(at, FLT_MAX);
    }

    static bool in_garage(uint8_t pit)
    {
        return pit == PIT_INACTIVE_IN_GARAGE || (pit >= PIT_PUSHED_INTO_GARAGE && pit <= PIT_LEAVING_GARAGE);
    }

    // A leave the player started before the hold (a fade already queued) still reaches the game's exit request; once
    // the car is out of the garage while the exit is held it goes back.
    static void watch_player()
    {
        uint32_t vehicle = 0;
        uint8_t pit = 0;
        if (!exit_held || !deps.player_pit || !deps.player_pit(vehicle, pit))
            return;
        if (player_was != PIT_UNKNOWN && in_garage(player_was) && !in_garage(pit)) {
            note(
                "[pitlane] the player left the garage while the exit was held (a leave already under way); sending the car back");
            send(vehicle);
        }
        player_was = pit;
    }

    static uintptr_t clock()
    {
        uintptr_t rfs = system(System::red_flag);
        return rfs ? rd<uintptr_t>(rfs + RF_CLOCK) : 0;
    }

    static bool remote_clock(uintptr_t c)
    {
        if (rd<uint32_t>(c + CLOCK_MODE, CLOCK_LOCAL_MAX + 1) <= CLOCK_LOCAL_MAX)
            return false;
        note("[sessions] the session clock is remote (a network client's); the game ignores its pause reasons");
        return true;
    }

    static int pause()
    {
        uintptr_t fn = resolve(ADD_PAUSE), c = clock();
        if (!fn)
            return SWOFTY_ASSET_UNAVAILABLE;
        if (!c)
            return SWOFTY_ASSET_LATE;
        if (remote_clock(c))
            return SWOFTY_ASSET_UNAVAILABLE;
        if (paused_clock == c)
            return SWOFTY_ASSET_OK;
        deps.call(fn, c, PAUSE_RED_FLAG, 0);
        paused_clock = c;
        note("[sessions] session clock paused (red flag reason)");
        return SWOFTY_ASSET_OK;
    }

    static int resume()
    {
        uintptr_t fn = resolve(REMOVE_PAUSE), c = clock();
        if (!fn)
            return SWOFTY_ASSET_UNAVAILABLE;
        if (!paused_clock)
            return SWOFTY_ASSET_OK;
        if (c != paused_clock) {
            paused_clock = 0;
            return SWOFTY_ASSET_LATE;
        }
        if (remote_clock(c))
            return SWOFTY_ASSET_UNAVAILABLE;
        deps.call(fn, c, PAUSE_RED_FLAG, 0);
        paused_clock = 0;
        note("[sessions] session clock resumed");
        return SWOFTY_ASSET_OK;
    }

    static int run(const Request &r)
    {
        switch (r.op) {
        case Op::show:
            return show();
        case Op::withdraw:
            return withdraw();
        case Op::send:
            return send(r.a);
        case Op::send_all:
            return send_all();
        case Op::hold:
            return hold(r.a != 0);
        case Op::pause:
            return pause();
        default:
            return resume();
        }
    }

    static int request(Op op, uint32_t a = 0, uint32_t b = 0)
    {
        std::lock_guard<std::recursive_mutex> g(lock);
        if (!on_flow())
            return queue(op, a, b);
        return run({op, a, b});
    }

    // The session ended (the RedFlagSystem went away or changed): the game objects are gone, so only the global release
    // time is put back.
    static void session_ended()
    {
        if (exit_held) {
            uintptr_t at = resolve(RELEASE_TIME);
            wr<float>(at, 0.0f);
            note("[pitlane] session ended with the garage exit held; released");
        }
        exit_held = false;
        player_was = PIT_UNKNOWN;
        drop_flag(true);
        paused_clock = 0;
    }

    static void frame()
    {
        std::lock_guard<std::recursive_mutex> g(lock);
        uintptr_t rfs = system(System::red_flag);
        if (rfs != session) {
            if (session)
                session_ended();
            session = rfs;
        }
        if (flag_system && rfs == flag_system) {
            if (rd<uint8_t>(rfs + RF_STATE) != 1) {
                drop_flag(false);
                note("[race-control] the red flag shown by the core was reset by the game");
            } else if (rd<float>(rfs + RF_COUNTDOWN) < HOLD_FLOOR_S) {
                wr<float>(rfs + RF_COUNTDOWN, HOLD_S);
            }
        }
        hud_tick();
        release_tick();
        reassert_hold();
        watch_player();
        std::vector<Request> todo;
        todo.swap(queued);
        for (const Request &r : todo) {
            int res = run(r);
            if (res != SWOFTY_ASSET_OK)
                note("[sessions] queued session operation " + std::to_string(int(r.op)) + " not applied (result " +
                     std::to_string(res) + ")");
        }
    }

    // A garage cockpit command: true lets the game run it. A leave command fires session.garage.leave; refused, the
    // message (if any) goes to the game's popup and the handler returns before the game acts on the press.
    static bool leave(uint32_t hash)
    {
        std::optional<Leave> action = leave_action(hash);
        if (!action)
            return true;
        GarageLeave e{};
        e.size = sizeof e;
        e.payload_version = GarageLeave::version;
        uint32_t vehicle = SWOFTY_LIVE_NO_CAR;
        uint8_t pit = 0;
        if (!deps.player_pit || !deps.player_pit(vehicle, pit))
            vehicle = SWOFTY_LIVE_NO_CAR;
        e.car = vehicle;
        e.command = hash;
        e.action = *action;
        {
            std::lock_guard<std::recursive_mutex> g(lock);
            e.held = exit_held ? 1 : 0;
        }
        e.refuse = e.held;
        if (e.refuse)
            std::snprintf(e.message, sizeof e.message, "%s", LEAVE_REFUSED);
        bool replaced = deps.fire_leave && !deps.fire_leave(e);
        if (!e.refuse && !replaced)
            return true;
        e.message[sizeof e.message - 1] = 0;
        note(std::string("[pitlane] garage leave (") + swofty::pitlane::name(e.action) + ") refused" +
             (replaced ? " by a replace handler"
              : e.held ? ": the garage exit is held"
                       : " by a handler"));
        if (e.message[0] && deps.popup) {
            std::string title, body;
            split_message(e.message, title, body);
            deps.popup(title, body);
        }
        return false;
    }

    static int op_show() { return request(Op::show); }
    static int op_withdraw() { return request(Op::withdraw); }
    static int op_held()
    {
        std::lock_guard<std::recursive_mutex> g(lock);
        return flag_system ? 1 : 0;
    }
    static int op_frequency(int32_t *value)
    {
        int32_t v = deps.red_flag_option ? deps.red_flag_option() : -1;
        if (v < 0 || v > 3)
            return SWOFTY_ASSET_LATE;
        if (value)
            *value = v;
        return SWOFTY_ASSET_OK;
    }
    static int op_send(uint32_t car) { return car > MAX_VEHICLE ? SWOFTY_ASSET_INVALID : request(Op::send, car); }
    static int op_send_all() { return request(Op::send_all); }
    static int op_hold(int held) { return request(Op::hold, held ? 1u : 0u); }
    static int op_exit_held()
    {
        std::lock_guard<std::recursive_mutex> g(lock);
        return exit_held ? 1 : 0;
    }
    static int op_pause() { return request(Op::pause); }
    static int op_resume() { return request(Op::resume); }
    static int op_paused()
    {
        std::lock_guard<std::recursive_mutex> g(lock);
        return paused_clock ? 1 : 0;
    }
};

// The core's table entries (session_flags.cpp), installed in SwoftyCoreSessionOps by session_points.cpp.
void setup();
int op_red_flag_show();
int op_red_flag_withdraw();
int op_red_flag_held();
int op_red_flag_frequency(int32_t *value);
int op_garage_send(uint32_t car);
int op_garage_send_all();
int op_garage_exit_hold(int held);
int op_garage_exit_held();
int op_clock_pause();
int op_clock_resume();
int op_clock_paused();
bool garage_command(uint32_t hash);
bool hud_message_refused(const char *id);
bool hud_message_watched(const char *id);

}
