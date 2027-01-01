#include "core/career/my_team/my_team.hpp"

#include "core/career/career_entity.hpp"
#include "core/career/career_ui.hpp"
#include "core/career/content_state.hpp"
#include "core/career/my_team/adopt_logic.hpp"
#include "core/career/my_team/create_report_logic.hpp"
#include "core/career/my_team/season_move_logic.hpp"
#include "core/career/my_team/team_info_logic.hpp"
#include "core/career/ops/entrants.hpp"
#include "core/career/ops/tables.hpp"
#include "core/career/wizard_state.hpp"
#include "core/guards/career/myteam_vehicle_heal_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/hooks/core_events.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/json.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/game/live.hpp>
#include <swofty/game/teams.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <algorithm>
#include <atomic>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <optional>
#include <random>
#include <string>
#include <vector>

// My Team adoption: a real grid team becomes the team of the My Team career created in this wizard run
// (re/db/functions.tsv Career_MyTeamSetup_CreateTeamAndVehicle, Ent_EntrantsSystem_AddTeam;
// docs/std/systems/my-team.md).
//
// Career_MyTeamSetup_CreateTeamAndVehicle(setup, data) is the one place a new My Team career gets its team: with a
// team icon picked (ComTeamIcons at setup +0x480, its 0x30-byte entries {u32 key, allocator, u32 drivers vector} at
// +0x298..+0x2a0 and the pick at +0x2b0) it takes that icon's existing team as setup +0x2e4; with none it adds a created
// team through Ent_EntrantsSystem_AddTeam. Either way the key then goes into the owner map, the owner record, the team
// attribute set, the human entrant row BuildEntrants inserts and the sponsor, which is everything the running career
// keys the player's team on. The wrap runs the game's own function with the adopted team in place of the icon or the
// created team:
// - a career with a ComTeamIcons component (my_team_career_25): for the call the icon list is a copy of the stock
//   entries plus one entry for the adopted team, with an empty driver list, and the pick is that entry. The stock icon
//   teams stay unpicked, so BuildEntrants removes them as it does for Create a Team. The list and the pick are put back
//   when the call returns, so nothing of it outlives the call.
// - a career without one (my_team_career_26 has none in the game data): Ent_EntrantsSystem_AddTeam adds the created team
//   as the game asked (the created car, its livery and the sponsor decals key on it during the call) and hands the
//   caller the adopted team's key, so the career's team is the adopted one and the created team is left unused.
// After the call the adopted team's rows are made the team's real line-up: the player's row and the kept teammate get
// the team's own car, livery and badge (from a real driver's row, which BuildEntrants built from the entrant list), and
// every other row on the team (the real driver who leaves, a market teammate the game added) is released as the game
// releases a driver (Career_Set_EntrantData_Thunk with no team, career/ops/entrants.cpp).
//
// The player's driver: the player races as the adopted team's race driver who is not the picked teammate (seat 0
// when none was picked), so the team keeps its real line-up and no market driver is brought in. An adopter that asks
// for a driver (adopt's "driver": a historic season's line-up the stock grid team does not hold) has the player race as
// him; with a teamless teammate asked for too, line_up recruits the teammate and releases the stock drivers. CreateTeamAndVehicle
// builds the player's record from the driver at [setup +0x298] +0x260, which the race gear tile copies from the setup
// record's +0xe0 (Game_MyTeamSetup_FlowMain case 4); AdvanceFadeOut fills an empty +0xe0 from the driver market just
// before the call. The wrap sets both to the team's driver before the call.
//
// The player's car: the call makes the created car from the stock My Team car whose engine byte (+0xce9) is the setup
// record's +0xfe, which the corporate tile's engine pick sets. Left at 0xff no stock car matches, no car is made, and
// the call skips the player's record, BuildEntrants and the sponsor (y4, y5: no player row). For the call the wrap sets
// +0xfe to the adopted team's own engine, read from its car as Career_MyTeamSetup_CommitTeamIdentity does
// (Ui_Unk_141220930), and puts it back after. The player still ends up in the team's own car (line_up).
//
// The player's livery: the human row's sponsor decals (0x14144b3c0) read the row's vehicle customisation and fault on
// one that resolves to nothing. 2025 real-team rows carry the database's first vehicle customisation (key 0,
// test_customisation) and the player's row takes it from the seat; 2026 real-team rows carry none (y6 crash at Team
// HQ, the y25b site). The player's row is given key 0 when the seat has none, as in 2025.
//
// The teammate: on an adopted (database) team BuildEntrants releases the driver of the team's last race seat whose
// driver is not the setup record's +0xf0 (the second driver the corporate tile picks) and gives that seat to the
// player's driver (140c2a870.c 296-760). For the call the wrap sets +0xf0 to the picked teammate (or the seat 1 driver),
// so the seat the player takes is his own driver's, and puts it back after.
//
// The engine deal: the bank charges the power unit deal of the engine in +0xfe, as for a stock start with that engine
// pick (Mercedes $4.2m in 2026 for both).
//
// The title sponsor: the call ends in Game_CareerSetup_AttachSponsorToEntrant(setup, record +0xfc, team), which signs
// the corporate tile's sponsor pick: the signing bonus, the weekly payment and the seasonal goal. Left at -1 it signs
// none. For the call the wrap sets +0xfc to the sponsor the stock Corporate screen offers first: its cards
// (Career_MyTeamCorporateSetupVM_BuildCards through Career_Sponsors_GatherAvailableForTeam) are the sponsors
// component's offers ([setup +0x428] +0x520..+0x528) whose +0x110 is 0, sorted by the signing bonus (+0xd4, scaled by
// the offer's modifier 7, Career_SponsorGoal_GetScaledRewardD4), highest first. The
// wrap signs it only when the component's definitions (+0x500..+0x508), where the call looks it up, hold its id, and
// puts +0xfc back after.
//
// The sponsor's livery pass: activating the title sponsor ends in Career_Sponsors_GetDecalsWithLocked, which calls
// Career_MyTeam_ApplyLiveryDriverCustomisations(team): for the human row it reads the row's vehicle customisation and
// rewrites the team's driver customisations (suits, helmets) from it. A 2026 real-team row has no customisation, so it
// faults reading 0xe0 (y8, Steam 0x14144b3c0+0x4b8); a 2025 one would repaint the real drivers' kit from the shared
// first customisation. The wrap skips it for any team while an adopted career is created (in 2026 the pass gets the
// game's created team, not the adopted one) and for the adopted team in a loaded adopted career, so the real drivers
// keep their own kit. Without that binding an adopted team signs no sponsor.
//
// The drivers' signing bonuses: after the call, Career_DriverContractsMyTeam_AppendMovesAndPostQuotes quotes a contract
// for each race seat of the player's team (rows +0x81 set, +0x80 below 2) and posts its signing bonus to the team's bank
// as a funds-checked type 16 transaction, as it does for a stock start's market teammate ($180k, y7-58). For an adopted
// team those are its own drivers, already under contract (y10: $7.6m for Piastri and Norris with the sponsor's $8.07m in
// the bank; y7, with no sponsor, failed the funds check and paid none). From the call until Team HQ first opens, the wrap
// on Career_Bank_ApplyTransactionToBalance drops type 16 transactions on the adopted team's bank accounts, so neither the
// balance nor the ledger the Finances screen lists carries them. Signings after that (the Driver Market, renewals) and
// the weekly salaries are charged as usual. Without that binding the adopted team pays them.
//
// The title sponsor approaches: the department events' day pass (Career_DeptEvents_DayTick) gives a player team one
// "Title Sponsor Signing Opportunity" for each threshold of the renown -> sponsor tier map (events +0x370, entries {f32
// renown, f32 tier} at +0x388 up to the metadata bytes at +0x390) that its renown has reached and its team state's
// passed list (+0xa78..+0xa80, f32) lacks: a random title sponsor of that tier (+0xd8 0, +0x110 the tier) the team has
// no record of, scheduled for the next day, and the threshold goes on the list. An adopted team starts with its real
// renown and an empty list, so it had one every five days through February and March (y11, y12). From the create call,
// and from the load of an adopted career whose bank ledger holds no weekly entry yet (corporate income, sponsor
// payment, running costs, salaries: types 2, 4, 11, 17), the wrap catches the team up on the first day pass that can
// read it, before the pass runs: while its list is empty it discovers that random sponsor of each reached threshold
// with Career_Sponsors_Discover, the end state of the event's MyTeamSponsorUnlockReward, and appends the threshold with
// the list's allocator (+0xa70), so the pass finds them passed and schedules nothing. A pass that comes before the
// sponsors hold the team gets the reached thresholds on the list for that pass only. Thresholds the team reaches later
// raise their events as usual. Without those bindings the events come as before.
//
// The economy log, for any My Team career this wrap sees created and any My Team career that loads: the starting cash
// inputs the bank reads in the call (Career_Unk_140c63160: the setup cash row [[setup +0x430] +0x2f0] +0x4b0 in the rows
// at +0x498, else the background values at +0x4c0, posted as type 26), the team's bank ledger (type:amount per account,
// CareerBankComponent +0x298) and each team's RP wallet (Career_Get_RpWallet), so an adopted start can be compared
// with a stock one.
//
// Isolation: adopt() binds the adoption to the running wizard and the wizard choice it holds (the Existing Team pick);
// the build applies it only while that wizard still holds that option, so a new content tile press, Back past the team
// icons step or another pick on that step drops it.
//
// Season-end moves: when a season ends the game's pending driver moves pass (DriverContractsMyTeamComponent) maps the
// teams that hold a race seat (a team set, no position or one of 0 and 1) and puts each pending move's driver on its new
// team, aborting with "key not found" when the new team is not on that map. A My Team career races at most 11 teams, so
// a team that has only reserves (positions 2 and 3) can still take a move from the game's own driver market. The wrap on
// Career_Assign_EntrantTeamSlot looks the move's team up in the pass's own seat map (the context's first field) and
// leaves the driver where he is when the team is not on it, and logs it. Only when that map doesn't read does it decide
// from the entrant rows. The pass then looks each reserve team up in the same map, so at the pass's start the reserves of
// a team that is not on it are dropped from the game's reserve list and logged. The pass copies the entrants before the
// moves and, after them, looks each copied entrant's team up in the map of teams that hold an entrant by then, with the same
// "key not found" abort: a team of only reserves that the moves never seat would end it empty. The wrap on
// Career_Process_PendingDriverMoves therefore releases the entrants of such teams before the pass copies them (the release
// the game gives every entrant a moment later), and the pass seats them as reserves elsewhere. SWOFTY_MYTEAM_SEASON_MOVE=0
// turns it off.
//
// Every My Team creation is followed by one "[myteam] create" line with what decides whether the game adds the player
// (create_report_logic.hpp): the picked engine, the stock cars, the player's driver and the entrant rows. When no human row
// exists afterwards an ERROR line says the career is probably broken. Reads only, every one guarded; SWOFTY_MYTEAM_CREATE_REPORT=0
// turns both lines off.
//
// SWOFTY_MYTEAM_ADOPT=0 turns the adoption off. SWOFTY_TEST_MYTEAM_ADOPT=<team>[,<teammate>] adopts that team (database labels or
// stat ids) for a career created with no adoption pending (tests).

