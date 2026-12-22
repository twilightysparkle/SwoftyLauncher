#pragma once
#include <algorithm>
#include <atomic>
#include <cfloat>
#include <iterator>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <functional>
#include <mutex>
#include <string>
#include <vector>

#include <optional>
#include <utility>

#include <swofty/systems/pitlane.hpp>

#include "core/guards/session/option_condition_logic.hpp"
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
//
// Version 4, the player's own trips in practice and qualifying:
//   return:    Game_Garage_ReturnVehicleToGarage(entry, player, virtualise 1), the pause menu's Return to Garage: the rest
//              of the lap's fuel and wear, and the clock skip the game leaves out in an online career
//   lift:      a mode's optionRestrictions are groups in g_Game_OptionsStore +0x360 (stride 0x10, group [+8], djb2 of the
//              name at group +8) holding 0x38-byte restrictions at +0x18..+0x20 (the restricted option at +0x10, whose
//              registered list is +0x108..+0x110). Lifting runs Game_OptionBinding_Detach on each registered one and
//              putting back Game_OptionRestriction_Register, the pair Game_Network_ApplyOptionRestrictionsOnce uses;
//              only while the group is still applied (its select count +0x54 at its target +0x50)
//   place:     a leave with a place runs as the garage's flying lap leave (command CMD_FADE_LEAVE, request 1, which
//              ends in the RollingStartMessage). For the pit exit the Game_RollingStartSystem_PlaceVehicle wrap moves
//              the player's record (sys +0x80 + car*0x28: start, end lap fractions) to the end of the track's
//              pitlane_exit_zone markup item, or plr_pit_trgr's, before the game places the car and charges the lap
//              up to it. Markup: [[[sys+0x30]+0x28]+0x38] holds the per-type item lists at [+8] + type*0x20 (+8 begin,
//              +0x10 end), items with +0x10 start and +0x14 end
//   player:    a garage cockpit press is the cockpit's own car (GarageCockpitViewModel +0x2f0, which its bind sets from
//              Sess_Get_PlayerVehicleIndex(ctx, 0) and the handler posts as MessageRequestVehicleExitGarage +0x10). Away
//              from the cockpit the player is the live session's, else the cockpit's car seen earlier in the session.
//              The player's pit state is the PitLaneSystem record send reads, so neither needs the live state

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
constexpr uintptr_t COCKPIT_VEHICLE = 0x2f0;
inline constexpr const char *LEAVE_REFUSED = "Pit exit closed\nThe pit exit is closed. Wait in the garage until it opens.";

using Leave = swofty::pitlane::Leave;
using Place = swofty::pitlane::Place;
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

constexpr uintptr_t STORE_GROUPS = 0x360, STORE_GROUPS_END = 0x368, STORE_GROUP_STRIDE = 0x10, STORE_GROUP = 0x8;
constexpr uintptr_t GROUP_HASH = 0x8, GROUP_RESTRICTIONS = 0x18, GROUP_RESTRICTIONS_END = 0x20, GROUP_TARGET = 0x50,
                    GROUP_COUNT = 0x54;
constexpr uintptr_t RESTRICTION_SIZE = 0x38, RESTRICTION_OPTION = 0x10, OPTION_RESTRICTIONS = 0x108,
                    OPTION_RESTRICTIONS_END = 0x110;
constexpr size_t MAX_GROUPS = 4096, MAX_GROUP_RESTRICTIONS = 64, MAX_OPTION_RESTRICTIONS = 256;
constexpr uint32_t ALL_RESTRICTIONS = SWOFTY_PIT_RESTRICTION_NO_FLYING_LAP | SWOFTY_PIT_RESTRICTION_NO_RETURN_TO_GARAGE;

struct RestrictionName {
    uint32_t bit, hash;
    const char *name;
};
inline constexpr RestrictionName RESTRICTIONS[] = {
    {SWOFTY_PIT_RESTRICTION_NO_FLYING_LAP, 0x45497546, "no_flying_lap"},
    {SWOFTY_PIT_RESTRICTION_NO_RETURN_TO_GARAGE, 0x418b46e9, "no_return_to_garage"},
};

