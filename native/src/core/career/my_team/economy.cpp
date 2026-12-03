#include "core/career/my_team/economy.hpp"
#include "core/career/my_team/economy_logic.hpp"
#include "core/career/my_team/my_team.hpp"
#include "core/career/ops/entrants.hpp"
#include "core/runtime/flow_thread.hpp"

#include "core/runtime/runtime.hpp"

#include <swofty/game.hpp>
#include <swofty/mem.hpp>

#include <atomic>
#include <cmath>
#include <cstring>
#include <mutex>
#include <string>
#include <unordered_map>
#include <vector>

// The ECON block of SwoftyMyTeam: the player team's cash, resource points, facilities, renown, sponsors and cost cap,
// read from the career components (economy_logic.hpp has the layouts) and written the game's way, as the Career Mode
// Editor proved them (economy.cpp, facilities.cpp, 0.4.11).
//
// The player is the career's one human entrant (EntrantRecord.ordinal_flags bit 0x10000000), the row the bank, the
// sponsors and the RP generation key the team by (0x140c67520, 0x1410f4270, 0x141229e00); its team_stat_id is the
// packed team key. Components come from the entity's registry get (career library). Cash, facilities, renown,
// sponsors and the cost cap exist only in My Team (CareerBank, MyTeamFacilities, MyTeamRF, CareerSponsors, CostCap);
// resource points exist in both modes.
//
// Writes:
// - cash: BankTransactionMessage (vt_Career_BankTransactionMessage) posted on the bus, type eMyTeamReward (27), flow 0
//   (today), check_funds 0, category 1 (team cash). The bank's handler (0x140c68310) applies it synchronously
//   (0x140c635c0 -> 0x140c679d0 -> 0x140c66c30): the balance saturates at INT32_MAX, the history gets a record, income
//   goes into the budget pools and the "transaction applied" message refreshes Team HQ. eMyTeamReward is outside the
//   owner-perk income multiplier (mask 0xc208040 in 0x140c635c0), so the amount lands exactly.
// - resource points: Career_Adjust_RpTeamWallet (per-team wallets, My Team) or Career_Adjust_RpDriverWallet (per-driver
//   wallets, Driver Career) on ResourcePointsComponent+0x528 / +0x4b8, the calls the game's award handlers end in
//   (0x14122a070, 0x141229e00, 0x141229f40): add, clamp at 0, leave a locked (unlimited) wallet alone, post
//   resource_points_adjusted_message for the UI. Career_Get_RpWallet on +0x4a8 reads it back.
// - renown: RenownAwardedMessage (vt_Career_RenownAwardedMessage) {team, f32 amount}, the message the game's renown
//   awards post; Career_TeamRenown_ApplyRenownDelta (0x140f98cb0) applies it.
// - facilities: Career_Complete_PerkTreeNode, the daily pass's completion (state 1 -> 2, the claim-rewards slot applies
//   the reward set and posts MessageFacilityUpgradeComplete, children unlock), after setting days_remaining to 0 (and
//   purchased for a node not under construction, as Career_Complete_FacilityStartNode does). A refused completion
//   restores both fields.
// - sponsor loyalty: SponsorLoyaltyXpMessage (vt_Career_SponsorLoyaltyXpMessage) {team, amount, reason}; the handler
//   (0x141106870) credits the first active primary sponsor.
//
// Every call runs on the game's flow thread (SWOFTY_ASSET_LATE elsewhere).
namespace career::my_team {

using namespace econ;

namespace {

namespace g = swofty::game;
namespace live = career::ops::live;
namespace mem = swofty::mem;

static_assert(offsetof(g::CareerBankComponent, team_accounts_begin) == BANK_ACCOUNTS);
static_assert(sizeof(g::BankAccount) == BANK_ACCOUNT_SIZE && offsetof(g::BankAccount, subs_begin) == ACCOUNT_SUBS &&
              offsetof(g::BankAccount, key) == ACCOUNT_KEY);
static_assert(sizeof(g::BankSubAccount) == SUB_SIZE && offsetof(g::BankSubAccount, category) == SUB_CATEGORY &&
              offsetof(g::BankSubAccount, balance) == SUB_BALANCE && offsetof(g::BankSubAccount, minimum) == SUB_MINIMUM &&
              offsetof(g::BankSubAccount, history_begin) == SUB_HISTORY);
static_assert(sizeof(g::BankTransaction) == TX_SIZE && offsetof(g::BankTransaction, amount) == TX_AMOUNT &&
              offsetof(g::BankTransaction, time) == TX_TIME);
static_assert(offsetof(g::ResourcePointsComponent, wallet_entity) == RP_WALLET_ENTITY &&
              offsetof(g::ResourcePointsComponent, wallet_mode) == RP_WALLET_MODE &&
              offsetof(g::ResourcePointsComponent, driver_wallets) == RP_DRIVER_WALLETS &&
              offsetof(g::ResourcePointsComponent, team_wallets) == RP_TEAM_WALLETS);
static_assert(offsetof(g::TeamRenownData, points) == RENOWN_POINTS && offsetof(g::TeamRenownData, config) == RENOWN_CONFIG &&
              offsetof(g::RenownConfig, tiers_begin) == RENOWN_TIERS);
static_assert(offsetof(g::MyTeamFacilitiesComponent, team_slots) == FAC_SLOTS &&
              offsetof(g::MyTeamFacilitiesComponent, team_ctrl) == FAC_CTRL &&
              offsetof(g::MyTeamFacilitiesComponent, team_count) == FAC_COUNT &&
              offsetof(g::FacilityTeamEntry, data) == FAC_ENTRY_DATA);
static_assert(offsetof(g::FacilityTeamData, facilities_begin) == FAC_DATA_LIST &&
              offsetof(g::FacilityTeamData, team_key) == FAC_DATA_TEAM);
static_assert(sizeof(g::MyTeamFacility) == FAC_OBJECT_SIZE && offsetof(g::MyTeamFacility, tree) == FAC_TREE &&
              offsetof(g::MyTeamFacility, workforce_cap) == FAC_WORKFORCE &&
              offsetof(g::MyTeamFacility, workforce_cap_set) == FAC_WORKFORCE_SET &&
              offsetof(g::MyTeamFacility, highest_phase_seen) == FAC_HIGHEST &&
              offsetof(g::FacilityPerkTree, nodes_begin) == TREE_NODES);
static_assert(sizeof(g::FacilityNode) == NODE_SIZE && offsetof(g::FacilityNode, state) == NODE_STATE &&
              offsetof(g::FacilityNode, stat_id) == NODE_STAT && offsetof(g::FacilityNode, children_begin) == NODE_CHILDREN &&
              offsetof(g::FacilityNode, phase) == NODE_PHASE && offsetof(g::FacilityNode, cost) == NODE_COST &&
              offsetof(g::FacilityNode, name_loc_tag) == NODE_NAME && offsetof(g::FacilityNode, days_to_complete) == NODE_DAYS &&
              offsetof(g::FacilityNode, days_remaining) == NODE_DAYS_LEFT &&
              offsetof(g::FacilityNode, purchased) == NODE_PURCHASED && offsetof(g::FacilityNode, seen_completed) == NODE_SEEN &&
              offsetof(g::FacilityNode, ui_level) == 0xdc && offsetof(g::FacilityNode, ui_max_level) == 0xe0);
static_assert(offsetof(g::CareerSponsorsComponent, teams_begin) == SPONSOR_TEAMS &&
              offsetof(g::SponsorTeamRecord, team) == SPONSOR_TEAM_KEY &&
              offsetof(g::SponsorTeamRecord, sponsors_begin) == SPONSOR_LIST);
static_assert(sizeof(g::SponsorEntry) == SPONSOR_SIZE && offsetof(g::SponsorEntry, name) == SPONSOR_NAME &&
              offsetof(g::SponsorEntry, stat_id) == SPONSOR_STAT && offsetof(g::SponsorEntry, levels_begin) == SPONSOR_LEVELS &&
              offsetof(g::SponsorEntry, slot) == SPONSOR_SLOT && offsetof(g::SponsorEntry, loyalty_xp) == SPONSOR_XP &&
              offsetof(g::SponsorEntry, active) == SPONSOR_ACTIVE);
static_assert(sizeof(g::SponsorLoyaltyLevel) == LEVEL_SIZE && offsetof(g::SponsorLoyaltyLevel, xp_threshold) == LEVEL_THRESHOLD);
static_assert(offsetof(g::CostCapComponent, team_slots) == COSTCAP_SLOTS &&
              offsetof(g::CostCapComponent, team_ctrl) == COSTCAP_CTRL &&
              offsetof(g::CostCapTeam, season_slots) == COSTCAP_TEAM_SEASONS &&
              offsetof(g::CostCapSeason, cached_expenses) == SEASON_EXPENSES &&
              offsetof(g::CostCapSeason, cost_cap) == SEASON_CAP &&
              offsetof(g::CostCapSeason, cached_modifier) == SEASON_MODIFIER);

constexpr const char *BANK = "k_Career_CareerBankComponentDesc";
constexpr const char *RP = "k_Career_ResourcePointsComponentDesc";
constexpr const char *RF = "k_Career_MyTeamRFComponentDesc";
constexpr const char *FACILITIES = "k_Career_MyTeamFacilitiesComponentDesc";
constexpr const char *SPONSORS = "k_Career_CareerSponsorsComponentDesc";
constexpr const char *COST_CAP = "k_Career_CostCapComponentDesc";
constexpr uintptr_t REGISTRY_SEASON_SLOT = 0xf8;
constexpr size_t CTRL_FREE_SLOT = 1;

bool real_read(uint64_t at, void *out, size_t n, void *)
{
    if (!at || !mem::readable(uintptr_t(at), n))
        return false;
    std::memcpy(out, reinterpret_cast<const void *>(uintptr_t(at)), n);
    return true;
}

constexpr Mem M{real_read, nullptr};

struct Player {
    uintptr_t e = 0;
    uint32_t driver = 0, team = 0;
};

struct Fail {
    int code = SWOFTY_ASSET_OK;
    std::string why;
    bool set(int c, std::string w)
    {
        code = c;
        why = std::move(w);
        return false;
    }
};

bool player(Player &p, Fail &f)
{
    if (!runtime::on_flow_thread())
        return f.set(SWOFTY_ASSET_LATE, "called off the game's flow thread");
    p.e = live::entity();
    if (!p.e)
        return f.set(SWOFTY_ASSET_LATE, "no career is loaded");
    std::vector<live::Row> rows;
    if (!live::entrant_rows(p.e, rows))
        return f.set(SWOFTY_ASSET_LATE, "the career's entrants do not read");
    int humans = 0;
    for (auto &r : rows)
        if (live::human(r.rec)) {
            ++humans;
            p.driver = live::driver_of(r.rec);
            p.team = r.rec.team_stat_id;
        }
    if (humans != 1)
        return f.set(SWOFTY_ASSET_LATE, std::to_string(humans) + " human entrants");
    return true;
}

uintptr_t my_team_component(const char *desc, const char *what, Fail &f)
{
    if (!live::bind(desc)) {
        f.set(SWOFTY_ASSET_UNAVAILABLE, std::string(desc) + " is not resolved on this build");
        return 0;
    }
    uintptr_t c = live::component(desc);
    if (!c)
        f.set(SWOFTY_ASSET_UNAVAILABLE, std::string("the career has no ") + what + " (My Team only)");
    return c;
}

bool needs(std::initializer_list<const char *> ids, Fail &f)
{
    live::Needs n;
    if (n.ok(ids))
        return true;
    return f.set(SWOFTY_ASSET_UNAVAILABLE, "binding(s) not resolved: " + n.missing);
}

int done(const char *op, const Fail &f)
{
    static std::mutex lock;
    static std::unordered_map<std::string, std::string> last;
    if (f.code != SWOFTY_ASSET_OK) {
        std::lock_guard<std::mutex> l(lock);
        std::string &was = last[op];
        if (was != f.why)
            swofty::log("[my-team] %s: %s (result %d; logged once until the reason changes)", op, f.why.c_str(), f.code);
        was = f.why;
    }
    return f.code;
}

bool post(void *msg, Fail &f)
{
    int r = live::post(msg);
    if (r == SWOFTY_ASSET_OK)
        return true;
    return f.set(r == SWOFTY_ASSET_UNAVAILABLE ? SWOFTY_ASSET_UNAVAILABLE : SWOFTY_ASSET_LATE,
                 "the game's message bus is not active");
}

struct Cash {
    Player p;
    uintptr_t bank = 0;
    Account acct;
};

bool cash_ready(Cash &c, Fail &f)
{
    if (!player(c.p, f))
        return false;
    c.bank = my_team_component(BANK, "CareerBankComponent", f);
    if (!c.bank)
        return false;
    if (!bank_account(M, c.bank, c.p.team, c.acct))
        return f.set(SWOFTY_ASSET_LATE, "no bank account for the player's team");
    return true;
}

struct Rp {
    Player p;
    uintptr_t comp = 0;
    uint8_t mode = 0;
    uint32_t key = 0;
};

bool rp_ready(Rp &x, Fail &f)
{
    if (!player(x.p, f) || !needs({RP, "Career_Get_RpWallet"}, f))
        return false;
    x.comp = live::component(RP);
    if (!x.comp || !mem::readable(x.comp + RP_TEAM_WALLETS, RP_WALLET_STORE_BYTES))
        return f.set(SWOFTY_ASSET_LATE, "the career has no readable ResourcePointsComponent");
    uintptr_t wallet_entity = M.val<uint64_t>(x.comp + RP_WALLET_ENTITY);
    if (!mem::object_like(wallet_entity))
        return f.set(SWOFTY_ASSET_LATE, "the RP wallets are not bound");
    x.mode = M.val<uint8_t>(x.comp + RP_WALLET_MODE);
    if (x.mode > 1)
        return f.set(SWOFTY_ASSET_UNAVAILABLE, "RP wallet mode " + std::to_string(x.mode));
    x.key = x.mode == 1 ? x.p.team : x.p.driver;
    if (x.mode == 1 && wallet_entity != x.p.e) {
        std::vector<live::Row> rows;
        if (live::entrant_rows(wallet_entity, rows))
            for (auto &r : rows)
                if (live::same_key(live::driver_of(r.rec), x.p.driver) && !live::none(r.rec.team_stat_id))
                    x.key = r.rec.team_stat_id;
    }
    return true;
}

struct Wallet {
    int64_t value = 0;
    bool unlimited = false;
};

Wallet wallet(const Rp &x)
{
    auto fn = reinterpret_cast<g::Career_Get_RpWallet_t *>(live::bind("Career_Get_RpWallet"));
    uint64_t out = 0;
    fn(reinterpret_cast<void *>(x.comp + RP_WALLET_ENTITY), &out, x.p.driver);
    Wallet w;
    w.value = int32_t(uint32_t(out));
    w.unlimited = ((out >> 32) & 0xff) != 0;
    return w;
}

void release_weak(uintptr_t cb)
{
    g::NeSharedCtrl ctrl{};
    if (!cb || !mem::read(cb, ctrl))
        return;
    auto *weak = reinterpret_cast<volatile int32_t *>(cb + offsetof(g::NeSharedCtrl, weak));
    if (__atomic_sub_fetch(weak, 1, __ATOMIC_ACQ_REL) != 0)
        return;
    uintptr_t vt = reinterpret_cast<uintptr_t>(ctrl.vtable), fn = 0;
    if (mem::in_image(vt) && mem::read(vt + CTRL_FREE_SLOT * sizeof(void *), fn) && mem::in_image(fn))
        reinterpret_cast<void (*)(uintptr_t)>(fn)(cb);
}

struct RenownRead {
    Player p;
    uintptr_t rf = 0;
    Renown r;
};

bool renown_read(RenownRead &x, Fail &f)
{
    if (!player(x.p, f))
        return false;
    x.rf = my_team_component(RF, "MyTeamRFComponent", f);
    if (!x.rf || !needs({"Career_Get_TeamRenownData"}, f))
        return false;
    auto fn = reinterpret_cast<g::Career_Get_TeamRenownData_t *>(live::bind("Career_Get_TeamRenownData"));
    uintptr_t weak[2] = {0, 0};
    fn(reinterpret_cast<void *>(x.rf), weak, x.p.team);
    g::NeSharedCtrl ctrl{};
    bool ok = weak[0] && weak[1] && mem::read(weak[1], ctrl) && ctrl.strong > 0 && read_renown(M, weak[0], x.r);
    release_weak(weak[1]);
    if (!ok)
        return f.set(SWOFTY_ASSET_LATE, "no renown data for the player's team");
    return true;
}

struct Facilities {
    Player p;
    uintptr_t comp = 0;
    std::vector<TeamFacilities> teams;
};

bool facilities_read(Facilities &x, Fail &f)
{
    if (!player(x.p, f))
        return false;
    x.comp = my_team_component(FACILITIES, "MyTeamFacilitiesComponent", f);
    if (!x.comp || !needs({"vt_Career_FacilityNode"}, f))
        return false;
    std::string why;
    if (!read_facilities(M, x.comp, live::bind("vt_Career_FacilityNode"), x.p.team, true, x.teams, why))
        return f.set(SWOFTY_ASSET_LATE, why);
    return true;
}

TeamFacilities *player_facilities(Facilities &x)
{
    for (auto &t : x.teams)
        if (t.player)
            return &t;
    return nullptr;
}

struct Sponsors {
    Player p;
    uintptr_t comp = 0;
    std::vector<Sponsor> list;
};

bool sponsors_read(Sponsors &x, Fail &f)
{
    if (!player(x.p, f))
        return false;
    x.comp = my_team_component(SPONSORS, "CareerSponsorsComponent", f);
    if (!x.comp)
        return false;
    if (!read_sponsors(M, x.comp, x.p.team, x.list))
        return f.set(SWOFTY_ASSET_LATE, "no sponsor record for the player's team");
    return true;
}

int32_t current_season(uintptr_t e)
{
    uintptr_t reg = e + offsetof(g::CareerEntity, component_registry), vt = 0, fn = 0;
    if (!mem::read(reg, vt) || !mem::in_image(vt) || !mem::read(vt + REGISTRY_SEASON_SLOT, fn) || !mem::in_image(fn))
        return -1;
    return reinterpret_cast<int32_t (*)(uintptr_t)>(fn)(reg);
}

const char *tx_name(uint8_t t) { return t < TX_NAME_COUNT ? TX_NAMES[t] : "unknown"; }

bool node_writable(const Node &n)
{
    return live::writable(n.at + NODE_DAYS_LEFT, 4) && live::writable(n.at + NODE_PURCHASED, 1) &&
           live::writable(n.at + NODE_SEEN, 1);
}

bool complete_node(const Node &n, bool purchase, bool seen)
{
    if (!node_writable(n))
        return false;
    auto *node = reinterpret_cast<g::FacilityNode *>(n.at);
    auto fn = reinterpret_cast<g::Career_Complete_PerkTreeNode_t *>(live::bind("Career_Complete_PerkTreeNode"));
    int32_t days = node->days_remaining;
    uint8_t bought = node->purchased;
    if (purchase && !bought)
        node->purchased = 1;
    node->days_remaining = 0;
    bool ok = fn(node) != 0 && node->state == NODE_COMPLETE;
    if (!ok) {
        node->days_remaining = days;
        node->purchased = bought;
        return false;
    }
    if (seen)
        node->seen_completed = 1;
    return true;
}

void log_node(const char *op, uint32_t team, const Facility &f, const Node &n, bool ok)
{
    swofty::log("[my-team] %s team 0x%08x %s node %u \"%s\" phase %d: %s -> %s", op, team, facility_name(f.type), n.stat,
                n.name.c_str(), n.phase, n.status(), ok ? "built" : "refused (fields restored)");
}

}

int cash(int64_t *balance)
{
    Fail f;
    Cash c;
    if (!cash_ready(c, f))
        return done("cash", f);
    if (balance)
        *balance = c.acct.balance();
    return SWOFTY_ASSET_OK;
}

int add_cash(int64_t amount)
{
    Fail f;
    if (amount == 0 || amount < -CASH_MAX - 1 || amount > CASH_MAX) {
        f.set(SWOFTY_ASSET_INVALID, "amount must be a non-zero 32-bit integer");
        return done("add_cash", f);
    }
    Cash c;
    if (!cash_ready(c, f) || !needs({"vt_Career_BankTransactionMessage"}, f))
        return done("add_cash", f);
    if (c.acct.cash_subs() != 1) {
        f.set(SWOFTY_ASSET_LATE, std::to_string(c.acct.cash_subs()) + " team cash sub-accounts");
        return done("add_cash", f);
    }
    int64_t before = c.acct.balance();
    int64_t target = std::clamp<int64_t>(before + amount, 0, CASH_MAX);
    int64_t delta = target - before;
    if (delta == 0) {
        swofty::log("[my-team] add_cash team 0x%08x %+lld: %lld already at the limit", c.p.team, (long long)amount,
                    (long long)before);
        return SWOFTY_ASSET_OK;
    }
    g::BankTransactionMessage m{};
    m.vtable = reinterpret_cast<void **>(live::bind("vt_Career_BankTransactionMessage"));
    m.account = bank_account_id(c.p.team);
    m.type = TX_MY_TEAM_REWARD;
    m.amount = int32_t(delta);
    m.flow = 0;
    m.check_funds = 0;
    m.category = CATEGORY_TEAM_CASH;
    if (!post(&m, f))
        return done("add_cash", f);
    Account now;
    int64_t after = bank_account(M, c.bank, c.p.team, now) ? now.balance() : before;
    swofty::log("[my-team] add_cash team 0x%08x %lld -> %lld (BankTransactionMessage my_team_reward %+lld)", c.p.team,
                (long long)before, (long long)after, (long long)delta);
    if (after != target) {
        f.set(SWOFTY_REFUSED, "the bank holds " + std::to_string(after) + ", wanted " + std::to_string(target));
        return done("add_cash", f);
    }
    return SWOFTY_ASSET_OK;
}

int resource_points(int64_t *points)
{
    Fail f;
    Rp x;
    if (!rp_ready(x, f))
        return done("resource_points", f);
    Wallet w = wallet(x);
    if (points)
        *points = w.value;
    return SWOFTY_ASSET_OK;
}

int add_resource_points(int64_t amount)
{
    Fail f;
    if (amount == 0 || amount < -RP_MAX || amount > RP_MAX) {
        f.set(SWOFTY_ASSET_INVALID, "amount must be non-zero, -999999..999999");
        return done("add_resource_points", f);
    }
    Rp x;
    if (!rp_ready(x, f))
        return done("add_resource_points", f);
    const char *adjust = x.mode == 1 ? "Career_Adjust_RpTeamWallet" : "Career_Adjust_RpDriverWallet";
    if (!needs({adjust}, f))
        return done("add_resource_points", f);
    Wallet before = wallet(x);
    if (before.unlimited) {
        f.set(SWOFTY_REFUSED, "the game flags this RP wallet as unlimited");
        return done("add_resource_points", f);
    }
    int64_t target = std::clamp<int64_t>(before.value + amount, 0, RP_MAX);
    int64_t delta = target - before.value;
    if (delta == 0)
        return SWOFTY_ASSET_OK;
    auto fn = reinterpret_cast<g::Career_Adjust_RpTeamWallet_t *>(live::bind(adjust));
    size_t store = x.mode == 1 ? RP_TEAM_WALLETS : RP_DRIVER_WALLETS;
    fn(reinterpret_cast<void *>(x.comp + store), x.key, int32_t(delta));
    Wallet after = wallet(x);
    swofty::log("[my-team] add_resource_points %s 0x%08x %lld -> %lld (%s %+lld)", x.mode == 1 ? "team" : "driver", x.key,
                (long long)before.value, (long long)after.value, adjust, (long long)delta);
    if (after.value != target) {
        f.set(SWOFTY_REFUSED, "the wallet holds " + std::to_string(after.value) + ", wanted " + std::to_string(target));
        return done("add_resource_points", f);
    }
    return SWOFTY_ASSET_OK;
}

int renown(double *points, int32_t *level)
{
    Fail f;
    RenownRead x;
    if (!renown_read(x, f))
        return done("renown", f);
    if (points)
        *points = x.r.points;
    if (level)
        *level = x.r.level;
    return SWOFTY_ASSET_OK;
}

int add_renown(double delta)
{
    Fail f;
    if (!std::isfinite(delta) || delta == 0 || std::fabs(delta) > RENOWN_MAX) {
        f.set(SWOFTY_ASSET_INVALID, "delta must be non-zero, -100000..100000");
        return done("add_renown", f);
    }
    RenownRead before;
    if (!renown_read(before, f) || !needs({"vt_Career_RenownAwardedMessage"}, f))
        return done("add_renown", f);
    double target = std::clamp(before.r.points + delta, 0.0, RENOWN_MAX);
    double d = target - before.r.points;
    if (std::fabs(d) < 0.0005)
        return SWOFTY_ASSET_OK;
    g::RenownAwardedMessage m{};
    m.vtable = reinterpret_cast<void **>(live::bind("vt_Career_RenownAwardedMessage"));
    m.team = before.p.team;
    m.amount = float(d);
    if (!post(&m, f))
        return done("add_renown", f);
    RenownRead after;
    Fail ignore;
    bool ok = renown_read(after, ignore);
    swofty::log("[my-team] add_renown team 0x%08x %.2f (level %d) -> %.2f (level %d) (RenownAwardedMessage %+.2f)", before.p.team,
                before.r.points, before.r.level, ok ? after.r.points : -1.0, ok ? after.r.level : -1, d);
    if (!ok || std::fabs(after.r.points - target) > 0.05) {
        f.set(SWOFTY_REFUSED, "renown is " + std::to_string(after.r.points) + ", wanted " + std::to_string(target));
        return done("add_renown", f);
    }
    return SWOFTY_ASSET_OK;
}

int facilities(char *json, size_t cap, size_t *len)
{
    Fail f;
    Facilities x;
    if (!facilities_read(x, f))
        return done("facilities", f);
    return fits(facilities_json(x.teams, true), json, cap, len) ? int(SWOFTY_ASSET_OK) : int(SWOFTY_TOO_SMALL);
}

int set_facility(SwoftyText request)
{
    Fail f;
    FacilityRequest req;
    std::string why;
    if (!parse_facility_request(request.data ? std::string(request.data, request.size) : std::string(), req, why)) {
        f.set(SWOFTY_ASSET_INVALID, why);
        return done("set_facility", f);
    }
    Facilities x;
    if (!facilities_read(x, f) || !needs({"Career_Complete_PerkTreeNode"}, f))
        return done("set_facility", f);
    TeamFacilities *t = player_facilities(x);
    if (!t) {
        f.set(SWOFTY_ASSET_LATE, "the player's team has no facilities");
        return done("set_facility", f);
    }
    size_t completed = 0, refused = 0;
    if (req.phase) {
        auto find = [&](TeamFacilities *tt) -> Facility * {
            for (auto &ff : tt->facilities)
                if (ff.type == req.type)
                    return &ff;
            return nullptr;
        };
        Facility *fac = find(t);
        if (!fac) {
            f.set(SWOFTY_ASSET_INVALID, std::string("the team has no ") + facility_name(req.type) + " facility");
            return done("set_facility", f);
        }
        int from = fac->phase();
        if (from > req.phase) {
            f.set(SWOFTY_REFUSED, std::string(facility_name(req.type)) + " is at Phase " + std::to_string(from) +
                                      "; built upgrades cannot be taken down");
            return done("set_facility", f);
        }
        for (int pass = 0; pass < int(MAX_NODES) && fac->phase() < req.phase; ++pass) {
            size_t moved = 0;
            for (size_t i : phase_pass(*fac, req.phase)) {
                Node &n = fac->nodes[i];
                bool ok = complete_node(n, true, !n.purchased);
                log_node("set_facility", t->team, *fac, n, ok);
                if (ok)
                    ++completed, ++moved;
                else
                    ++refused;
            }
            if (!moved)
                break;
            Facilities again;
            Fail ignore;
            if (!facilities_read(again, ignore) || !player_facilities(again))
                break;
            x = std::move(again);
            t = player_facilities(x);
            fac = find(t);
            if (!fac)
                break;
        }
        int now = fac ? fac->phase() : 0;
        swofty::log("[my-team] set_facility team 0x%08x %s phase %d: %zu node(s) built, %zu refused, Phase %d -> %d, "
                    "workforce cap %lld",
                    t->team, facility_name(req.type), req.phase, completed, refused, from, now,
                    fac ? (long long)fac->capacity() : -1LL);
        if (now < req.phase) {
            f.set(SWOFTY_REFUSED, std::string(facility_name(req.type)) + " reached Phase " + std::to_string(now));
            return done("set_facility", f);
        }
        return SWOFTY_ASSET_OK;
    }
    if (req.level) {
        Facility *fac = nullptr;
        for (auto &ff : t->facilities)
            if (ff.type == req.type)
                fac = &ff;
        if (!fac) {
            f.set(SWOFTY_ASSET_INVALID, std::string("the team has no ") + facility_name(req.type) + " facility");
            return done("set_facility", f);
        }
        for (int pass = 0; pass < MAX_LEVEL * 4; ++pass) {
            size_t moved = 0;
            for (size_t i : level_pass(*fac, req.level)) {
                Node &n = fac->nodes[i];
                bool ok = complete_node(n, true, !n.purchased);
                log_node("set_facility", t->team, *fac, n, ok);
                if (ok)
                    ++completed, ++moved;
                else
                    ++refused;
            }
            if (!moved)
                break;
            Facilities again;
            Fail ignore;
            if (!facilities_read(again, ignore) || !player_facilities(again))
                break;
            x = std::move(again);
            t = player_facilities(x);
            fac = nullptr;
            for (auto &ff : t->facilities)
                if (ff.type == req.type)
                    fac = &ff;
            if (!fac)
                break;
        }
        int now = fac ? fac->level() : 0;
        swofty::log("[my-team] set_facility team 0x%08x %s level %d: %zu node(s) built, %zu refused, level now %d", t->team,
                    facility_name(req.type), req.level, completed, refused, now);
        if (now < req.level) {
            f.set(SWOFTY_REFUSED, std::string(facility_name(req.type)) + " reached level " + std::to_string(now));
            return done("set_facility", f);
        }
        return SWOFTY_ASSET_OK;
    }
    size_t tried = 0;
    for (auto &fac : t->facilities) {
        if (req.type >= 0 && fac.type != req.type)
            continue;
        for (auto &n : fac.nodes) {
            if (req.node >= 0 && n.stat != uint32_t(req.node))
                continue;
            bool available = n.code() == 1;
            if (!n.building() && !(req.node >= 0 && available))
                continue;
            ++tried;
            bool ok = complete_node(n, available, available);
            log_node("set_facility", t->team, fac, n, ok);
            if (ok)
                ++completed;
            else
                ++refused;
        }
    }
    swofty::log("[my-team] set_facility team 0x%08x complete: %zu of %zu build(s) finished", t->team, completed, tried);
    if (!tried) {
        f.set(SWOFTY_ASSET_INVALID, req.node >= 0 ? "no such node to build" : "nothing is building");
        return done("set_facility", f);
    }
    if (refused) {
        f.set(SWOFTY_REFUSED, std::to_string(refused) + " build(s) refused by the game");
        return done("set_facility", f);
    }
    return SWOFTY_ASSET_OK;
}

int add_sponsor_loyalty(int32_t amount, uint32_t reason)
{
    Fail f;
    if (amount < 1 || amount > 100000 || reason >= uint32_t(SPONSOR_REASONS)) {
        f.set(SWOFTY_ASSET_INVALID, "amount is 1..100000 and reason 0..5");
        return done("add_sponsor_loyalty", f);
    }
    Sponsors before;
    if (!sponsors_read(before, f) || !needs({"vt_Career_SponsorLoyaltyXpMessage"}, f))
        return done("add_sponsor_loyalty", f);
    const Sponsor *pb = primary_sponsor(before.list);
    if (!pb) {
        f.set(SWOFTY_ASSET_LATE, "the team has no active primary sponsor");
        return done("add_sponsor_loyalty", f);
    }
    g::SponsorLoyaltyXpMessage m{};
    m.vtable = reinterpret_cast<void **>(live::bind("vt_Career_SponsorLoyaltyXpMessage"));
    m.team = before.p.team;
    m.amount = amount;
    m.reason = uint8_t(reason);
    if (!post(&m, f))
        return done("add_sponsor_loyalty", f);
    Sponsors after;
    Fail ignore;
    sponsors_read(after, ignore);
    const Sponsor *pa = primary_sponsor(after.list);
    swofty::log("[my-team] add_sponsor_loyalty team 0x%08x sponsor %u \"%s\" %d (level %d) -> %d (level %d) (+%d reason %u)",
                before.p.team, pb->id, pb->name.c_str(), pb->loyalty, pb->level, pa ? pa->loyalty : -1, pa ? pa->level : -1,
                amount, reason);
    if (!pa || (pa->loyalty <= pb->loyalty && (pb->max_loyalty == 0 || pb->loyalty < pb->max_loyalty))) {
        f.set(SWOFTY_REFUSED, "the sponsor's loyalty did not move");
        return done("add_sponsor_loyalty", f);
    }
    return SWOFTY_ASSET_OK;
}

int snapshot(char *json, size_t cap, size_t *len)
{
    Fail f;
    Player p;
    if (!player(p, f))
        return done("snapshot", f);
    bool my_team = live::bind(BANK) && live::component(BANK);
    Json w;
    w.begin_object();
    w.key("mode").str(my_team ? "my_team" : "driver_career");
    team_fields(w, p.team);
    w.key("driver").integer(p.driver >> 16);
    w.key("cash");
    Cash c;
    Fail cf;
    if (cash_ready(c, cf)) {
        w.begin_object();
        w.key("balance").integer(c.acct.balance());
        w.key("accounts").begin_array();
        for (auto &s : c.acct.subs) {
            w.begin_object();
            w.key("category").integer(s.category);
            w.key("balance").integer(s.balance);
            w.key("minimum").integer(s.minimum);
            w.end_object();
        }
        w.end_array();
        w.key("history").begin_array();
        if (const Sub *cs = c.acct.cash_sub())
            for (auto &t : history(M, *cs)) {
                w.begin_object();
                w.key("type").str(tx_name(t.type));
                w.key("amount").integer(t.amount);
                w.key("day").integer(t.day);
                w.end_object();
            }
        w.end_array();
        w.end_object();
    } else {
        w.null();
    }
    w.key("resource_points");
    Rp x;
    Fail rf;
    if (rp_ready(x, rf)) {
        Wallet v = wallet(x);
        w.begin_object();
        w.key("points").integer(v.value);
        w.key("per").str(x.mode == 1 ? "team" : "driver");
        w.key("unlimited").boolean(v.unlimited);
        w.end_object();
    } else {
        w.null();
    }
    w.key("renown");
    RenownRead r;
    Fail nf;
    if (renown_read(r, nf)) {
        w.begin_object();
        w.key("points").num(r.r.points);
        w.key("level").integer(r.r.level);
        w.key("tiers").begin_array();
        for (uint32_t t : r.r.tiers)
            w.integer(t);
        w.end_array();
        w.end_object();
    } else {
        w.null();
    }
    w.key("facilities");
    Facilities fx;
    Fail ff;
    const TeamFacilities *mine = facilities_read(fx, ff) ? player_facilities(fx) : nullptr;
    if (mine)
        phases_json(w, *mine);
    else
        w.null();
    w.key("facility_levels");
    if (mine)
        levels_json(w, *mine);
    else
        w.null();
    w.key("sponsors");
    Sponsors sp;
    Fail sf;
    if (sponsors_read(sp, sf)) {
        const Sponsor *prim = primary_sponsor(sp.list);
        w.begin_object();
        w.key("primary").integer(prim ? prim->id : -1);
        w.key("list").begin_array();
        for (auto &s : sp.list) {
            w.begin_object();
            w.key("sponsor").integer(s.id);
            w.key("name").str(s.name);
            w.key("active").boolean(s.active);
            w.key("slot").integer(s.slot);
            w.key("loyalty").integer(s.loyalty);
            w.key("level").integer(s.level);
            w.key("max_loyalty").integer(s.max_loyalty);
            w.end_object();
        }
        w.end_array();
        w.end_object();
    } else {
        w.null();
    }
    w.key("cost_cap");
    std::vector<Season> seasons;
    bool found = false;
    uintptr_t cc = my_team ? live::component(COST_CAP) : 0;
    if (cc && live::bind(COST_CAP) && read_cost_cap(M, cc, p.team, seasons, found) && found) {
        int32_t now = current_season(p.e);
        w.begin_object();
        w.key("season").integer(now);
        w.key("seasons").begin_array();
        for (auto &s : seasons) {
            w.begin_object();
            w.key("season").integer(s.id);
            w.key("expenses").integer(s.expenses);
            w.key("cost_cap").integer(s.cap);
            w.key("modifier").num(s.modifier);
            w.end_object();
        }
        w.end_array();
        w.end_object();
    } else {
        w.null();
    }
    w.end_object();
    return fits(w.text(), json, cap, len) ? int(SWOFTY_ASSET_OK) : int(SWOFTY_TOO_SMALL);
}

namespace {

const char *result_name(int r)
{
    switch (r) {
    case SWOFTY_ASSET_OK:
        return "ok";
    case SWOFTY_ASSET_LATE:
        return "late";
    case SWOFTY_ASSET_UNAVAILABLE:
        return "unavailable";
    case SWOFTY_ASSET_INVALID:
        return "invalid";
    case SWOFTY_REFUSED:
        return "refused";
    default:
        return "failed";
    }
}

bool text_call(int (*fn)(char *, size_t, size_t *), std::string &out, std::string &why)
{
    size_t len = 0;
    int r = fn(nullptr, 0, &len);
    if (r == SWOFTY_TOO_SMALL) {
        std::string buf(len + 1, '\0');
        r = fn(buf.data(), buf.size(), &len);
        if (r == SWOFTY_ASSET_OK) {
            out = buf.c_str();
            return true;
        }
    }
    why = std::string("my_team: ") + result_name(r);
    return false;
}

}

namespace {

void hub_probe(const SwoftyEvent *ev, void *)
{
    if (!ev || ev->a != 1)
        return;
    static std::atomic<uint32_t> calls{0};
    uint32_t n = ++calls;
    bool flow = runtime::on_flow_thread();
    int64_t c = 0, rp = 0;
    double pts = 0;
    int32_t lv = 0;
    int rc = cash(&c), rr = resource_points(&rp), rn = renown(&pts, &lv);
    std::string fj, sj, why;
    bool fo = text_call(facilities, fj, why), so = text_call(snapshot, sj, why);
    int late = (rc == SWOFTY_ASSET_LATE) + (rr == SWOFTY_ASSET_LATE) + (rn == SWOFTY_ASSET_LATE) + !fo + !so;
    swofty::log("[my-team] career.hub probe %u: on the flow thread %s; cash %s %lld, resource_points %s %lld, renown %s "
                "%.0f (level %d), facilities %s, snapshot %s; %d of 5 calls not ok",
                n, flow ? "yes" : "no", result_name(rc), (long long)c, result_name(rr), (long long)rp, result_name(rn), pts, lv,
                fo ? "ok" : "failed", so ? "ok" : "failed", late);
}

}

void econ_test_arm()
{
    const SwoftyEvents *ev = runtime::events_table();
    uint32_t token = 0;
    int r = ev && ev->subscribe ? ev->subscribe(SWOFTY_EVENT_CAREER_HUB, hub_probe, nullptr, &token) : SWOFTY_ASSET_UNAVAILABLE;
    swofty::log("[my-team] test run: career.hub probe subscribed (result %d, token %u)", r, token);
}

bool econ_test_read(const std::string &path, std::string &out, std::string &why)
{
    std::string p = path.substr(std::string("my_team.").size());
    if (p == "snapshot")
        return text_call(snapshot, out, why);
    if (p == "facilities")
        return text_call(facilities, out, why);
    int r = SWOFTY_ASSET_INVALID;
    Json w;
    if (p == "cash" || p == "resource_points") {
        int64_t v = 0;
        r = p == "cash" ? cash(&v) : resource_points(&v);
        w.begin_object().key("value").integer(v).key("type").str("i64").end_object();
    } else if (p == "renown") {
        double v = 0;
        int32_t lv = 0;
        r = renown(&v, &lv);
        w.begin_object().key("value").num(v).key("level").integer(lv).key("type").str("f64").end_object();
    } else {
        why = "my_team reads snapshot, cash, resource_points, renown and facilities";
        return false;
    }
    if (r != SWOFTY_ASSET_OK) {
        why = std::string("my_team: ") + result_name(r);
        return false;
    }
    out = w.text();
    return true;
}

bool econ_test_set(const std::string &path, double number, const std::string &text, std::string &out, std::string &why)
{
    std::string p = path.substr(std::string("my_team.").size());
    int r = SWOFTY_ASSET_INVALID;
    if (p == "add_cash")
        r = add_cash(int64_t(number));
    else if (p == "add_resource_points")
        r = add_resource_points(int64_t(number));
    else if (p == "add_renown")
        r = add_renown(number);
    else if (p == "set_facility")
        r = set_facility(SwoftyText{text.data(), text.size()});
    else if (p == "add_sponsor_loyalty") {
        json::Value j;
        bool obj = json::parse(text, j) && j.type == json::Value::Obj;
        r = add_sponsor_loyalty(int32_t(obj ? j["amount"].num(0) : int64_t(number)), uint32_t(obj ? j["reason"].num(0) : 0));
    } else {
        why = "my_team sets add_cash, add_resource_points, add_renown, add_sponsor_loyalty (a number, or {\"amount\", "
              "\"reason\"}) and set_facility (a JSON string)";
        return false;
    }
    if (r != SWOFTY_ASSET_OK) {
        why = std::string("my_team: ") + result_name(r);
        return false;
    }
    return text_call(snapshot, out, why);
}

}