namespace career::my_team {

namespace {

namespace live = career::ops::live;
namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace al = adopt_logic;
namespace cr = create_report;
namespace sm = season_move_logic;
namespace wz = career::wizard;

constexpr const char *MIXIN = "swofty_core.dll (my team adopt)";
constexpr const char *CREATE = "Career_MyTeamSetup_CreateTeamAndVehicle";
constexpr const char *ADD_TEAM = "Ent_EntrantsSystem_AddTeam";
constexpr const char *DRIVER_KIT = "Career_MyTeam_ApplyLiveryDriverCustomisations";
constexpr const char *APPLY_TXN = "Career_Bank_ApplyTransactionToBalance";
constexpr uintptr_t SETUP_ENTITY = 0x278, SETUP_ICONS = 0x480, SETUP_VEHICLE = 0x2e8, SETUP_CUSTOMISATION = 0x298;
constexpr uintptr_t PLAYER_DRIVER = 0x260, RECORD_DRIVER = 0xe0, RECORD_TEAMMATE = 0xf0, RECORD_ENGINE = 0xfe;
constexpr uintptr_t SETUP_ENTRANTS = 0x290, SETUP_TEAM = 0x2e4;
constexpr uintptr_t SETUP_STOCK_CARS = 0x2f8, SETUP_SPONSORS = 0x428, RECORD_SPONSOR = 0xfc;
constexpr uintptr_t SPONSOR_DEFS = 0x500, SPONSOR_OFFERS = 0x520, DEF_NAME = 0x10, DEF_ID = 0x28, DEF_BONUS = 0xd4,
                    DEF_MODIFIERS = 0x130, DEF_LOCKED = 0x110;
constexpr uint8_t MODIFIER_SIGNING = 7;
constexpr const char *BANK = "CareerBankComponent", *RP = "ResourcePointsComponent", *RP_WALLET = "Career_Get_RpWallet";
constexpr uintptr_t BANK_TEAMS = 0x298, BANK_TEAM_KEY = 0x28, BANK_ACCOUNTS = 0x10, ACCOUNT_BALANCE = 0x10;
constexpr uintptr_t ACCOUNT_LEDGER = 0x40, LEDGER_AMOUNT = 4, RP_WALLETS = 0x4a8, RP_MODE = 0x4b0;
constexpr size_t BANK_TEAM = 0x30, BANK_ACCOUNT = 0x1b0, LEDGER_ENTRY = 0x14, MAX_BANK_TEAMS = 64, MAX_ACCOUNTS = 8;
constexpr size_t MAX_LEDGER = 64;
constexpr uintptr_t SETUP_BANK = 0x430, BANK_SETUP = 0x2f0, CASH_ROWS = 0x498, CASH_PICK = 0x4b0, CASH_VALUES = 0x4c0;
constexpr uintptr_t RECORD_BACKGROUND = 0x240;
constexpr size_t CASH_ROW = 0xa8, CASH_VALUE = 8, MAX_CASH = 32, BACKGROUND_STEPS = 4;
constexpr int16_t NO_SPONSOR = -1;
constexpr size_t MAX_SPONSORS = 256, MAX_MODIFIERS = 64;
constexpr uint32_t REAL_TEAM_LIVERY = 0x00000000u;
constexpr uint8_t NO_ENGINE = 0xff;
constexpr uintptr_t PLAYER_DRIVER_FALLBACK = 0x1b0, CUSTOMISATION_DRIVERS = 0x280;
constexpr uintptr_t DRIVER_TABLES = 0x268, DRIVER_TABLE_STRIDE = 0x10, DRIVER_SLOTS = 8, DRIVER_SLOT = 0x10, DRIVER_RECORD = 8;
constexpr uint32_t DRIVER_KINDS = 3;
constexpr size_t MAX_DRIVERS = 0x4000;
constexpr const char *ASSIGN_SLOT = "Career_Assign_EntrantTeamSlot";
constexpr const char *PROCESS_MOVES = "Career_Process_PendingDriverMoves";
constexpr uintptr_t MOVES_CONTEXT_COMPONENT = 8, COMPONENT_ENTITY = 0x278, ENTRANT_DRIVER = 0x50, ENTITY_ENTRANTS = 0x2e0,
                    ENTITY_ENTRANTS_END = 0x2e8;
constexpr size_t ENTRANT_SIZE = 0x88, MAX_ENTRANTS = 1024;
constexpr size_t MAX_STOCK_CARS = 64;
constexpr uintptr_t ICON_BEGIN = 0x298, ICON_END = 0x2a0, ICON_CAP = 0x2a8, ICON_PICKED = 0x2b0;
constexpr size_t ICON_ENTRY = 0x30, MAX_ICONS = 16;
constexpr const char *DAY_TICK = "Career_DeptEvents_DayTick", *TEAM_STATE = "Career_DeptEvent_LookupOrAllocate",
                     *RENOWN_DATA = "Career_Get_TeamRenownData", *DISCOVER = "Career_Sponsors_Discover";
constexpr uintptr_t EVENTS_TIME = 0x318, EVENTS_SPONSORS = 0x320, EVENTS_RENOWN = 0x350, EVENTS_TIERS = 0x388,
                    EVENTS_TIER_META = 0x390, TIME_MINUTES = 0x2b0, RENOWN_POINTS = 4;
constexpr uintptr_t STATE_ALLOC = 0xa70, STATE_PASSED = 0xa78, STATE_PASSED_END = 0xa80, STATE_PASSED_CAP = 0xa88;
constexpr uintptr_t SPONSOR_TEAMS = 0x298, SPONSOR_TEAM_KEY = 8, SPONSOR_RECORDS = 0x18, RECORD_SPONSOR_ID = 0x28,
                    DEF_SLOT = 0xd8, DEF_TIER = 0x110;
constexpr uintptr_t CTRL_WEAK = 0xc, CTRL_FREE = 8, ALLOC_GET = 0x18, ALLOC_FREE = 0x38;
constexpr size_t SPONSOR_TEAM = 0x88, SPONSOR_RECORD = 0x160, MAX_SPONSOR_TEAMS = 64, MAX_RECORDS = 512;
constexpr size_t TIER_ENTRY = 8, MAX_TIERS = 256, MAX_PASSED = 256;
constexpr uint32_t MINUTES_PER_DAY = 0x5a0;

using Create = void(void *setup, void *data);
using AddTeam = void *(void *entrants, void *record, uint32_t *result);
using DriverKit = void(void *self, uint32_t team);
using ApplyTxn = void(void *account, void *txn);
using DayTick = void(void *events, char flag);
using TeamState = void *(void *events, uint8_t *key, char create);
using RenownData = void *(void *rf, void *out, uint32_t team);
using Discover = void(void *sponsors, int16_t id, uint32_t team);
using AllocGet = void *(void *alloc, size_t bytes, size_t align);
using AllocFree = void(void *alloc, void *block);
using CtrlFree = void(void *ctrl);
using AssignSlot = void(void *ctx, void *entrant, uint32_t team);
using ProcessMoves = void(void *component);

Create *orig_create = nullptr;
AddTeam *orig_add_team = nullptr;
DriverKit *orig_driver_kit = nullptr;
ApplyTxn *orig_apply_txn = nullptr;
DayTick *orig_day_tick = nullptr;
AssignSlot *orig_assign_slot = nullptr;
ProcessMoves *orig_process_moves = nullptr;
std::atomic<bool> move_armed{false};
std::atomic<uintptr_t> waive_from{0}, waive_to{0};
std::atomic<uint32_t> waive_team{0}, waived_count{0};
std::atomic<int64_t> waived_sum{0};
std::atomic<uint32_t> catch_up_team{0}, catch_up_tries{0};
std::atomic<uint32_t> building{0};
std::atomic<bool> armed{false};
std::atomic<bool> kit_latched{false};
std::atomic<uint32_t> kit_team{0};
std::atomic<uint32_t> substitute{0};
uint32_t substitute_entry[4] = {};

using al::Adoption;

std::mutex lock;
Adoption state, dropped;

std::string wizard_group()
{
    std::lock_guard<std::mutex> g(career::wizard::lock);
    return career::wizard::last_tile;
}

int resolve(const std::string &ref, bool team)
{
    if (ref.empty())
        return -1;
    char *end = nullptr;
    long n = strtol(ref.c_str(), &end, 10);
    if (end && !*end && n >= 0 && n < 0x3fff)
        return int(n);
    std::string game = ref.find('/') == std::string::npos ? "game/" + ref : ref;
    return team ? live::resolve_team(game) : live::resolve_driver(game);
}

std::string label(uint32_t stat, bool team)
{
    live::labels();
    std::string l = team ? live::team_label(stat) : live::driver_label(stat);
    return l.empty() ? std::to_string(stat) : l;
}

void test_adoption()
{
    char v[96] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_TEST_MYTEAM_ADOPT", v, sizeof v);
    if (!n || n >= sizeof v)
        return;
    {
        std::lock_guard<std::mutex> g(lock);
        if (state.pending)
            return;
    }
    std::string s(v), team = s, mate, group = wizard_group();
    if (size_t c = s.find(','); c != std::string::npos)
        team = s.substr(0, c), mate = s.substr(c + 1);
    bool gridded = false;
    json::Value grid;
    std::vector<char> buf(32768);
    size_t len = 0;
    if (!group.empty() && grid_teams(group.c_str(), buf.data(), buf.size(), &len) == SWOFTY_ASSET_OK &&
        json::parse(std::string(buf.data(), len), grid) && grid.type == json::Value::Arr) {
        std::vector<std::string> teams;
        for (auto &t : grid.a)
            teams.push_back(t["label"].str());
        std::string want = al::closest(teams, team);
        std::vector<std::string> drivers;
        for (auto &t : grid.a)
            if (t["label"].str() == want)
                for (auto &d : t["drivers"].a)
                    drivers.push_back(d["label"].str());
        std::string mate_label = mate.empty() ? std::string() : al::closest(drivers, mate);
        swofty::log("[myteam] adopt: test grid of %s: %s", group.c_str(),
                    std::string(buf.data(), std::min<size_t>(len, 900)).c_str());
        if (!want.empty())
            team = want, gridded = true;
        if (!mate_label.empty())
            mate = mate_label;
    }
    if (size_t y = group.find_last_of('_'); !gridded && y != std::string::npos && group.size() - y == 5 &&
                                            team.find('_') == std::string::npos &&
                                            resolve(team + "_" + group.substr(y + 3), true) >= 0)
        team += "_" + group.substr(y + 3);
    int t = resolve(team, true), m = mate.empty() ? -1 : resolve(mate, false);
    std::lock_guard<std::mutex> g(lock);
    if (state.pending || t < 0)
        return;
    state = {};
    state.pending = true;
    state.team = uint32_t(t);
    state.teammate = m < 0 ? al::NONE : uint32_t(m);
    state.group = group;
    state.test = true;
    swofty::log("[myteam] adopt: test adoption %s (team %d), teammate %s", team.c_str(), t, mate.empty() ? "-" : mate.c_str());
}

bool icon_swap(uintptr_t icons, uint32_t key, std::vector<uint8_t> &list, uintptr_t (&saved)[3], uint32_t &picked)
{
    uintptr_t b = 0, e = 0, c = 0;
    if (!mem::read(icons + ICON_BEGIN, b) || !mem::read(icons + ICON_END, e) || !mem::read(icons + ICON_CAP, c) ||
        !mem::read(icons + ICON_PICKED, picked) || e < b || (e - b) % ICON_ENTRY || (e - b) / ICON_ENTRY >= MAX_ICONS ||
        (b && !mem::readable(b, e - b)))
        return false;
    size_t n = (e - b) / ICON_ENTRY;
    list.assign((n + 1) * ICON_ENTRY, 0);
    if (n)
        std::memcpy(list.data(), reinterpret_cast<const void *>(b), n * ICON_ENTRY);
    uint8_t *mine = list.data() + n * ICON_ENTRY;
    std::memcpy(mine, &key, sizeof key);
    if (n)
        std::memcpy(mine + 8, list.data() + 8, sizeof(uintptr_t));
    saved[0] = b, saved[1] = e, saved[2] = c;
    uintptr_t nb = reinterpret_cast<uintptr_t>(list.data()), ne = nb + list.size();
    std::memcpy(reinterpret_cast<void *>(icons + ICON_BEGIN), &nb, sizeof nb);
    std::memcpy(reinterpret_cast<void *>(icons + ICON_END), &ne, sizeof ne);
    std::memcpy(reinterpret_cast<void *>(icons + ICON_CAP), &ne, sizeof ne);
    std::memcpy(reinterpret_cast<void *>(icons + ICON_PICKED), &key, sizeof key);
    return true;
}

void icon_restore(uintptr_t icons, const uintptr_t (&saved)[3], uint32_t picked)
{
    std::memcpy(reinterpret_cast<void *>(icons + ICON_BEGIN), &saved[0], sizeof saved[0]);
    std::memcpy(reinterpret_cast<void *>(icons + ICON_END), &saved[1], sizeof saved[1]);
    std::memcpy(reinterpret_cast<void *>(icons + ICON_CAP), &saved[2], sizeof saved[2]);
    std::memcpy(reinterpret_cast<void *>(icons + ICON_PICKED), &picked, sizeof picked);
}

void log_rows(const char *when, const std::vector<live::Row> &rows, uint32_t team)
{
    std::string out;
    for (auto &r : rows)
        if (al::same_team(r.rec.team_stat_id, team)) {
            char b[160];
            snprintf(b, sizeof b, " [%s%s veh %08x liv %08x badge %08x pos %04x #%u]", live::human(r.rec) ? "player " : "",
                     label(live::stat_of(live::driver_of(r.rec)), false).c_str(), r.rec.vehicle_ref, r.rec.vehicle_customisation,
                     r.rec.badge_stat_id, r.rec.team_position, unsigned(r.rec.car_number));
            out += b;
        }
    swofty::log("[myteam] adopt: %s, %s rows:%s", when, label(live::stat_of(team), true).c_str(),
                out.empty() ? " none" : out.c_str());
}

bool line_up(uintptr_t setup, uint32_t team, uint32_t teammate)
{
    uintptr_t e = 0;
    uint32_t kind1 = 0;
    std::vector<live::Row> rows;
    if (!mem::read(setup + SETUP_ENTITY, e) || !e || !mem::read(setup + SETUP_VEHICLE, kind1) || !live::entrant_rows(e, rows))
        return false;
    log_rows("built", rows, team);
    std::vector<al::Seat> seats;
    for (auto &r : rows)
        seats.push_back({r.rec.team_stat_id, live::driver_of(r.rec), r.rec.vehicle_ref, live::human(r.rec),
                         !live::has_car(r.rec) && live::position_of(r.rec) > 1});
    al::Plan plan = al::plan(seats, team, teammate, kind1);
    if (plan.player < 0 || plan.seat < 0) {
        swofty::log("[myteam] adopt: %s has no %s row after the build; the line-up is left as the game built it",
                    label(live::stat_of(team), true).c_str(), plan.player < 0 ? "player" : "real car");
        return false;
    }
    const live::Row seat = rows[size_t(plan.seat)];
    auto row_of = [&](uint32_t driver, bool human, live::Row &out) {
        std::vector<live::Row> now;
        if (!live::entrant_rows(e, now))
            return false;
        for (auto &r : now)
            if (live::human(r.rec) == human && al::same_driver(live::driver_of(r.rec), driver) &&
                (al::same_team(r.rec.team_stat_id, team) ||
                 (!human && plan.recruit >= 0 && (live::teamless(r.rec) || al::same_driver(driver, plan.keep)))))
                return out = r, true;
        return false;
    };
    if (plan.seated_elsewhere)
        swofty::log("[myteam] adopt: %s is seated on %s; he moves to the adopted team as the teammate and his old seat is "
                    "left for the season's line-up",
                    label(live::stat_of(plan.keep), false).c_str(),
                    label(live::stat_of(rows[size_t(plan.recruit)].rec.team_stat_id), true).c_str());
    else if (plan.recruit >= 0)
        swofty::log("[myteam] adopt: the game seated the player in %s's place; he is brought back as the teammate",
                    label(live::stat_of(plan.keep), false).c_str());
    else if (teammate != al::NONE && !al::same_driver(plan.keep, teammate))
        swofty::log("[myteam] adopt: %s is not on the grid to keep; %s stays as the teammate",
                    label(live::stat_of(teammate), false).c_str(), label(live::stat_of(plan.keep), false).c_str());
    bool ok = true;
    for (uint32_t d : plan.release) {
        live::Row r;
        if (row_of(d, false, r))
            ok &= live::write_row(e, r, live::released_data(r), 0, r.rec.car_number);
    }
    int player_pos = -1;
    for (auto [d, human] : {std::pair{plan.player_driver, true}, std::pair{plan.keep, false}}) {
        live::Row r;
        if (al::none(d) || !row_of(d, human, r))
            continue;
        int pos = !human && plan.seated_elsewhere ? -1 : live::position_of(r.rec);
        uint16_t field = al::other_seat(r.rec.team_position, pos, player_pos);
        if (human)
            player_pos = pos;
        live::EntrantWriteData data = live::seat_data(r, seat);
        if (human && al::none(data.vehicle_customisation))
            data.vehicle_customisation = REAL_TEAM_LIVERY;
        if (field == r.rec.team_position && r.rec.vehicle_ref == data.vehicle_ref &&
            r.rec.vehicle_customisation == data.vehicle_customisation)
            continue;
        ok &= live::write_row(e, r, data, field, r.rec.car_number);
    }
    std::vector<live::Row> after;
    if (live::entrant_rows(e, after))
        log_rows(ok ? "lined up" : "lined up with a failed write", after, team);
    return ok;
}

constexpr uintptr_t LAYER_LIST_SLOT = 0x270, LAYER_COUNT = 0x100, LAYER_MORE_COUNT = 0x4d0;
constexpr uint64_t MAX_LAYERS = 32;

struct Trim {
    uintptr_t list;
    uint64_t count;
};
constinit Trim trimmed{0, 0};

uintptr_t layer_list(uintptr_t comp)
{
    using Get = void *(void *component);
    uintptr_t vt = 0, fn = 0;
    if (!comp || !mem::read(comp, vt) || !mem::read(vt + LAYER_LIST_SLOT, fn) || !mem::in_image(fn))
        return 0;
    auto list = reinterpret_cast<uintptr_t>(reinterpret_cast<Get *>(fn)(reinterpret_cast<void *>(comp)));
    return mem::readable(list, LAYER_MORE_COUNT + 8) ? list : 0;
}

void trim_world(uintptr_t comp, const std::string &team)
{
    uintptr_t list = layer_list(comp);
    uint64_t n = 0, more = 0;
    if (!list || !mem::read(list + LAYER_COUNT, n) || !mem::read(list + LAYER_MORE_COUNT, more) || n > MAX_LAYERS) {
        swofty::log("[myteam] world: %s is adopted but its career setup's layer list is not readable; the My Team world stays",
                    team.c_str());
        return;
    }
    swofty::log("[myteam] world: %s is adopted; the career setup's team layers (component +0x%llx, %llu, %llu after) are "
                "dropped so its sessions load the stock world",
                team.c_str(), (unsigned long long)(list - comp), (unsigned long long)n, (unsigned long long)more);
    if (!n)
        return;
    std::lock_guard<std::mutex> g(lock);
    if (!trimmed.list)
        trimmed = {list, n};
    *reinterpret_cast<uint64_t *>(list + LAYER_COUNT) = 0;
}

struct Seats {
    uint32_t seat0 = al::NO_KEY;
    uint32_t seat1 = al::NO_KEY;
};

Seats race_seats(uintptr_t setup, uint32_t team)
{
    Seats out;
    uintptr_t e = 0;
    std::vector<live::Row> rows;
    if (!mem::read(setup + SETUP_ENTITY, e) || !e || !live::entrant_rows(e, rows))
        return out;
    for (auto &r : rows) {
        if (!al::same_team(r.rec.team_stat_id, team) || !live::has_car(r.rec) || live::human(r.rec))
            continue;
        int pos = live::position_of(r.rec);
        if (pos == 0 && al::none(out.seat0))
            out.seat0 = live::driver_of(r.rec);
        else if (pos == 1 && al::none(out.seat1))
            out.seat1 = live::driver_of(r.rec);
    }
    return out;
}

void set_player_driver(uintptr_t setup, uintptr_t data, uint32_t player)
{
    uintptr_t cs = 0;
    uint32_t was = al::NO_KEY;
    mem::read(data + RECORD_DRIVER, was);
    *reinterpret_cast<volatile uint32_t *>(data + RECORD_DRIVER) = player;
    if (mem::read(setup + SETUP_CUSTOMISATION, cs) && cs && mem::readable(cs + PLAYER_DRIVER, sizeof player))
        *reinterpret_cast<volatile uint32_t *>(cs + PLAYER_DRIVER) = player;
    swofty::log("[myteam] adopt: the player's driver is %s (the setup record had %s)",
                label(live::stat_of(player), false).c_str(), al::none(was) ? "none" : label(live::stat_of(was), false).c_str());
}

void copy_market_driver(uintptr_t setup, uintptr_t data)
{
    uintptr_t cs = 0;
    uint32_t want = 0;
    if (!mem::read(setup + SETUP_CUSTOMISATION, cs) || !cs || !mem::read(data + RECORD_DRIVER, want) || al::none(want) ||
        !mem::readable(cs + PLAYER_DRIVER, sizeof want))
        return;
    *reinterpret_cast<volatile uint32_t *>(cs + PLAYER_DRIVER) = want;
    swofty::log("[myteam] adopt: the team has no race driver for the player; the player's driver is the market's %s",
                label(live::stat_of(want), false).c_str());
}

struct Game {
    bool u64(uint64_t a, uint64_t &out) { return mem::read(static_cast<uintptr_t>(a), out); }
};

uint8_t engine_of(Game &game, uintptr_t entrants, uint32_t handle)
{
    namespace mh = runtime::myteam_heal;
    uint8_t engine = NO_ENGINE;
    uint64_t car = mh::vehicle(game, entrants, handle);
    if (!car || !mem::read(static_cast<uintptr_t>(car + mh::VEHICLE_ENGINE), engine))
        return NO_ENGINE;
    return engine;
}

uint8_t team_engine(uintptr_t setup, uint32_t team)
{
    uintptr_t e = 0, entrants = 0, begin = 0, end = 0;
    std::vector<live::Row> rows;
    if (!mem::read(setup + SETUP_ENTITY, e) || !mem::read(setup + SETUP_ENTRANTS, entrants) || !entrants ||
        !mem::read(setup + SETUP_STOCK_CARS, begin) || !mem::read(setup + SETUP_STOCK_CARS + 8, end) || end <= begin ||
        (end - begin) / sizeof(uint32_t) > MAX_STOCK_CARS || !live::entrant_rows(e, rows))
        return NO_ENGINE;
    Game game;
    std::vector<uint8_t> stock;
    for (uintptr_t at = begin; at < end; at += sizeof(uint32_t)) {
        uint32_t handle = 0;
        if (mem::read(at, handle))
            if (uint8_t engine = engine_of(game, entrants, handle); engine != NO_ENGINE)
                stock.push_back(engine);
    }
    if (stock.empty())
        return NO_ENGINE;
    for (auto &r : rows)
        if (al::same_team(r.rec.team_stat_id, team) && live::has_car(r.rec) && live::position_of(r.rec) <= 1)
            if (uint8_t engine = engine_of(game, entrants, r.rec.vehicle_ref);
                std::find(stock.begin(), stock.end(), engine) != stock.end())
                return engine;
    return stock.front();
}

bool set_engine(uintptr_t setup, uintptr_t data, uint32_t team)
{
    uint8_t was = 0;
    if (!mem::read(data + RECORD_ENGINE, was) || was != NO_ENGINE)
        return false;
    uint8_t engine = team_engine(setup, team);
    if (engine == NO_ENGINE) {
        swofty::log("[myteam] adopt: the setup offers no stock My Team car to build %s's car from; the game makes no car "
                    "for the player",
                    label(live::stat_of(team), true).c_str());
        return false;
    }
    *reinterpret_cast<volatile uint8_t *>(data + RECORD_ENGINE) = engine;
    swofty::log("[myteam] adopt: the created car for %s is built on engine %u (setup record +0xfe was unset)",
                label(live::stat_of(team), true).c_str(), unsigned(engine));
    return true;
}

std::vector<uintptr_t> sponsor_defs(uintptr_t comp, uintptr_t at)
{
    std::vector<uintptr_t> out;
    uintptr_t b = 0, e = 0;
    if (!mem::read(comp + at, b) || !mem::read(comp + at + 8, e) || e < b || (e - b) / sizeof(uintptr_t) > MAX_SPONSORS)
        return out;
    for (uintptr_t p = b; p < e; p += sizeof(uintptr_t)) {
        uintptr_t def = 0;
        if (mem::read(p, def) && mem::object_like(def))
            out.push_back(def);
    }
    return out;
}

al::Offer offer_of(uintptr_t def)
{
    al::Offer o;
    int32_t locked = 0;
    mem::read(def + DEF_ID, o.id);
    mem::read(def + DEF_BONUS, o.bonus);
    o.locked = !mem::read(def + DEF_LOCKED, locked) || locked != 0;
    uintptr_t list = 0, ctrl = 0, b = 0, e = 0;
    int32_t uses = 0;
    if (!mem::read(def + DEF_MODIFIERS, list) || !mem::read(def + DEF_MODIFIERS + 8, ctrl) || !list || !ctrl ||
        !mem::read(ctrl + 8, uses) || uses == 0 || !mem::read(list + 8, b) || !mem::read(list + 0x10, e) || e < b ||
        (e - b) / 8 > MAX_MODIFIERS)
        return o;
    o.scaled = true;
    for (uintptr_t p = b; p < e; p += 8) {
        uint8_t id = 0;
        if (mem::read(p, id) && id == MODIFIER_SIGNING) {
            mem::read(p + 4, o.modifier);
            break;
        }
    }
    return o;
}

bool set_sponsor(uintptr_t setup, uintptr_t data, uint32_t team)
{
    int16_t was = 0;
    uintptr_t comp = 0;
    if (!mem::read(data + RECORD_SPONSOR, was) || was != NO_SPONSOR)
        return false;
    std::string name = label(live::stat_of(team), true);
    if (!orig_driver_kit) {
        swofty::log("[myteam] adopt: %s signs no title sponsor: this build does not resolve %s, which the sponsor's "
                    "livery pass runs on the real team's drivers",
                    name.c_str(), DRIVER_KIT);
        return false;
    }
    if (!mem::read(setup + SETUP_SPONSORS, comp) || !mem::object_like(comp)) {
        swofty::log("[myteam] adopt: the setup has no sponsors component; %s starts with no title sponsor", name.c_str());
        return false;
    }
    std::vector<uintptr_t> defs = sponsor_defs(comp, SPONSOR_OFFERS);
    std::vector<al::Offer> offers;
    size_t open = 0;
    for (uintptr_t def : defs) {
        offers.push_back(offer_of(def));
        open += offers.back().locked ? 0 : 1;
    }
    int pick = al::first_offer(offers);
    if (pick < 0) {
        swofty::log("[myteam] adopt: the sponsors component offers no title sponsor; %s starts with none", name.c_str());
        return false;
    }
    const al::Offer &o = offers[size_t(pick)];
    bool defined = false;
    for (uintptr_t def : sponsor_defs(comp, SPONSOR_DEFS)) {
        int16_t id = NO_SPONSOR;
        if (mem::read(def + DEF_ID, id) && id == o.id) {
            defined = true;
            break;
        }
    }
    if (!defined) {
        swofty::log("[myteam] adopt: the first title sponsor offered (%d) has no definition the setup signs; %s starts with "
                    "none",
                    int(o.id), name.c_str());
        return false;
    }
    *reinterpret_cast<volatile int16_t *>(data + RECORD_SPONSOR) = o.id;
    uintptr_t text = 0;
    std::string sponsor;
    if (!mem::read(defs[size_t(pick)] + DEF_NAME, text) || !mem::c_string(text, sponsor))
        sponsor = "?";
    swofty::log("[myteam] adopt: %s signs title sponsor %s (%d), the first of the %zu the Corporate screen offers (signing "
                "bonus %lld)",
                name.c_str(), sponsor.c_str(), int(o.id), open, static_cast<long long>(al::offer_bonus(o)));
    return true;
}

bool span(uintptr_t at, size_t stride, size_t max, uintptr_t &b, uintptr_t &e)
{
    return mem::read(at, b) && mem::read(at + 8, e) && e >= b && (e - b) % stride == 0 && (e - b) / stride <= max &&
           (b == e || mem::readable(b, e - b));
}

std::string team_tag(uint32_t team)
{
    if ((team & 0xff) == 0)
        return label(live::stat_of(team), true);
    char hex[16];
    snprintf(hex, sizeof hex, "%08x", team);
    return hex;
}

std::string ledger(uintptr_t bank, uint32_t team)
{
    uintptr_t b = 0, e = 0;
    if (!mem::object_like(bank) || !span(bank + BANK_TEAMS, BANK_TEAM, MAX_BANK_TEAMS, b, e))
        return "unread";
    for (uintptr_t t = b; t < e; t += BANK_TEAM) {
        uint32_t key = 0;
        uintptr_t ab = 0, ae = 0;
        if (!mem::read(t + BANK_TEAM_KEY, key) || !al::same_team(key, team))
            continue;
        if (!span(t + BANK_ACCOUNTS, BANK_ACCOUNT, MAX_ACCOUNTS, ab, ae))
            return "unread";
        std::string out;
        for (uintptr_t a = ab; a < ae; a += BANK_ACCOUNT) {
            int32_t balance = 0;
            uintptr_t lb = 0, le = 0;
            mem::read(a + ACCOUNT_BALANCE, balance);
            out += (out.empty() ? "[" : " [") + std::to_string(balance);
            if (span(a + ACCOUNT_LEDGER, LEDGER_ENTRY, MAX_LEDGER, lb, le))
                for (uintptr_t x = lb; x < le; x += LEDGER_ENTRY) {
                    uint8_t type = 0;
                    int32_t amount = 0;
                    if (mem::read(x, type) && mem::read(x + LEDGER_AMOUNT, amount))
                        out += " " + std::to_string(type) + ":" + std::to_string(amount);
                }
            out += "]";
        }
        return out.empty() ? "no accounts" : out;
    }
    return "no record";
}

std::string rp_wallets(uintptr_t e)
{
    using GetWallet = void(void *wallets, uint64_t *out, uint32_t driver);
    auto fn = reinterpret_cast<GetWallet *>(swofty::api->resolve(RP_WALLET));
    uintptr_t comp = e ? career::game::component(e, RP) : 0, owner = 0;
    std::vector<live::Row> rows;
    if (!fn || !comp || !mem::read(comp + RP_WALLETS, owner) || !mem::object_like(owner) || !live::entrant_rows(e, rows))
        return "unread";
    uint8_t mode = 0;
    mem::read(comp + RP_MODE, mode);
    std::string out = "mode " + std::to_string(mode) + ":";
    std::vector<uint32_t> seen;
    for (auto &r : rows) {
        uint32_t t = r.rec.team_stat_id;
        if (!live::has_car(r.rec) || al::none(t) ||
            std::any_of(seen.begin(), seen.end(), [&](uint32_t k) { return al::same_team(k, t); }))
            continue;
        seen.push_back(t);
        uint64_t v = 0;
        fn(reinterpret_cast<void *>(comp + RP_WALLETS), &v, live::driver_of(r.rec));
        out += " " + team_tag(t) + " " + std::to_string(int32_t(uint32_t(v)));
    }
    return out;
}

void log_cash(uintptr_t setup, uintptr_t data)
{
    uintptr_t bank = 0, cfg = 0, b = 0, e = 0;
    int32_t pick = -1;
    std::string out = "picks";
    for (size_t i = 0; i < BACKGROUND_STEPS; i++) {
        uint64_t v = 0;
        mem::read(data + RECORD_BACKGROUND + i * 8, v);
        out += " " + std::to_string(v);
    }
    if (!mem::read(setup + SETUP_BANK, bank) || !mem::object_like(bank) || !mem::read(bank + BANK_SETUP, cfg) ||
        !mem::object_like(cfg) || !mem::read(cfg + CASH_PICK, pick)) {
        swofty::log("[myteam] starting cash: %s; the setup's cash config does not read", out.c_str());
        return;
    }
    out += "; setup row " + std::to_string(pick);
    bool found = false;
    if (pick != -1 && span(cfg + CASH_ROWS, CASH_ROW, MAX_CASH, b, e))
        for (uintptr_t r = b; r < e; r += CASH_ROW) {
            int32_t id = 0, amount = 0;
            if (mem::read(r, id) && id == pick && mem::read(r + 4, amount)) {
                out += " amount " + std::to_string(amount);
                found = true;
                break;
            }
        }
    out += found ? "" : " not found (the owner background sum is posted); values";
    if (!found && span(cfg + CASH_VALUES, CASH_VALUE, MAX_CASH, b, e))
        for (uintptr_t v = b; v < e; v += CASH_VALUE) {
            int32_t id = 0, amount = 0;
            if (mem::read(v, id) && mem::read(v + 4, amount))
                out += " " + std::to_string(id) + ":" + std::to_string(amount);
        }
    swofty::log("[myteam] starting cash: %s", out.c_str());
}

void log_economy(uintptr_t e, uint32_t team, const char *when)
{
    uintptr_t bank = e ? career::game::component(e, BANK) : 0;
    swofty::log("[myteam] economy %s: %s bank %s; RP %s", when, team_tag(team).c_str(), ledger(bank, team).c_str(),
                rp_wallets(e).c_str());
}

void open_waiver(uintptr_t e, uint32_t team)
{
    uintptr_t bank = e ? career::game::component(e, BANK) : 0, b = 0, end = 0;
    if (!orig_apply_txn || !mem::object_like(bank) || !span(bank + BANK_TEAMS, BANK_TEAM, MAX_BANK_TEAMS, b, end))
        return;
    for (uintptr_t t = b; t < end; t += BANK_TEAM) {
        uint32_t key = 0;
        uintptr_t ab = 0, ae = 0;
        if (!mem::read(t + BANK_TEAM_KEY, key) || !al::same_team(key, team))
            continue;
        if (!span(t + BANK_ACCOUNTS, BANK_ACCOUNT, MAX_ACCOUNTS, ab, ae) || ab == ae)
            break;
        waived_count = 0;
        waived_sum = 0;
        waive_team = team;
        waive_from = 0;
        waive_to = ae;
        waive_from = ab;
        return;
    }
    swofty::log("[myteam] adopt: %s has no bank accounts to read; it pays its drivers' signing bonuses", team_tag(team).c_str());
}

void close_waiver(const char *when)
{
    if (!waive_from.exchange(0))
        return;
    waive_to = 0;
    swofty::log("[myteam] adopt: %s paid no driver signing bonus at its start (%u waived, %lld in all); %s, so its later "
                "signings pay as usual",
                team_tag(waive_team.load()).c_str(), waived_count.load(), (long long)waived_sum.load(), when);
}

std::vector<al::Threshold> sponsor_tiers(uintptr_t events)
{
    std::vector<al::Threshold> out;
    uintptr_t b = 0, meta = 0;
    if (!mem::read(events + EVENTS_TIERS, b) || !mem::read(events + EVENTS_TIER_META, meta) || !b || meta < b ||
        (meta - b) % TIER_ENTRY || (meta - b) / TIER_ENTRY > MAX_TIERS || !mem::readable(meta, (meta - b) / TIER_ENTRY) ||
        (meta != b && !mem::readable(b, meta - b)))
        return out;
    for (size_t i = 0; i < (meta - b) / TIER_ENTRY; ++i) {
        uint8_t used = 0;
        al::Threshold t;
        if (mem::read(meta + i, used) && used && mem::read(b + i * TIER_ENTRY, t.renown) &&
            mem::read(b + i * TIER_ENTRY + sizeof(float), t.tier))
            out.push_back(t);
    }
    return out;
}

bool passed_list(uintptr_t st, std::vector<float> &out)
{
    uintptr_t b = 0, e = 0;
    if (!mem::read(st + STATE_PASSED, b) || !mem::read(st + STATE_PASSED_END, e) || e < b || (e - b) % sizeof(float) ||
        (e - b) / sizeof(float) > MAX_PASSED || (b != e && !mem::readable(b, e - b)))
        return false;
    for (uintptr_t p = b; p < e; p += sizeof(float)) {
        float f = 0.0f;
        mem::read(p, f);
        out.push_back(f);
    }
    return true;
}

bool pass_threshold(uintptr_t st, float renown)
{
    uintptr_t alloc = 0, vt = 0, get = 0, release = 0, b = 0, e = 0;
    uint64_t cap = 0;
    if (!mem::read(st + STATE_ALLOC, alloc) || !mem::object_like(alloc) || !mem::read(alloc, vt) ||
        !mem::read(vt + ALLOC_GET, get) || !mem::read(vt + ALLOC_FREE, release) || !mem::in_image(get) ||
        !mem::in_image(release) || !mem::read(st + STATE_PASSED, b) || !mem::read(st + STATE_PASSED_END, e) ||
        !mem::read(st + STATE_PASSED_CAP, cap) || e < b)
        return false;
    uint64_t n = (e - b) / sizeof(float);
    if (n < cap) {
        *reinterpret_cast<float *>(e) = renown;
        *reinterpret_cast<uintptr_t *>(st + STATE_PASSED_END) = e + sizeof(float);
        return true;
    }
    uint64_t grown = std::max(n + n / 2, n + 1);
    auto block = reinterpret_cast<uintptr_t>(
        reinterpret_cast<AllocGet *>(get)(reinterpret_cast<void *>(alloc), grown * sizeof(float), alignof(float)));
    if (!block)
        return false;
    if (n)
        std::memcpy(reinterpret_cast<void *>(block), reinterpret_cast<const void *>(b), n * sizeof(float));
    *reinterpret_cast<float *>(block + n * sizeof(float)) = renown;
    if (b)
        reinterpret_cast<AllocFree *>(release)(reinterpret_cast<void *>(alloc), reinterpret_cast<void *>(b));
    *reinterpret_cast<uintptr_t *>(st + STATE_PASSED) = block;
    *reinterpret_cast<uintptr_t *>(st + STATE_PASSED_END) = block + (n + 1) * sizeof(float);
    *reinterpret_cast<uint64_t *>(st + STATE_PASSED_CAP) = grown;
    return true;
}

void release_weak(uintptr_t ctrl)
{
    uintptr_t vt = 0, fn = 0;
    if (!ctrl || !mem::read(ctrl, vt))
        return;
    if (__atomic_sub_fetch(reinterpret_cast<volatile int32_t *>(ctrl + CTRL_WEAK), 1, __ATOMIC_ACQ_REL) != 0)
        return;
    if (mem::in_image(vt) && mem::read(vt + CTRL_FREE, fn) && mem::in_image(fn))
        reinterpret_cast<CtrlFree *>(fn)(reinterpret_cast<void *>(ctrl));
}

bool team_renown(uintptr_t events, uint32_t team, float &points)
{
    auto fn = reinterpret_cast<RenownData *>(swofty::api->resolve(RENOWN_DATA));
    uintptr_t rf = 0;
    if (!fn || !mem::read(events + EVENTS_RENOWN, rf) || !rf)
        return false;
    uintptr_t weak[2] = {0, 0};
    fn(reinterpret_cast<void *>(rf), weak, team);
    int32_t strong = 0;
    bool ok = weak[0] && weak[1] && mem::read(weak[1] + sizeof(void *), strong) && strong > 0 &&
              mem::read(weak[0] + RENOWN_POINTS, points);
    release_weak(weak[1]);
    return ok;
}

bool team_records(uintptr_t sponsors, uint32_t team, std::vector<int16_t> &owned)
{
    uintptr_t b = 0, e = 0;
    if (!span(sponsors + SPONSOR_TEAMS, SPONSOR_TEAM, MAX_SPONSOR_TEAMS, b, e))
        return false;
    for (uintptr_t t = b; t < e; t += SPONSOR_TEAM) {
        uint32_t key = 0;
        uintptr_t rb = 0, re = 0;
        if (!mem::read(t + SPONSOR_TEAM_KEY, key) || !al::same_team(key, team))
            continue;
        if (!span(t + SPONSOR_RECORDS, SPONSOR_RECORD, MAX_RECORDS, rb, re))
            return false;
        for (uintptr_t r = rb; r < re; r += SPONSOR_RECORD) {
            int16_t id = NO_SPONSOR;
            if (mem::read(r + RECORD_SPONSOR_ID, id))
                owned.push_back(id);
        }
        return true;
    }
    return false;
}

std::vector<al::Sponsor> title_sponsors(uintptr_t sponsors)
{
    std::vector<al::Sponsor> out;
    for (uintptr_t def : sponsor_defs(sponsors, SPONSOR_DEFS)) {
        al::Sponsor s;
        if (mem::read(def + DEF_ID, s.id) && mem::read(def + DEF_SLOT, s.slot) && mem::read(def + DEF_TIER, s.tier))
            out.push_back(s);
    }
    return out;
}

std::string sponsor_code(uintptr_t sponsors, int16_t id)
{
    for (uintptr_t def : sponsor_defs(sponsors, SPONSOR_DEFS)) {
        int16_t at = NO_SPONSOR;
        uintptr_t text = 0;
        std::string code;
        if (mem::read(def + DEF_ID, at) && at == id && mem::read(def + DEF_NAME, text) && mem::c_string(text, code))
            return code;
    }
    return std::to_string(id);
}

enum class Step { done, wait };

struct Hold {
    uintptr_t state = 0;
    size_t keep = 0;
};

Step catch_up(uintptr_t events, uint32_t team, bool first, bool last, Hold &hold)
{
    auto state_of = reinterpret_cast<TeamState *>(swofty::api->resolve(TEAM_STATE));
    auto discover = reinterpret_cast<Discover *>(swofty::api->resolve(DISCOVER));
    std::string name = team_tag(team);
    uint32_t key = team, minutes = 0;
    uintptr_t sponsors = 0, time = 0, st = 0;
    std::vector<float> passed;
    float renown = 0.0f;
    if (!state_of || !discover || !mem::read(events + EVENTS_SPONSORS, sponsors) || !mem::object_like(sponsors) ||
        !mem::read(events + EVENTS_TIME, time) || !time || !mem::read(time + TIME_MINUTES, minutes) ||
        !team_renown(events, team, renown) ||
        !(st = reinterpret_cast<uintptr_t>(state_of(reinterpret_cast<void *>(events), reinterpret_cast<uint8_t *>(&key), 1))) ||
        !passed_list(st, passed)) {
        if (first || last)
            swofty::log("[myteam] adopt: the day pass has no department events state, renown or calendar to read for %s%s",
                        name.c_str(), last ? "; its title sponsor approaches come as events" : " yet");
        return Step::wait;
    }
    uint32_t today = uint16_t(minutes / MINUTES_PER_DAY);
    if (!passed.empty()) {
        swofty::log("[myteam] adopt: %s already has %zu title sponsor thresholds passed on day %u, so the day pass raises "
                    "only the ones it reaches later",
                    name.c_str(), passed.size(), today);
        return Step::done;
    }
    std::vector<al::Threshold> tiers = sponsor_tiers(events);
    std::vector<size_t> due = al::reached(tiers, renown, passed);
    std::vector<int16_t> owned;
    if (!team_records(sponsors, team, owned)) {
        if (first || last)
            swofty::log("[myteam] adopt: %s has no sponsor records on day %u%s", name.c_str(), today,
                        last ? "; its title sponsor approaches come as events"
                             : " yet; its reached thresholds are held passed for each day pass until it has");
        if (last)
            return Step::wait;
        hold.state = st;
        hold.keep = passed.size();
        for (size_t i : due)
            pass_threshold(st, tiers[i].renown);
        return Step::wait;
    }
    std::vector<al::Sponsor> all = title_sponsors(sponsors);
    std::mt19937 roll(team ^ today);
    std::vector<int16_t> found;
    std::string list;
    size_t done = 0;
    for (size_t i : due) {
        std::vector<int16_t> ids = al::discoverable(all, tiers[i].tier, owned);
        if (!ids.empty()) {
            int16_t id = ids[roll() % ids.size()];
            discover(reinterpret_cast<void *>(sponsors), id, team);
            owned.push_back(id);
            found.push_back(id);
            char part[96];
            snprintf(part, sizeof part, "%s%s (tier %.0f, renown %.0f)", list.empty() ? "" : ", ",
                     sponsor_code(sponsors, id).c_str(), tiers[i].tier, tiers[i].renown);
            list += part;
        }
        if (!pass_threshold(st, tiers[i].renown)) {
            swofty::log("[myteam] adopt: %s: threshold %.0f could not go on its passed list; the day pass raises its "
                        "event",
                        name.c_str(), tiers[i].renown);
            break;
        }
        ++done;
    }
    std::vector<int16_t> now;
    team_records(sponsors, team, now);
    size_t kept = 0;
    for (int16_t id : found)
        kept += std::count(now.begin(), now.end(), id) ? 1 : 0;
    swofty::log("[myteam] adopt: %s starts at renown %.0f on day %u: %zu of the %zu title sponsor thresholds passed with "
                "no approach event; discovered %s (%zu of %zu on its records); thresholds it reaches later raise their "
                "events",
                name.c_str(), renown, today, done, tiers.size(), list.empty() ? "none" : list.c_str(), kept, found.size());
    return Step::done;
}

void day_tick(void *events, char flag)
{
    uint32_t team = catch_up_team.load();
    Hold hold;
    if (team && events) {
        uint32_t tries = catch_up_tries.fetch_add(1);
        bool last = tries >= al::CATCH_UP_TRIES;
        if (catch_up(reinterpret_cast<uintptr_t>(events), team, tries == 0, last, hold) == Step::done || last)
            catch_up_team.compare_exchange_strong(team, 0);
    }
    orig_day_tick(events, flag);
    uintptr_t b = 0;
    if (hold.state && mem::read(hold.state + STATE_PASSED, b))
        *reinterpret_cast<uintptr_t *>(hold.state + STATE_PASSED_END) = b + hold.keep * sizeof(float);
}

void open_catch_up(uint32_t team)
{
    catch_up_tries = 0;
    catch_up_team = team;
}

bool ledger_types(uintptr_t bank, uint32_t team, std::vector<uint8_t> &out)
{
    uintptr_t b = 0, e = 0;
    if (!mem::object_like(bank) || !span(bank + BANK_TEAMS, BANK_TEAM, MAX_BANK_TEAMS, b, e))
        return false;
    for (uintptr_t t = b; t < e; t += BANK_TEAM) {
        uint32_t key = 0;
        uintptr_t ab = 0, ae = 0;
        if (!mem::read(t + BANK_TEAM_KEY, key) || !al::same_team(key, team))
            continue;
        if (!span(t + BANK_ACCOUNTS, BANK_ACCOUNT, MAX_ACCOUNTS, ab, ae))
            return false;
        for (uintptr_t a = ab; a < ae; a += BANK_ACCOUNT) {
            uintptr_t lb = 0, le = 0;
            if (!span(a + ACCOUNT_LEDGER, LEDGER_ENTRY, MAX_LEDGER, lb, le))
                return false;
            for (uintptr_t x = lb; x < le; x += LEDGER_ENTRY) {
                uint8_t type = 0;
                if (mem::read(x, type))
                    out.push_back(type);
            }
        }
        return true;
    }
    return false;
}

void catch_up_at_load(uintptr_t e, uint32_t team)
{
    std::vector<uint8_t> types;
    bool read = ledger_types(e ? career::game::component(e, BANK) : 0, team, types);
    if (!read || al::started(types)) {
        swofty::log("[myteam] adopt: %s is past its first week (its bank ledger %s), so its title sponsor thresholds "
                    "raise their events as usual",
                    team_tag(team).c_str(), read ? "holds weekly entries" : "does not read");
        return;
    }
    swofty::log("[myteam] adopt: %s loads in its first week (%zu bank ledger entries, none weekly); the first day pass "
                "that reads it catches up its title sponsor thresholds",
                team_tag(team).c_str(), types.size());
    open_catch_up(team);
}

void apply_txn(void *account, void *txn)
{
    uintptr_t from = waive_from.load(), t = reinterpret_cast<uintptr_t>(txn);
    uint8_t type = 0;
    int32_t amount = 0;
    if (!from || !mem::read(t, type) || !al::waived(type, reinterpret_cast<uintptr_t>(account), from, waive_to.load()) ||
        !mem::read(t + LEDGER_AMOUNT, amount))
        return orig_apply_txn(account, txn);
    waived_count++;
    waived_sum += amount;
    swofty::log("[myteam] adopt: %s pays no driver signing bonus of %d: its own drivers are already under contract",
                team_tag(waive_team.load()).c_str(), amount);
}

al::KitState kit_state(uint32_t b)
{
    al::KitState k;
    k.building = b != 0;
    k.latched = kit_latched.load();
    k.latched_team = kit_team.load();
    SwoftyMyTeamInfo info{};
    info.size = sizeof info;
    k.live_read = team(&info) == SWOFTY_ASSET_OK;
    if (k.live_read) {
        k.live_existing = (info.flags & SWOFTY_MY_TEAM_EXISTING) != 0;
        k.live_team = al::team_key(info.team_stat) | info.team_kind;
    }
    uintptr_t e = live::entity();
    std::vector<live::Row> rows;
    if (e && live::entrant_rows(e, rows))
        for (auto &r : rows)
            if (live::human(r.rec)) {
                k.row_read = true;
                k.human_customisation = r.rec.vehicle_customisation;
                break;
            }
    return k;
}

void latch_kit(const SwoftyMyTeamInfo &info)
{
    uint32_t key = al::team_key(info.team_stat) | info.team_kind;
    kit_team = key;
    kit_latched = true;
}

void driver_kit(void *self, uint32_t key)
{
    uint32_t b = building.load();
    if (!armed.load())
        return orig_driver_kit(self, key);
    al::KitState k = kit_state(b);
    al::KitSkip skip = al::kit_skip(k, key);
    if (skip == al::KitSkip::none)
        return orig_driver_kit(self, key);
    static std::atomic<uint32_t> told{0};
    if (told.exchange(key) == key)
        return;
    switch (skip) {
    case al::KitSkip::building:
        swofty::log("[myteam] adopt: %s keeps its drivers' own kit; the My Team livery pass that rewrites the driver "
                    "customisations of team %08x is skipped while its career is created",
                    team_tag(b ? b : key).c_str(), key);
        break;
    case al::KitSkip::no_customisation:
        swofty::log("[myteam] adopt: the My Team livery pass for team %08x is skipped: the player's row holds no vehicle "
                    "customisation (%08x), which the pass reads and faults on",
                    key, k.human_customisation);
        break;
    case al::KitSkip::unread:
        swofty::log("[myteam] adopt: the My Team livery pass for team %08x is skipped: the player's row does not read in "
                    "the adopted career of team %08x",
                    key, k.live_read && k.live_existing ? k.live_team : k.latched_team);
        break;
    default:
        swofty::log("[myteam] adopt: %s keeps its drivers' own kit; the My Team livery pass that rewrites the driver "
                    "customisations of team %08x is skipped%s",
                    team_tag(key).c_str(), key,
                    skip == al::KitSkip::latched ? " (the live read failed, the adoption latched at load)" : "");
        break;
    }
}

std::string mover(void *entrant)
{
    uint32_t driver = 0;
    if (entrant && mem::read(reinterpret_cast<uintptr_t>(entrant) + ENTRANT_DRIVER, driver) && !live::none(driver))
        return label(sm::driver_stat(driver), false);
    return entrant ? "an entrant" : "no entrant";
}

bool read_memory(uintptr_t at, void *out, size_t n)
{
    if (!mem::readable(at, n))
        return false;
    std::memcpy(out, reinterpret_cast<const void *>(at), n);
    return true;
}

bool seat_map(uintptr_t ctx, std::vector<uint16_t> &keys)
{
    uintptr_t map = 0;
    return mem::read(ctx + sm::MOVES_CONTEXT_MAP, map) && sm::seat_keys(map, read_memory, keys);
}

void *find_entrant(void *ctx, uint16_t driver)
{
    uintptr_t component = 0, entity = 0, begin = 0, end = 0;
    if (!mem::read(reinterpret_cast<uintptr_t>(ctx) + MOVES_CONTEXT_COMPONENT, component) || !component ||
        !mem::read(component + COMPONENT_ENTITY, entity) || !entity || !mem::read(entity + ENTITY_ENTRANTS, begin) ||
        !mem::read(entity + ENTITY_ENTRANTS_END, end) || end < begin || (end - begin) % ENTRANT_SIZE ||
        (end - begin) / ENTRANT_SIZE > MAX_ENTRANTS)
        return nullptr;
    for (uintptr_t at = begin; at < end; at += ENTRANT_SIZE) {
        uint16_t id = 0;
        uint8_t kind = 0;
        if (mem::read(at + ENTRANT_DRIVER, kind) && mem::read(at + ENTRANT_DRIVER + 2, id) && id == (driver & sm::NO_TEAM) &&
            kind == (driver >> 14))
            return reinterpret_cast<void *>(at);
    }
    return nullptr;
}

bool park(void *ctx, void *entrant, const std::vector<uint16_t> &keys)
{
    uintptr_t map = 0;
    uint16_t avoid = sm::NO_TEAM, key = 0;
    SwoftyMyTeamInfo info{};
    info.size = sizeof info;
    if (team(&info) == SWOFTY_ASSET_OK)
        avoid = sm::map_key(al::team_key(info.team_stat) | info.team_kind);
    std::vector<uintptr_t> at;
    if (!entrant || !sm::park_key(keys, avoid, key) ||
        !mem::read(reinterpret_cast<uintptr_t>(ctx) + sm::MOVES_CONTEXT_MAP, map) ||
        !sm::occupied_buckets(map, sm::MAP_BUCKET, read_memory, at))
        return false;
    for (uintptr_t bucket : at) {
        uint16_t found = 0;
        if (!read_memory(bucket, &found, sizeof found) || found != key || !mem::readable(bucket, sm::MAP_BUCKET))
            continue;
        uint8_t *seats = reinterpret_cast<uint8_t *>(bucket + sm::BUCKET_SEATS);
        uint8_t held = *seats;
        *seats = sm::parked_seats(held);
        orig_assign_slot(ctx, entrant, sm::team_key_of(key));
        *seats = held;
        return true;
    }
    return false;
}

void release_stranded_reserves(void *ctx, const std::vector<uint16_t> &keys)
{
    uintptr_t component = 0;
    std::vector<sm::Reserves> teams;
    if (!mem::read(reinterpret_cast<uintptr_t>(ctx) + MOVES_CONTEXT_COMPONENT, component) || !component ||
        !sm::reserve_teams(component, read_memory, teams)) {
        swofty::log("[career] season change: the reserve drivers map does not read; the reserve teams are left as they are");
        return;
    }
    for (const sm::Reserves &r : teams) {
        if (!sm::strands_reserves(keys, r) || !mem::readable(r.bucket, sm::RESERVE_BUCKET))
            continue;
        std::string who;
        std::vector<uint16_t> drivers;
        for (uintptr_t at = r.begin; at < r.end; at += sizeof(uint16_t)) {
            uint16_t driver = 0;
            if (read_memory(at, &driver, sizeof driver)) {
                who += (who.empty() ? "" : ", ") + label(live::stat_of(sm::team_key_of(driver)), false);
                drivers.push_back(driver);
            }
        }
        *reinterpret_cast<uintptr_t *>(r.bucket + sm::RESERVE_VECTOR_END) = r.begin;
        size_t seated = 0;
        for (uint16_t driver : drivers)
            seated += park(ctx, find_entrant(ctx, driver), keys);
        swofty::log("[career] season change: reserves of %s not created: the team is not in the moves pass's seat map; %zu of "
                    "%zu seated as reserves of teams that are (%s)",
                    team_tag(sm::team_key_of(r.team)).c_str(), seated, drivers.size(), who.c_str());
    }
}

void assign_by_map(void *ctx, void *entrant, uint32_t team, const std::vector<uint16_t> &keys)
{
    bool began = false;
    {
        static std::mutex pass_lock;
        static sm::Pass pass;
        std::lock_guard<std::mutex> g(pass_lock);
        began = sm::starts(pass, reinterpret_cast<uintptr_t>(ctx), GetTickCount64());
    }
    if (began) {
        std::string held;
        for (uint16_t k : keys)
            held += (held.empty() ? "" : ", ") + team_tag(sm::team_key_of(k));
        swofty::log("[career] season change: the moves pass's seat map holds %zu team(s): %s", keys.size(),
                    held.empty() ? "none" : held.c_str());
        release_stranded_reserves(ctx, keys);
    }
    std::string who = mover(entrant);
    sm::Route route = sm::route(keys, team, entrant != nullptr);
    if (route == sm::Route::go) {
        swofty::log("[career] season change: move of %s to %s", who.c_str(), team_tag(team).c_str());
        return orig_assign_slot(ctx, entrant, team);
    }
    if (route == sm::Route::park && park(ctx, entrant, keys)) {
        swofty::log("[career] season change: %s not moved to %s: the team is not in the moves pass's seat map; seated as a "
                    "reserve of a team that is",
                    who.c_str(), team_tag(team).c_str());
        return;
    }
    swofty::log("[career] season change: %s not moved to %s: the team is not in the moves pass's seat map (skipped)", who.c_str(),
                team_tag(team).c_str());
}

void release_seatless(void *component)
{
    uintptr_t entity = 0;
    std::vector<live::Row> rows;
    if (!component || !mem::read(reinterpret_cast<uintptr_t>(component) + COMPONENT_ENTITY, entity) || !entity ||
        !live::entrant_rows(entity, rows))
        return;
    std::vector<sm::Row> seats;
    seats.reserve(rows.size());
    for (const live::Row &r : rows)
        seats.push_back({live::stat_of(r.rec.team_stat_id), live::position_of(r.rec)});
    std::string who;
    size_t released = 0, wanted = 0;
    for (size_t idx : sm::seatless_rows(seats)) {
        std::vector<live::Row> now;
        if (!live::entrant_rows(entity, now) || idx >= now.size())
            break;
        const live::Row &r = now[idx];
        if (live::human(r.rec))
            continue;
        ++wanted;
        std::string name = label(sm::driver_stat(live::driver_of(r.rec)), false);
        if (live::write_row(entity, r, live::released_data(r), 0, r.rec.car_number)) {
            ++released;
            who += (who.empty() ? "" : ", ") + name + " (" + team_tag(r.rec.team_stat_id) + ")";
        }
    }
    if (wanted)
        swofty::log("[career] season change: before the moves, %zu of %zu entrant(s) of teams with no race seat released so "
                    "no team is left empty by the pass (%s)",
                    released, wanted, who.c_str());
}

void process_moves(void *component)
{
    if (move_armed.load())
        release_seatless(component);
    orig_process_moves(component);
}

void assign_slot(void *ctx, void *entrant, uint32_t team)
{
    if (!move_armed.load() || !ctx)
        return orig_assign_slot(ctx, entrant, team);
    uintptr_t c = reinterpret_cast<uintptr_t>(ctx), comp = 0, e = 0;
    std::vector<uint16_t> keys;
    if (seat_map(c, keys))
        return assign_by_map(ctx, entrant, team, keys);
    static std::atomic<bool> told_unread{false};
    if (!told_unread.exchange(true))
        swofty::log("[career] season change: the moves pass's seat map at %p does not read; the entrant rows decide", ctx);
    std::vector<live::Row> rows;
    if (!mem::read(c + MOVES_CONTEXT_COMPONENT, comp) || !comp || !mem::read(comp + COMPONENT_ENTITY, e) || !e ||
        !live::entrant_rows(e, rows))
        return orig_assign_slot(ctx, entrant, team);
    std::vector<sm::Row> seats;
    seats.reserve(rows.size());
    for (const live::Row &r : rows)
        seats.push_back({live::stat_of(r.rec.team_stat_id), live::position_of(r.rec)});
    bool began = false, table = false;
    {
        static std::mutex pass_lock;
        static sm::Pass pass;
        std::lock_guard<std::mutex> g(pass_lock);
        table = sm::table_for(pass, c, GetTickCount64(), seats, began);
    }
    if (!table) {
        if (began) {
            size_t teamless = 0;
            for (const sm::Row &r : seats)
                teamless += r.team == sm::NO_TEAM;
            swofty::log("[career] season change: no team holds a race seat in the %zu entrant rows read at the start of "
                        "the moves (%zu without a team), so they are not the seat table and no move of this pass is "
                        "skipped",
                        seats.size(), teamless);
        }
        return orig_assign_slot(ctx, entrant, team);
    }
    std::string who = mover(entrant);
    if (!sm::skip(seats, team)) {
        swofty::log("[career] season change: move of %s to %s", who.c_str(), team_tag(team).c_str());
        return orig_assign_slot(ctx, entrant, team);
    }
    swofty::log("[career] season change: %s not moved to %s: the team has no race seat (skipped)", who.c_str(),
                team_tag(team).c_str());
}

bool report_on()
{
    static const bool on = [] {
        char v[16] = {};
        if (!guards::env_off("SWOFTY_MYTEAM_CREATE_REPORT", v))
            return true;
        swofty::log("[myteam] create report off (SWOFTY_MYTEAM_CREATE_REPORT=%s)", v);
        return false;
    }();
    return on;
}

std::optional<uint32_t> player_driver(uintptr_t setup)
{
    uintptr_t customisation = 0;
    uint32_t driver = al::NO_KEY;
    if (!mem::read(setup + SETUP_CUSTOMISATION, customisation) || !mem::read(customisation + PLAYER_DRIVER, driver))
        return std::nullopt;
    if (al::none(driver) && !mem::read(customisation + PLAYER_DRIVER_FALLBACK, driver))
        return std::nullopt;
    return driver;
}

// Ent_Get_Driver_Thunk's lookup, read without the call. A null table counts as unread: the offsets are not checked on EA.
std::optional<bool> driver_listed(uintptr_t setup, uint32_t driver)
{
    uintptr_t customisation = 0, system = 0, table = 0, begin = 0, end = 0, record = 0;
    uint32_t kind = driver & 0xff;
    if (kind >= DRIVER_KINDS)
        return false;
    if (!mem::read(setup + SETUP_CUSTOMISATION, customisation) || !mem::read(customisation + CUSTOMISATION_DRIVERS, system) ||
        !mem::read(system + DRIVER_TABLES + kind * DRIVER_TABLE_STRIDE, table) || !table)
        return std::nullopt;
    if (!mem::read(table + DRIVER_SLOTS, begin) || !mem::read(table + DRIVER_SLOTS + sizeof begin, end) || end < begin ||
        (end - begin) / DRIVER_SLOT > MAX_DRIVERS)
        return std::nullopt;
    if (live::stat_of(driver) >= (end - begin) / DRIVER_SLOT)
        return false;
    if (!mem::read(begin + live::stat_of(driver) * DRIVER_SLOT + DRIVER_RECORD, record))
        return std::nullopt;
    return record != 0;
}

void read_stock(uintptr_t setup, cr::Facts &f)
{
    uintptr_t entrants = 0, begin = 0, end = 0;
    if (!mem::read(setup + SETUP_ENTRANTS, entrants) || !entrants || !mem::read(setup + SETUP_STOCK_CARS, begin) ||
        !mem::read(setup + SETUP_STOCK_CARS + sizeof begin, end) || end < begin ||
        (end - begin) / sizeof(uint32_t) > MAX_STOCK_CARS)
        return;
    Game game;
    f.stock_cars = (end - begin) / sizeof(uint32_t);
    f.stock_engines.emplace();
    for (uintptr_t at = begin; at < end; at += sizeof(uint32_t)) {
        uint32_t handle = 0;
        if (mem::read(at, handle))
            if (uint8_t engine = engine_of(game, entrants, handle); engine != NO_ENGINE)
                f.stock_engines->push_back(engine);
    }
}

bool setup_rows(uintptr_t setup, std::vector<live::Row> &rows)
{
    uintptr_t e = 0;
    return mem::read(setup + SETUP_ENTITY, e) && e && live::entrant_rows(e, rows);
}

bool has_row(const std::vector<live::Row> &rows, uint32_t driver)
{
    return std::any_of(rows.begin(), rows.end(),
                       [&](const live::Row &r) { return al::same_driver(live::driver_of(r.rec), driver); });
}

// The game's creation with the report around it. The driver is read again afterwards: the call itself reads it last.
void run_create(void *setup, void *data)
{
    if (!report_on())
        return orig_create(setup, data);
    auto s = reinterpret_cast<uintptr_t>(setup);
    cr::Facts f;
    std::vector<live::Row> before, after;
    bool read_before = setup_rows(s, before);
    if (uint8_t engine = NO_ENGINE; mem::read(reinterpret_cast<uintptr_t>(data) + RECORD_ENGINE, engine))
        f.engine = engine;
    read_stock(s, f);
    orig_create(setup, data);
    f.driver = player_driver(s);
    if (f.driver)
        f.driver_listed = driver_listed(s, *f.driver);
    if (read_before) {
        f.rows_before = before.size();
        if (f.driver)
            f.row_before = has_row(before, *f.driver);
    }
    if (setup_rows(s, after)) {
        f.rows_after = after.size();
        f.humans = size_t(std::count_if(after.begin(), after.end(), [](const live::Row &r) { return live::human(r.rec); }));
        if (f.driver)
            f.row_after = has_row(after, *f.driver);
    }
    swofty::log("[myteam] create: %s", cr::line(f).c_str());
    if (!cr::broken(f))
        return;
    swofty::log("[myteam] create: ERROR: the game made this career without a human player (%s). The career is probably "
                "broken: Advance at Team HQ can crash the game",
                cr::cause(f));
    int rc = runtime::popup_show(cr::BROKEN_TITLE, cr::BROKEN_BODY, "swofty.core");
    if (rc != SWOFTY_ASSET_OK)
        swofty::log("[myteam] create: the player could not be told (popup code %d)", rc);
}

void create_own(void *setup, void *data)
{
    log_cash(reinterpret_cast<uintptr_t>(setup), reinterpret_cast<uintptr_t>(data));
    run_create(setup, data);
    uintptr_t s = reinterpret_cast<uintptr_t>(setup), e = 0;
    uint32_t made = al::NO_KEY;
    if (mem::read(s + SETUP_ENTITY, e) && mem::read(s + SETUP_TEAM, made))
        log_economy(e, made, "after create");
}

void create(void *setup, void *data)
{
    if (!armed.load() || !setup || !data)
        return orig_create(setup, data);
    test_adoption();
    Adoption a;
    {
        void *w = wz::running_wizard();
        std::lock_guard<std::mutex> g(lock);
        a = al::for_create(state, dropped, reinterpret_cast<uintptr_t>(w));
        if (a.pending && !state.pending) {
            swofty::log("[myteam] adopt: this wizard picked %s and a career load dropped the pick; it is applied again",
                        label(a.team, true).c_str());
            state = a;
        }
    }
    std::string group = wizard_group();
    if (!a.pending || (!a.group.empty() && !group.empty() && a.group != group)) {
        if (a.pending)
            swofty::log("[myteam] adopt: %s was adopted for %s; this career is %s, so it creates its own team",
                        label(a.team, true).c_str(), a.group.c_str(), group.c_str());
        return create_own(setup, data);
    }
    if (!a.test) {
        void *w = wz::running_wizard();
        if (w && (reinterpret_cast<uintptr_t>(w) != a.wizard || !wz::choice_logic::has(wz::bytes(w, wz::OPTIONS), a.option))) {
            swofty::log("[myteam] adopt: %s was adopted for wizard option 0x%x, which the wizard no longer holds; this career "
                        "creates its own team",
                        label(a.team, true).c_str(), unsigned(a.option));
            std::lock_guard<std::mutex> g(lock);
            state = {};
            dropped = {};
            return create_own(setup, data);
        }
    }
    uintptr_t s = reinterpret_cast<uintptr_t>(setup), icons = 0;
    mem::read(s + SETUP_ICONS, icons);
    uint32_t key = al::team_key(a.team);
    std::vector<uint8_t> list;
    uintptr_t saved[3] = {};
    uint32_t picked = 0;
    bool swapped = icons && mem::object_like(icons) && icon_swap(icons, key, list, saved, picked);
    const char *path = swapped ? "team icon" : "created team";
    if (!swapped)
        substitute = key;
    swofty::log("[myteam] adopt: %s career takes %s through the %s path", group.empty() ? "this" : group.c_str(),
                label(a.team, true).c_str(), path);
    auto d = reinterpret_cast<uintptr_t>(data);
    Seats seats = race_seats(s, key);
    al::Drivers who = al::drivers(seats.seat0, seats.seat1, a.teammate == al::NONE ? al::NONE : al::driver_key(a.teammate),
                                  a.driver == al::NONE ? al::NONE : al::driver_key(a.driver));
    if (al::none(who.player))
        copy_market_driver(s, d);
    else
        set_player_driver(s, d, who.player);
    uint32_t mate_was = al::NO_KEY;
    bool mate = !al::none(who.teammate) && mem::read(d + RECORD_TEAMMATE, mate_was);
    if (mate) {
        *reinterpret_cast<volatile uint32_t *>(d + RECORD_TEAMMATE) = who.teammate;
        swofty::log("[myteam] adopt: the player's seat is picked around %s, who stays in his own seat",
                    label(live::stat_of(who.teammate), false).c_str());
    }
    bool engine = set_engine(s, d, key);
    bool sponsor = set_sponsor(s, d, key);
    log_cash(s, d);
    building = key;
    open_catch_up(key);
    run_create(setup, data);
    building = 0;
    substitute = 0;
    if (sponsor)
        *reinterpret_cast<volatile int16_t *>(d + RECORD_SPONSOR) = NO_SPONSOR;
    if (engine)
        *reinterpret_cast<volatile uint8_t *>(d + RECORD_ENGINE) = NO_ENGINE;
    if (mate)
        *reinterpret_cast<volatile uint32_t *>(d + RECORD_TEAMMATE) = mate_was;
    if (swapped)
        icon_restore(icons, saved, picked);
    bool ok = line_up(s, key, a.teammate == al::NONE ? al::NONE : al::driver_key(a.teammate));
    {
        std::lock_guard<std::mutex> g(lock);
        state.applied = ok;
        state.path = path;
    }
    trim_world(s, label(a.team, true));
    uintptr_t e = 0;
    if (mem::read(s + SETUP_ENTITY, e)) {
        log_economy(e, key, "after create");
        open_waiver(e, key);
    }
    if (!a.applied)
        swofty_core::hooks::events::my_team_adopted(a.team, group.c_str());
}

void *add_team(void *entrants, void *record, uint32_t *result)
{
    uint32_t key = substitute.load();
    void *added = orig_add_team(entrants, record, result);
    if (!key)
        return added;
    uint32_t created = 0;
    if (!added || !mem::read(reinterpret_cast<uintptr_t>(added), created)) {
        swofty::log("[myteam] adopt: the game added no created team; %s is not substituted", label(key >> 16, true).c_str());
        return added;
    }
    substitute_entry[0] = key;
    swofty::log("[myteam] adopt: the game added the created team %08x; the career takes %s in its place", created,
                label(key >> 16, true).c_str());
    return substitute_entry;
}

class AdoptGuard final : public guards::Guard {
public:
    AdoptGuard() : Guard(guards::CoreSetId::my_team_adopt) {}

private:
    bool adopt_offered = false;
    bool assign_slot_offered = false;