constexpr uintptr_t RS_RECORDS = 0x80, RS_RECORD_STRIDE = 0x28, RS_START = 0x0, RS_END = 0x4;
constexpr uintptr_t RS_MARKUP = 0x30, MARKUP_TRACK = 0x28, MARKUP_CONTAINER = 0x38, CONTAINER_LISTS = 0x8,
                    CONTAINER_LISTS_END = 0x10, MARKUP_LIST_STRIDE = 0x20, MARKUP_LIST_BEGIN = 0x8, MARKUP_LIST_END = 0x10,
                    ITEM_START = 0x10, ITEM_END = 0x14;
constexpr size_t MAX_MARKUP_ITEMS = 64;
constexpr float DEFAULT_ROLL = 0.01f, MAX_ROLL = 0.25f;
constexpr int PLACE_FRAMES = 1800;

struct MarkupType {
    uint32_t type;
    const char *name;
};
inline constexpr MarkupType PIT_EXIT_ZONES[] = {{11, "pitlane_exit_zone"}, {17, "plr_pit_trgr"}};

inline bool garage_session(int32_t type) { return (type >= 1 && type <= 8) || (type >= 10 && type <= 13); }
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
inline constexpr const char *OPTIONS_STORE = "g_Game_OptionsStore";
inline constexpr const char *DETACH = "Game_OptionBinding_Detach";
inline constexpr const char *REGISTER = "Game_OptionRestriction_Register";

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

enum class LiveRead : uint8_t { ok, off, no_session, no_player_flag, no_player };

struct LivePlayer {
    LiveRead read = LiveRead::off;
    int32_t player = -1;
};

struct Env {
    std::function<bool(uintptr_t addr, void *out, size_t n)> read;
    std::function<bool(uintptr_t addr, const void *in, size_t n)> write;
    std::function<bool()> flow_thread;
    std::function<uintptr_t(const char *)> resolve;
    std::function<uintptr_t(System)> system;
    std::function<int32_t()> session_type;
    std::function<int32_t()> red_flag_option;
    std::function<LivePlayer()> live_player;
    std::function<bool(GarageLeave &)> fire_leave;
    std::function<bool()> place_site;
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
    enum class Op : uint8_t { show, withdraw, send, send_all, hold, pause, resume, send_charged, lift };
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
    static inline uint32_t place_car = SWOFTY_LIVE_NO_CAR;
    static inline int place_frames = 0;
    static inline uint32_t cockpit_car = SWOFTY_LIVE_NO_CAR;
    static inline uintptr_t cockpit_session = 0;
    static inline std::string player_said;
    static inline std::vector<uintptr_t> lifted[std::size(RESTRICTIONS)];
    static inline uint32_t lifted_bits = 0;
    static inline uintptr_t lift_session = 0;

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
        if (player_pit(vehicle, pit) && in_garage(pit))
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
    static uint8_t pit_state(uint32_t vehicle, std::string *why = nullptr)
    {
        uintptr_t lane = system(System::pit);
        uintptr_t rec = lane && vehicle < PIT_RECORD_CARS ? rd<uintptr_t>(lane + PIT_RECORDS + vehicle * PIT_RECORD_STRIDE) : 0;
        uint32_t state = 0;
        bool read = rec && !(rec & 3) && deps.read && deps.read(rec + PIT_RECORD_STATE, &state, sizeof state);
        if (read && state <= 15)
            return uint8_t(state);
        if (why) {
            std::string car = "vehicle " + std::to_string(vehicle);
            if (!lane)
                *why = "the pit lane system is not found";
            else if (!rec || (rec & 3))
                *why = car + " has no pit lane record";
            else if (!read)
                *why = car + "'s pit lane record does not read";
            else
                *why = car + "'s pit state reads " + std::to_string(state);
        }
        return PIT_UNKNOWN;
    }