    void build(std::vector<runtime::CoreMixins> &out) override
    {
        if (!runtime::enabled("career", nullptr))
            return;
        runtime::CoreMixins set{MIXIN, {}};
        add_adopt(set);
        add_season_move(set);
        if (!set.mixins.empty())
            out.push_back(set);
    }

    void add_season_move(runtime::CoreMixins &set)
    {
        char v[16] = {};
        if (guards::env_off("SWOFTY_MYTEAM_SEASON_MOVE", v)) {
            swofty::log("[myteam] season move guard off (SWOFTY_MYTEAM_SEASON_MOVE=%s)", v);
            return;
        }
        if (!swofty::api->resolve(ASSIGN_SLOT)) {
            swofty::log("[myteam] season move guard off: needs %s, which this build does not resolve", ASSIGN_SLOT);
            return;
        }
        set.mixins.push_back({ASSIGN_SLOT, SWOFTY_MIXIN_WRAP, 100, (void *)&assign_slot, (void **)&orig_assign_slot});
        assign_slot_offered = true;
        if (swofty::api->resolve(PROCESS_MOVES))
            set.mixins.push_back({PROCESS_MOVES, SWOFTY_MIXIN_WRAP, 100, (void *)&process_moves, (void **)&orig_process_moves});
        else
            swofty::log("[myteam] season move guard: %s does not resolve; a team with only reserves can still end the pass",
                        PROCESS_MOVES);
    }

    void add_adopt(runtime::CoreMixins &set)
    {
        char v[16] = {};
        if (guards::env_off("SWOFTY_MYTEAM_ADOPT", v)) {
            swofty::log("[myteam] adopt off (SWOFTY_MYTEAM_ADOPT=%s)", v);
            return;
        }
        if (!swofty::api->resolve(CREATE) || !swofty::api->resolve(ADD_TEAM) ||
            !swofty::api->resolve("Career_Set_EntrantData_Thunk")) {
            swofty::log("[myteam] adopt off: needs %s, %s and Career_Set_EntrantData_Thunk, which this build does not all "
                        "resolve",
                        CREATE, ADD_TEAM);
            return;
        }
        set.mixins.push_back({CREATE, SWOFTY_MIXIN_WRAP, 100, (void *)&create, (void **)&orig_create});
        set.mixins.push_back({ADD_TEAM, SWOFTY_MIXIN_WRAP, 100, (void *)&add_team, (void **)&orig_add_team});
        adopt_offered = true;
        if (swofty::api->resolve(DRIVER_KIT))
            set.mixins.push_back({DRIVER_KIT, SWOFTY_MIXIN_WRAP, 100, (void *)&driver_kit, (void **)&orig_driver_kit});
        else
            swofty::log("[myteam] adopt: %s does not resolve; an adopted team signs no title sponsor", DRIVER_KIT);
        if (swofty::api->resolve(APPLY_TXN))
            set.mixins.push_back({APPLY_TXN, SWOFTY_MIXIN_WRAP, 100, (void *)&apply_txn, (void **)&orig_apply_txn});
        else
            swofty::log("[myteam] adopt: %s does not resolve; an adopted team pays its own drivers' signing bonuses at its "
                        "start",
                        APPLY_TXN);
        if (swofty::api->resolve(DAY_TICK) && swofty::api->resolve(TEAM_STATE) && swofty::api->resolve(RENOWN_DATA) &&
            swofty::api->resolve(DISCOVER))
            set.mixins.push_back({DAY_TICK, SWOFTY_MIXIN_WRAP, 100, (void *)&day_tick, (void **)&orig_day_tick});
        else
            swofty::log("[myteam] adopt: %s, %s, %s or %s does not resolve; an adopted team gets an approach event for "
                        "each title sponsor threshold its renown already passed",
                        DAY_TICK, TEAM_STATE, RENOWN_DATA, DISCOVER);
    }