    static const char *refusal(uintptr_t gs, uint32_t vehicle, uint32_t &pit)
    {
        pit = pit_state(vehicle);
        if (pit == PIT_UNKNOWN)
            return "its pit lane record does not read";
        if (pit == PIT_INACTIVE_IN_GARAGE || (pit >= 9 && pit <= 12))
            return "it is already in its garage";
        if (rd<uint8_t>(gs + GS_PENDING_RETURN, 0xff) == vehicle)
            return "a Return to Garage is already pending for it";
        return nullptr;
    }

    static int send(uint32_t vehicle, uint8_t virtualise = 0)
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
        deps.call(fn, found, vehicle, virtualise);
        note("[pitlane] vehicle " + std::to_string(vehicle) + " sent to its garage" +
             (virtualise ? " with the game's Return to Garage charge" : ""));
        return SWOFTY_ASSET_OK;
    }

    struct Me {
        uint32_t vehicle = SWOFTY_LIVE_NO_CAR;
        std::string from, live, why;
    };

    static bool live_ok(const LivePlayer &p)
    {
        return p.read == LiveRead::ok && p.player >= 0 && uint32_t(p.player) <= MAX_VEHICLE;
    }

    static std::string live_why(const LivePlayer &p)
    {
        switch (p.read) {
        case LiveRead::off:
            return "the live state is off, the telemetry feature is not on";
        case LiveRead::no_session:
            return "the live state has no session";
        case LiveRead::no_player_flag:
            return "the live session does not read the player";
        default:
            return "the live session's player index is " + std::to_string(p.player);
        }
    }

    static void remember_cockpit(uint32_t car)
    {
        std::lock_guard<std::recursive_mutex> g(lock);
        cockpit_car = car;
        cockpit_session = system(System::red_flag);
    }

    static uint32_t cockpit_seen()
    {
        std::lock_guard<std::recursive_mutex> g(lock);
        uintptr_t now = system(System::red_flag);
        return now && now == cockpit_session ? cockpit_car : SWOFTY_LIVE_NO_CAR;
    }

    // The player's vehicle: the garage cockpit's own car for a press there, else the live session's player, else the
    // cockpit's car seen earlier in this session.
    static bool me(Me &m, uint32_t pressed = SWOFTY_LIVE_NO_CAR)
    {
        LivePlayer lp = deps.live_player ? deps.live_player() : LivePlayer{};
        bool live = live_ok(lp);
        if (pressed <= MAX_VEHICLE) {
            m.vehicle = pressed;
            m.from = "the garage cockpit";
            m.live = !live                            ? live_why(lp)
                     : uint32_t(lp.player) != pressed ? "the live session reads vehicle " + std::to_string(lp.player)
                                                      : std::string();
            return true;
        }
        if (live) {
            m.vehicle = uint32_t(lp.player);
            m.from = "the live session";
            return true;
        }
        m.live = live_why(lp);
        uint32_t seen = cockpit_seen();
        if (seen <= MAX_VEHICLE) {
            m.vehicle = seen;
            m.from = "the garage cockpit earlier this session";
            return true;
        }
        m.why = m.live + "; the garage cockpit gave no vehicle this session";
        return false;
    }

    static void say_player(const std::string &line)
    {
        std::lock_guard<std::recursive_mutex> g(lock);
        if (line == player_said)
            return;
        player_said = line;
        note(line);
    }

    // The player's car and its pit state for the frame's watchers; what does not read is logged once per session.
    static bool player_pit(uint32_t &vehicle, uint8_t &pit)
    {
        Me m;
        if (!me(m)) {
            say_player("[pitlane] the player's car does not read: " + m.why);
            return false;
        }
        std::string why;
        pit = pit_state(m.vehicle, &why);
        if (pit == PIT_UNKNOWN) {
            say_player("[pitlane] the player's vehicle " + std::to_string(m.vehicle) + " (from " + m.from +
                       ") has no pit state: " + why);
            return false;
        }
        vehicle = m.vehicle;
        return true;
    }

    // Only the player's own car in practice or qualifying: the game charges the lap only for the local human, and the
    // one-shot sessions and the time trial put cars out and back their own way. Empty when it may go.
    static std::string own_trip_refusal(uint32_t vehicle, int32_t &type, Me &m, uint32_t pressed = SWOFTY_LIVE_NO_CAR)
    {
        type = deps.session_type ? deps.session_type() : -1;
        if (!me(m, pressed))
            return "the player's car does not read: " + m.why;
        if (vehicle != m.vehicle)
            return "it is not the player's car (the player's is vehicle " + std::to_string(m.vehicle) + ", from " + m.from + ")";
        if (!garage_session(type))
            return "the session is not practice or qualifying";
        return {};
    }

    static int send_charged(uint32_t vehicle)
    {
        int32_t type = -1;
        Me m;
        std::string why = own_trip_refusal(vehicle, type, m);
        if (!why.empty()) {
            note("[pitlane] return_to_garage: vehicle " + std::to_string(vehicle) + " not sent: " + why + " (session type " +
                 std::to_string(type) + ")");
            return type < 0 ? int(SWOFTY_ASSET_LATE) : int(SWOFTY_REFUSED);
        }
        return send(vehicle, 1);
    }

    template <class F> static void each_restriction(uintptr_t group, F &&f)
    {
        uintptr_t b = rd<uintptr_t>(group + GROUP_RESTRICTIONS), e = rd<uintptr_t>(group + GROUP_RESTRICTIONS_END);
        if (!b || e <= b || (e - b) % RESTRICTION_SIZE || (e - b) / RESTRICTION_SIZE > MAX_GROUP_RESTRICTIONS)
            return;
        for (uintptr_t r = b; r < e; r += RESTRICTION_SIZE)
            f(r);
    }

    static uintptr_t restriction_group(uint32_t hash)
    {
        uintptr_t st = rd<uintptr_t>(resolve(OPTIONS_STORE));
        uintptr_t b = rd<uintptr_t>(st + STORE_GROUPS), e = rd<uintptr_t>(st + STORE_GROUPS_END);
        if (!st || !b || e <= b || (e - b) % STORE_GROUP_STRIDE || (e - b) / STORE_GROUP_STRIDE > MAX_GROUPS)
            return 0;
        for (uintptr_t at = b; at < e; at += STORE_GROUP_STRIDE) {
            uintptr_t g = rd<uintptr_t>(at + STORE_GROUP);
            if (g && rd<uint32_t>(g + GROUP_HASH) == hash)
                return g;
        }
        return 0;
    }

    static bool registered(uintptr_t restriction)
    {
        uintptr_t option = rd<uintptr_t>(restriction + RESTRICTION_OPTION);
        uintptr_t b = rd<uintptr_t>(option + OPTION_RESTRICTIONS), e = rd<uintptr_t>(option + OPTION_RESTRICTIONS_END);
        if (!option || !b || e <= b || (e - b) % 8 || (e - b) / 8 > MAX_OPTION_RESTRICTIONS)
            return false;
        for (uintptr_t at = b; at < e; at += 8)
            if (rd<uintptr_t>(at) == restriction)
                return true;
        return false;
    }

    static bool group_applied(uintptr_t group)
    {
        int32_t target = rd<int32_t>(group + GROUP_TARGET), count = rd<int32_t>(group + GROUP_COUNT);
        return group && target > 0 && count >= target;
    }

    static void mark_lifted(uintptr_t restriction)
    {
        runtime::option_condition::lifted.mark(rd<uintptr_t>(restriction + RESTRICTION_OPTION));
    }

    static int put_back(size_t i, uintptr_t reg)
    {
        int n = 0;
        uintptr_t group = restriction_group(RESTRICTIONS[i].hash);
        bool applied = group_applied(group);
        for (uintptr_t r : lifted[i])
            if (applied && !registered(r)) {
                mark_lifted(r);
                deps.call(reg, r, 0, 0);
                n++;
            }
        lifted[i].clear();
        lifted_bits &= ~RESTRICTIONS[i].bit;
        note(std::string("[pitlane] ") + RESTRICTIONS[i].name + " put back: " + std::to_string(n) + " restriction(s)" +
             (applied ? "" : " (the mode no longer applies it)"));
        return n;
    }

    static int lift(uint32_t bits, bool on)
    {
        bits &= ALL_RESTRICTIONS;
        if (!bits)
            return SWOFTY_ASSET_INVALID;
        uintptr_t detach = resolve(DETACH), reg = resolve(REGISTER);
        if (!resolve(OPTIONS_STORE) || !detach || !reg) {
            note("[pitlane] restriction_lift unavailable: the game's option restriction calls do not resolve on this build");
            return SWOFTY_ASSET_UNAVAILABLE;
        }
        int carried = 0;
        for (size_t i = 0; i < std::size(RESTRICTIONS); i++) {
            if (!(bits & RESTRICTIONS[i].bit))
                continue;
            if (!on) {
                if (lifted_bits & RESTRICTIONS[i].bit)
                    put_back(i, reg);
                continue;
            }
            uintptr_t group = restriction_group(RESTRICTIONS[i].hash);
            if (!group || !group_applied(group))
                continue;
            carried++;
            int n = 0;
            each_restriction(group, [&](uintptr_t r) {
                if (!registered(r))
                    return;
                mark_lifted(r);
                deps.call(detach, r, 0, 0);
                if (std::find(lifted[i].begin(), lifted[i].end(), r) == lifted[i].end())
                    lifted[i].push_back(r);
                n++;
            });
            lifted_bits |= RESTRICTIONS[i].bit;
            note(std::string("[pitlane] ") + RESTRICTIONS[i].name + " lifted: " + std::to_string(n) + " restriction(s)" +
                 (n ? "" : " (already lifted)"));
        }
        if (on) {
            lift_session = system(System::red_flag);
            if (!carried)
                note("[pitlane] restriction_lift: the running mode applies none of the requested restrictions");
        }
        return on && !carried ? int(SWOFTY_ASSET_LATE) : int(SWOFTY_ASSET_OK);
    }

    static void put_back_all(const char *why)
    {
        uintptr_t reg = resolve(REGISTER);
        if (!lifted_bits)
            return;
        note(std::string("[pitlane] ") + why + "; putting the lifted restrictions back");
        for (size_t i = 0; i < std::size(RESTRICTIONS); i++)
            if (lifted_bits & RESTRICTIONS[i].bit) {
                if (reg)
                    put_back(i, reg);
                else
                    lifted[i].clear();
            }
        lifted_bits = 0;
        lift_session = 0;
    }

    static void watch_lift()
    {
        if (!lifted_bits)
            return;
        uintptr_t rfs = system(System::red_flag);
        if (!lift_session)
            lift_session = rfs;
        else if (rfs != lift_session)
            put_back_all("the session the restrictions were lifted in ended");
    }

    static std::optional<std::pair<float, const char *>> pit_exit_spot(uintptr_t sys)
    {
        uintptr_t c = rd<uintptr_t>(rd<uintptr_t>(rd<uintptr_t>(sys + RS_MARKUP) + MARKUP_TRACK) + MARKUP_CONTAINER);
        uintptr_t lists = rd<uintptr_t>(c + CONTAINER_LISTS), lists_end = rd<uintptr_t>(c + CONTAINER_LISTS_END);
        if (!c || !lists || lists_end <= lists)
            return std::nullopt;
        for (const MarkupType &m : PIT_EXIT_ZONES) {
            uintptr_t list = lists + m.type * MARKUP_LIST_STRIDE;
            if (list + MARKUP_LIST_STRIDE > lists_end)
                continue;
            uintptr_t b = rd<uintptr_t>(list + MARKUP_LIST_BEGIN), e = rd<uintptr_t>(list + MARKUP_LIST_END);
            if (!b || e <= b || (e - b) % 8 || (e - b) / 8 > MAX_MARKUP_ITEMS)
                continue;
            for (uintptr_t at = b; at < e; at += 8) {
                uintptr_t item = rd<uintptr_t>(at);
                float start = rd<float>(item + ITEM_START, -1.0f), end = rd<float>(item + ITEM_END, -1.0f);
                if (item && start >= 0.0f && start <= 1.0f && end >= 0.0f && end <= 1.0f)
                    return std::make_pair(end >= 1.0f ? 0.0f : end, m.name);
            }
        }
        return std::nullopt;
    }

    // Game_RollingStartSystem_PlaceVehicle, before the game reads the record: the armed car's start moves to the pit
    // exit, keeping the length of the game's own rolling start.
    static void placing(uintptr_t sys, uint32_t car, bool place)
    {
        std::lock_guard<std::recursive_mutex> g(lock);
        if (place_car == SWOFTY_LIVE_NO_CAR || car != place_car)
            return;
        place_car = SWOFTY_LIVE_NO_CAR;
        place_frames = 0;
        if (!place) {
            note("[pitlane] vehicle " + std::to_string(car) + " starts without a placement; the pit exit start is dropped");
            return;
        }
        uintptr_t rec = sys + RS_RECORDS + car * RS_RECORD_STRIDE;
        float start = rd<float>(rec + RS_START, -1.0f), end = rd<float>(rec + RS_END, -1.0f);
        auto spot = pit_exit_spot(sys);
        if (!spot) {
            note("[pitlane] vehicle " + std::to_string(car) +
                 ": the track has no pit exit zone that reads; it starts at the game's flying lap spot");
            return;
        }
        float roll = end - start;
        if (roll < 0.0f)
            roll += 1.0f;
        if (!(roll > 0.0f && roll <= MAX_ROLL))
            roll = DEFAULT_ROLL;
        float to = spot->first + roll;
        if (to >= 1.0f)
            to -= 1.0f;
        if (!wr<float>(rec + RS_START, spot->first) || !wr<float>(rec + RS_END, to)) {
            note("[pitlane] vehicle " + std::to_string(car) + ": the rolling start record does not write");
            return;
        }
        char line[200];
        std::snprintf(line, sizeof line,
                      "[pitlane] vehicle %u starts past the pit exit at lap fraction %.4f (%s; the flying lap start was %.4f)",
                      car, spot->first, spot->second, start);
        note(line);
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
        if (!exit_held || !player_pit(vehicle, pit))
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
        case Op::send_charged:
            return send_charged(r.a);
        case Op::lift:
            return lift(r.a, r.b != 0);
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
        place_car = SWOFTY_LIVE_NO_CAR;
        place_frames = 0;
        cockpit_car = SWOFTY_LIVE_NO_CAR;
        cockpit_session = 0;
        player_said.clear();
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
        watch_lift();
        if (place_frames > 0 && --place_frames == 0 && place_car != SWOFTY_LIVE_NO_CAR) {
            note("[pitlane] the pit exit start for vehicle " + std::to_string(place_car) + " expired before the game placed it");
            place_car = SWOFTY_LIVE_NO_CAR;
        }
        std::vector<Request> todo;
        todo.swap(queued);
        for (const Request &r : todo) {
            int res = run(r);
            if (res != SWOFTY_ASSET_OK)
                note("[sessions] queued session operation " + std::to_string(int(r.op)) + " not applied (result " +
                     std::to_string(res) + ")");
        }
    }

    // A press with a place runs as the flying lap leave; empty when it may. The car must be the player's and, where its
    // pit state reads, in its garage; a press from the garage cockpit whose pit state does not read is in the garage.
    static std::string place_refusal(const GarageLeave &e, int32_t &type, Me &m, uint32_t pressed, uint8_t &pit,
                                     std::string &pit_why)
    {
        if (e.action == Leave::go_to_track || e.action == Leave::pause_menu)
            return "the command does not leave the garage";
        std::string why = own_trip_refusal(e.car, type, m, pressed);
        if (!why.empty())
            return why;
        pit = pit_state(e.car, &pit_why);
        if (pit != PIT_UNKNOWN && !in_garage(pit))
            return "vehicle " + std::to_string(e.car) + " is not in its garage (pit status " + std::to_string(pit) + ")";
        if (e.place == Place::pit_exit && !(deps.place_site && deps.place_site()))
            return "the rolling start wrap is off, so there is no pit exit start";
        return {};
    }

    // A garage cockpit command: true lets the game run it, as the command run (the pressed one, or the flying lap leave
    // for a press a handler placed). pressed is the cockpit's car, SWOFTY_LIVE_NO_CAR when it does not read. A leave
    // command fires session.garage.leave; refused, the message (if any) goes to the game's popup and the handler
    // returns before the game acts on the press.
    static bool leave(uint32_t hash, uint32_t &run, uint32_t pressed = SWOFTY_LIVE_NO_CAR)
    {
        run = hash;
        if (pressed <= MAX_VEHICLE)
            remember_cockpit(pressed);
        std::optional<Leave> action = leave_action(hash);
        if (!action)
            return true;
        GarageLeave e{};
        e.size = sizeof e;
        e.payload_version = GarageLeave::version;
        Me m;
        e.car = me(m, pressed) ? m.vehicle : SWOFTY_LIVE_NO_CAR;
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
        if (!e.refuse && !replaced) {
            place(e, run, pressed);
            return true;
        }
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

    static bool leave(uint32_t hash)
    {
        uint32_t run = hash;
        return leave(hash, run);
    }

    static void place(const GarageLeave &e, uint32_t &run, uint32_t pressed)
    {
        if (e.place == Place::as_pressed)
            return;
        const char *where = e.place == Place::pit_exit     ? "the pit exit"
                            : e.place == Place::flying_lap ? "the flying lap start"
                                                           : nullptr;
        int32_t type = -1;
        Me m;
        uint8_t pit = PIT_UNKNOWN;
        std::string pit_why;
        std::string why = where ? place_refusal(e, type, m, pressed, pit, pit_why) : "the place is not known";
        if (!why.empty()) {
            note(std::string("[pitlane] garage leave (") + swofty::pitlane::name(e.action) + ") runs as pressed, not from " +
                 (where ? where : "an unknown place") + ": " + why + " (session type " + std::to_string(type) + ")");
            return;
        }
        if (e.action == Leave::drive_out)
            run = CMD_FADE_LEAVE;
        {
            std::lock_guard<std::recursive_mutex> g(lock);
            place_car = e.place == Place::pit_exit ? e.car : SWOFTY_LIVE_NO_CAR;
            place_frames = e.place == Place::pit_exit ? PLACE_FRAMES : 0;
        }
        note(std::string("[pitlane] garage leave (") + swofty::pitlane::name(e.action) + ") of vehicle " + std::to_string(e.car) +
             " starts from " + where + " through the game's flying lap leave (vehicle from " + m.from + "; " +
             (pit == PIT_UNKNOWN ? "pit status unknown: " + pit_why : "pit status " + std::to_string(pit)) +
             (m.live.empty() ? "" : "; " + m.live) + ")");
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
    static int op_return(uint32_t car) { return car > MAX_VEHICLE ? SWOFTY_ASSET_INVALID : request(Op::send_charged, car); }
    static int op_lift(uint32_t bits, int lifted)
    {
        return bits & ALL_RESTRICTIONS ? request(Op::lift, bits, lifted ? 1u : 0u) : SWOFTY_ASSET_INVALID;
    }
    static int op_lifted()
    {
        std::lock_guard<std::recursive_mutex> g(lock);
        return int(lifted_bits);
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
int op_garage_return(uint32_t car);
int op_restriction_lift(uint32_t restrictions, int lifted);
int op_restrictions_lifted();
bool garage_command(uint32_t hash, uint32_t &run, uint32_t car);
void rolling_start_place(uintptr_t sys, uint32_t car, bool place);
bool hud_message_refused(const char *id);
bool hud_message_watched(const char *id);

}