    void settle() override
    {
        if (!offered_set(MIXIN))
            return;
        bool active = runtime::core_mixins_active(MIXIN);
        armed = active && adopt_offered;
        move_armed = active && assign_slot_offered;
        if (adopt_offered)
            swofty::log("[myteam] adopt %s", guards::install_state(armed, "armed: a My Team career can run a real grid team"));
        if (assign_slot_offered)
            swofty::log(
                "[myteam] season move guard %s",
                guards::install_state(move_armed, "armed: a driver market move onto a team with no race seat is skipped"));
    }
};

AdoptGuard guard;

}

namespace tl = team_info_logic;
namespace g = swofty::game;
static_assert(offsetof(g::EntrantsSystem, team_sets) == tl::TEAM_SETS && sizeof(g::TeamSetRef) == tl::SET_STRIDE &&
              offsetof(g::TeamSetRef, slots) == tl::SET_SLOTS && offsetof(g::TeamSlots, begin) == tl::SLOTS_BEGIN &&
              offsetof(g::TeamSlots, end) == tl::SLOTS_END && sizeof(g::TeamSlot) == tl::SLOT_STRIDE &&
              offsetof(g::TeamSlot, record) == tl::SLOT_RECORD);
static_assert(offsetof(g::TeamRecord, display_name) == tl::NAME &&
              offsetof(g::TeamRecord, display_name_short) == tl::SHORT_NAME &&
              offsetof(g::TeamRecord, primary_colour) == tl::PRIMARY &&
              offsetof(g::TeamRecord, secondary_colour) == tl::SECONDARY && offsetof(g::TeamRecord, ui_team_colour) == tl::MENU);

int team(SwoftyMyTeamInfo *out)
{
    if (!out || out->size < team_info_logic::FIRST_SIZE)
        return SWOFTY_ASSET_INVALID;
    const SwoftyCareer *c = runtime::career_table();
    SwoftyCareerState st{};
    if (!c || !c->state || c->state(&st) != SWOFTY_ASSET_OK || !st.loaded || st.mode != SWOFTY_CAREER_MY_TEAM)
        return SWOFTY_ASSET_LATE;
    uintptr_t e = live::entity();
    std::vector<live::Row> rows;
    if (!e || !live::entrant_rows(e, rows))
        return SWOFTY_ASSET_LATE;
    for (auto &r : rows) {
        if (!live::human(r.rec))
            continue;
        SwoftyMyTeamInfo info{};
        info.size = sizeof info;
        info.team_stat = live::stat_of(r.rec.team_stat_id);
        info.team_kind = r.rec.team_stat_id & 0xff;
        info.vehicle_stat = live::stat_of(r.rec.vehicle_ref);
        info.vehicle_kind = r.rec.vehicle_ref & 0xff;
        std::string l = info.team_kind == 0 ? label(info.team_stat, true) : std::string();
        info.flags = al::existing(info.team_kind, l) ? SWOFTY_MY_TEAM_EXISTING : 0;
        snprintf(info.data_group, sizeof info.data_group, "%s", career::ui::loaded_group().c_str());
        snprintf(info.team_label, sizeof info.team_label, "%s", l.c_str());
        snprintf(info.team_name, sizeof info.team_name, "%s", l.empty() ? "" : team_display_name(l).c_str());
        uintptr_t slot = career::content::game_manager_slot(), manager = 0, entrants = 0;
        if (slot && mem::read(slot, manager) && manager && mem::read(manager + runtime::manager_entrants_system(), entrants))
            team_info_logic::fill(info, entrants, r.rec.team_stat_id, read_memory);
        team_info_logic::copy_out(out, info);
        return SWOFTY_ASSET_OK;
    }
    return SWOFTY_ASSET_LATE;
}

bool created_team_present()
{
    std::vector<live::Row> rows;
    uintptr_t e = live::entity();
    if (!e || !live::entrant_rows(e, rows))
        return false;
    for (auto &r : rows)
        if (!live::teamless(r.rec) && (r.rec.team_stat_id & 0xff) == 1 && live::has_car(r.rec) && live::position_of(r.rec) >= 0 &&
            live::position_of(r.rec) <= 1)
            return true;
    return false;
}

void career_loaded(uint32_t mode, bool saved)
{
    {
        std::lock_guard<std::mutex> g(lock);
        std::string team_label = state.pending ? label(state.team, true) : std::string();
        al::Loaded was = al::career_loaded(state, dropped, mode == SWOFTY_CAREER_MY_TEAM, saved);
        if (was == al::Loaded::building)
            swofty::log("[myteam] adopt: the career being created loaded; the adoption of %s is kept", team_label.c_str());
        else if (was != al::Loaded::nothing)
            swofty::log("[myteam] adopt: a career loaded; the adoption of %s is %s", team_label.c_str(),
                        was == al::Loaded::dropped ? "dropped (another career)" : "done");
    }
    SwoftyMyTeamInfo info{};
    info.size = sizeof info;
    if (!armed.load() || team(&info) != SWOFTY_ASSET_OK)
        return;
    bool created = (info.flags & SWOFTY_MY_TEAM_EXISTING) && created_team_present();
    if (created)
        swofty::log("[myteam] world: %s is a real team, but a created team still races in this career (a New Team career that "
                    "moved to it), so the My Team world stays",
                    info.team_label);
    if (info.flags & SWOFTY_MY_TEAM_EXISTING) {
        latch_kit(info);
        if (!created)
            trim_world(career::ui::loaded_setup_component(), info.team_label);
        catch_up_at_load(live::entity(), al::team_key(info.team_stat) | info.team_kind);
    }
    log_economy(live::entity(), al::team_key(info.team_stat) | info.team_kind, "at load");
}

bool editor_route(const std::string &route)
{
    static constexpr const char *EDITORS[] = {"team_colours", "team_badge", "team_wear", "car_area"};
    bool editor = false;
    for (const char *e : EDITORS)
        editor |= route == e;
    SwoftyMyTeamInfo info{};
    info.size = sizeof info;
    if (!editor || !armed.load() || team(&info) != SWOFTY_ASSET_OK || !(info.flags & SWOFTY_MY_TEAM_EXISTING))
        return false;
    std::string name = info.team_name[0] ? info.team_name : info.team_label;
    int rc = runtime::popup_show(name, name + " races in its own livery, colours and badge, which a real team cannot change.",
                                 "swofty.core");
    swofty::log("[myteam] %s is a real team: route '%s' (a created team's editor) is refused%s", info.team_label, route.c_str(),
                rc == SWOFTY_ASSET_OK ? " with a popup" : "");
    return true;
}

void hub_entered()
{
    close_waiver("Team HQ opened");
    SwoftyMyTeamInfo info{};
    info.size = sizeof info;
    if (armed.load() && team(&info) == SWOFTY_ASSET_OK && (info.flags & SWOFTY_MY_TEAM_EXISTING))
        latch_kit(info);
}

void career_unloaded()
{
    close_waiver("the career unloaded");
    kit_latched = false;
    catch_up_team = 0;
    std::lock_guard<std::mutex> g(lock);
    if (state.pending && !state.path.empty()) {
        swofty::log("[myteam] adopt: the career built with %s unloaded; the adoption is done", label(state.team, true).c_str());
        state = {};
    }
    uint64_t n = 1;
    if (trimmed.list && mem::read(trimmed.list + LAYER_COUNT, n) && n == 0)
        *reinterpret_cast<uint64_t *>(trimmed.list + LAYER_COUNT) = trimmed.count;
    trimmed = {0, 0};
}

int adopt(SwoftyText request_json)
{
    if (!armed.load())
        return SWOFTY_ASSET_UNAVAILABLE;
    json::Value v;
    if (!request_json.data || !json::parse(std::string(request_json.data, request_json.size), v) || v.type != json::Value::Obj)
        return SWOFTY_ASSET_INVALID;
    auto ref = [](const json::Value &x) { return x.type == json::Value::Num ? std::to_string(x.num()) : x.str(); };
    int t = resolve(ref(v["team"]), true);
    std::string mate = ref(v["teammate"]), own = ref(v["driver"]);
    int m = mate.empty() ? -1 : resolve(mate, false), dr = own.empty() ? -1 : resolve(own, false);
    if (t < 0 || (!mate.empty() && m < 0) || (!own.empty() && dr < 0))
        return SWOFTY_ASSET_INVALID;
    void *w = wz::running_wizard();
    uint32_t option = w ? wz::choice_logic::held_choice(wz::bytes(w, wz::OPTIONS)) : 0;
    if (!option) {
        swofty::log("[myteam] adopt: %s is refused: no My Team wizard holds a wizard choice's pick",
                    label(uint32_t(t), true).c_str());
        return SWOFTY_ASSET_LATE;
    }
    std::lock_guard<std::mutex> g(lock);
    state = {};
    dropped = {};
    state.pending = true;
    state.team = uint32_t(t);
    state.teammate = m < 0 ? al::NONE : uint32_t(m);
    state.driver = dr < 0 ? al::NONE : uint32_t(dr);
    state.group = wizard_group();
    state.wizard = reinterpret_cast<uintptr_t>(w);
    state.option = option;
    swofty::log("[myteam] adopt: %s (team %d) for the %s career being created (wizard option 0x%x), teammate %s, driver %s",
                label(uint32_t(t), true).c_str(), t, state.group.empty() ? "next" : state.group.c_str(), unsigned(option),
                m < 0 ? "-" : label(uint32_t(m), false).c_str(), dr < 0 ? "-" : label(uint32_t(dr), false).c_str());
    return SWOFTY_ASSET_OK;
}

int adoption(char *json, size_t cap, size_t *len)
{
    Adoption a;
    {
        std::lock_guard<std::mutex> g(lock);
        a = state;
    }
    std::string out;
    if (a.pending) {
        out = al::adoption_json(
            a.team, label(a.team, true), a.teammate, a.teammate == al::NONE ? std::string() : label(a.teammate, false), a.group,
            a.applied ? "applied" : "pending", a.driver, a.driver == al::NONE ? std::string() : label(a.driver, false));
    } else {
        SwoftyMyTeamInfo info{};
        info.size = sizeof info;
        if (team(&info) != SWOFTY_ASSET_OK || !(info.flags & SWOFTY_MY_TEAM_EXISTING))
            return SWOFTY_ASSET_LATE;
        out = al::adoption_json(info.team_stat, info.team_label, al::NONE, "", info.data_group, "loaded");
    }
    if (len)
        *len = out.size();
    if (!json || cap < out.size() + 1)
        return SWOFTY_TOO_SMALL;
    std::memcpy(json, out.c_str(), out.size() + 1);
    return SWOFTY_ASSET_OK;
}

int clear_adoption()
{
    std::lock_guard<std::mutex> g(lock);
    if (state.pending)
        swofty::log("[myteam] adopt: %s adoption cleared", label(state.team, true).c_str());
    state = {};
    dropped = {};
    return SWOFTY_ASSET_OK;
}

}
