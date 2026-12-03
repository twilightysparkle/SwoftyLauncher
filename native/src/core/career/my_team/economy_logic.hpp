#pragma once

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

#include "core/career/walk.hpp"
#include "core/runtime/json.hpp"

// The My Team economy as the game holds it, read through a read callback so the walks run on fake memory in the host
// test (native/test/my_team_economy_test.cpp). economy.cpp checks every offset here against the KB structs
// (swofty::game) and makes the game calls.
//
// Bank (CareerBankComponent +0x298..+0x2a0): BankAccount (0x30) per team, keyed by the packed team key at +0x28
// (u8 kind | u16 team stat id << 16), with BankSubAccounts (0x1b0) at +0x10..+0x18: category +0xc (1 = team cash),
// balance +0x10, minimum +0x14, history +0x40..+0x48 of BankTransaction (0x14: type, amount +4, time +0xc in minutes).
// Career_Get_BankTeamBalance, the cash on the player card, is the sum of the sub-account balances as an i32. A cash
// write posts BankTransactionMessage with the u16 bank account id (kind << 14 | team stat id), the game's own posters'
// layout (0x140d6b750, 0x1411243c0, 0x140f898c0).
//
// Facilities (MyTeamFacilitiesComponent +0x2b8 slots, +0x2c0 one control byte per slot, +0x2c8 count): FacilityTeamEntry
// +0x8 -> FacilityTeamData (facilities +0x10..+0x18 as {object, control} pairs, packed team key +0x28) -> MyTeamFacility
// (type +0 0 engineering / 1 personnel / 2 corporate, perk tree +0x8, team key +0x18, career +0x20, workforce cap
// override +0x50 when +0x54, workforce attribute name +0x88, phase thresholds +0x110..+0x118 u32, base workforce +0x148,
// highest phase seen +0x1d8) -> FacilityPerkTree (nodes +0x8..+0x10, pairs) -> FacilityNode (vt_Career_FacilityNode;
// state +0x8 0 locked / 1 unlocked / 2 complete, stat id +0xc, children +0x20..+0x28, phase +0x40, cost +0x80, name tag
// +0x88, workforce increase +0xa4, days +0xa8, days left +0xac, purchased +0xb0, seen +0xb3). A facility's level is the
// highest phase among its completed nodes; a node is building while unlocked and purchased.
// Team HQ's numbers (Career_Format_FacilityPhaseCapacityText 0x14197ee60): the workforce cap is the base workforce plus
// the workforce increase of every completed node (Career_Sum_FacilityNodesCompleted_A4), the Phase is how many
// thresholds the cap reaches, and the next Phase unlocks at the first threshold above it. The workforce in use is the
// team attribute the facility names (Career_Calc_WorkforceUsageForTeam 0x140f88ed0): career +0x2c8..+0x2d0 holds 0x30
// byte team entries (key byte +0, key high half +2, attributes +0x20, control +0x28), the attributes hold {instance,
// control} pairs at +0x28..+0x30, an instance's definition is at +0 (name +0, min f32 +0xc, max f32 +0x10, has min +0x14,
// has max +0x15) and its value is the f32 at +0x7c, clamped.
//
// Renown (TeamRenownData from Career_Get_TeamRenownData): points f32 +0x4, RenownConfig +0x18 whose tiers +0x8..+0x10
// are u32 thresholds; the level counts the thresholds the points reach.
//
// Sponsors (CareerSponsorsComponent +0x298..+0x2a0): SponsorTeamRecord (0x88, team +0x8, sponsors +0x18..+0x20) ->
// SponsorEntry (0x160: name +0x10, stat id u16 +0x28, loyalty levels +0x98..+0xa0 of 0x78 with the xp threshold at +4,
// slot +0xd8 (0 primary), loyalty xp +0x114, active +0x158). The loyalty handler (0x141106870) picks the first active
// entry in slot 0.
//
// Cost cap (CostCapComponent +0x2d8 slots, +0x2e0 control bytes): CostCapTeam {u16 bank account +0, seasons +0x30
// slots, +0x38 control} -> CostCapSeason {season id +0, expenses +0x8, cap +0xc, modifier f32 +0x10}. In the game's flat
// map the slot array ends where its control bytes start, one byte per slot, 0 empty.
namespace career::my_team::econ {

using walk::array;
using walk::c_string;
using walk::fits;
using walk::Json;
using walk::live_ctrl;
using walk::Mem;
using walk::Read;

constexpr uint32_t NO_KEY = 0x3fff0000u;

constexpr size_t BANK_ACCOUNTS = 0x298, BANK_ACCOUNT_SIZE = 0x30, ACCOUNT_SUBS = 0x10, ACCOUNT_KEY = 0x28;
constexpr size_t SUB_SIZE = 0x1b0, SUB_CATEGORY = 0xc, SUB_BALANCE = 0x10, SUB_MINIMUM = 0x14, SUB_HISTORY = 0x40;
constexpr size_t TX_SIZE = 0x14, TX_TYPE = 0x0, TX_AMOUNT = 0x4, TX_TIME = 0xc;
constexpr size_t RP_WALLET_ENTITY = 0x4a8, RP_WALLET_MODE = 0x4b0, RP_DRIVER_WALLETS = 0x4b8, RP_TEAM_WALLETS = 0x528;
constexpr size_t RP_WALLET_STORE_BYTES = 0x78;
constexpr size_t RENOWN_POINTS = 0x4, RENOWN_CONFIG = 0x18, RENOWN_TIERS = 0x8;
constexpr size_t FAC_SLOTS = 0x2b8, FAC_CTRL = 0x2c0, FAC_COUNT = 0x2c8, FAC_ENTRY_DATA = 0x8;
constexpr size_t FAC_DATA_LIST = 0x10, FAC_DATA_TEAM = 0x28;
constexpr size_t FAC_TYPE = 0x0, FAC_TREE = 0x8, FAC_KEY = 0x18, FAC_CAREER = 0x20, FAC_WORKFORCE = 0x50,
                 FAC_WORKFORCE_SET = 0x54, FAC_ATTRIBUTE = 0x88, FAC_THRESHOLDS = 0x110, FAC_BASE_WORKFORCE = 0x148,
                 FAC_HIGHEST = 0x1d8;
constexpr size_t CAREER_TEAM_ATTRS = 0x2c8, TEAM_ATTRS_SIZE = 0x30, TEAM_ATTRS_OBJ = 0x20, TEAM_ATTRS_CTRL = 0x28;
constexpr size_t ATTRS_LIST = 0x28, ATTR_VALUE = 0x7c, ATTR_DEF_MIN = 0xc, ATTR_DEF_MAX = 0x10, ATTR_DEF_HAS_MIN = 0x14,
                 ATTR_DEF_HAS_MAX = 0x15;
constexpr size_t MAX_TEAM_ATTRS = 1024, MAX_ATTRS = 4096, MAX_PHASES = 16;
constexpr size_t FAC_OBJECT_SIZE = 0x1f8, TREE_NODES = 0x8;
constexpr size_t NODE_STATE = 0x8, NODE_STAT = 0xc, NODE_CHILDREN = 0x20, NODE_PHASE = 0x40, NODE_COST = 0x80, NODE_NAME = 0x88,
                 NODE_WORKFORCE = 0xa4, NODE_DAYS = 0xa8, NODE_DAYS_LEFT = 0xac, NODE_PURCHASED = 0xb0, NODE_SEEN = 0xb3,
                 NODE_SIZE = 0xe8;
constexpr size_t SPONSOR_TEAMS = 0x298, SPONSOR_TEAM_SIZE = 0x88, SPONSOR_TEAM_KEY = 0x8, SPONSOR_LIST = 0x18;
constexpr size_t SPONSOR_SIZE = 0x160, SPONSOR_NAME = 0x10, SPONSOR_STAT = 0x28, SPONSOR_LEVELS = 0x98, SPONSOR_SLOT = 0xd8,
                 SPONSOR_XP = 0x114, SPONSOR_ACTIVE = 0x158;
constexpr size_t LEVEL_SIZE = 0x78, LEVEL_THRESHOLD = 0x4;
constexpr size_t COSTCAP_SLOTS = 0x2d8, COSTCAP_CTRL = 0x2e0, COSTCAP_TEAM_SEASONS = 0x30;
constexpr size_t SEASON_EXPENSES = 0x8, SEASON_CAP = 0xc, SEASON_MODIFIER = 0x10;

constexpr size_t PAIR = 16, CTRL_USES = 0x8;
constexpr size_t MAX_ACCOUNTS = 256, MAX_SUBS = 64, MAX_HISTORY = 1u << 20, HISTORY_SHOWN = 20;
constexpr size_t MAX_BUCKETS = 4096, MAX_FACILITIES = 16, MAX_NODES = 512, MAX_DEPTH = 32;
constexpr size_t MAX_SPONSOR_TEAMS = 256, MAX_SPONSORS = 64, MAX_LEVELS = 64, MAX_TIERS = 64, MAX_MAP_SLOTS = 1u << 14;
constexpr uint32_t MINUTES_PER_DAY = 1440;

constexpr uint8_t CATEGORY_TEAM_CASH = 1;
constexpr uint8_t TX_DEBUG = 8, TX_MY_TEAM_REWARD = 27;
constexpr uint8_t NODE_LOCKED = 0, NODE_UNLOCKED = 1, NODE_COMPLETE = 2;
constexpr int MAX_LEVEL = 4;
constexpr int64_t CASH_MAX = 2147483647, RP_MAX = 999999;
constexpr double RENOWN_MAX = 100000.0;
constexpr int SPONSOR_REASONS = 6;

inline const char *const TX_NAMES[] = {
    "none",
    "season_prize",
    "corporate_facility_income",
    "sponsor_signing_bonus",
    "primary_sponsor_payment",
    "secondary_sponsor_payment",
    "damage_refund",
    "activity_income",
    "debug",
    "engine_deal",
    "personal_development",
    "facility_running_cost",
    "facility_upgrade_engineering",
    "facility_upgrade_personnel",
    "facility_upgrade_corporate",
    "facility_onboarding_gift",
    "driver_signing_bonus",
    "driver_salary",
    "driver_clause_penalty",
    "activity_cost",
    "driver_contract_negotiation",
    "initial_cash",
    "primary_sponsor_objectives",
    "invitational_reward",
    "secondary_sponsor_objectives",
    "department_event",
    "entry_status_bonus",
    "my_team_reward",
    "upgrade_development",
    "sponsor_press_payout",
    "facility_upgrade",
};
constexpr size_t TX_NAME_COUNT = sizeof TX_NAMES / sizeof TX_NAMES[0];

inline const char *const FACILITY_NAMES[] = {"engineering", "personnel", "corporate"};

inline const char *facility_name(unsigned type) { return type < 3 ? FACILITY_NAMES[type] : "other"; }

inline bool same_key(uint32_t a, uint32_t b) { return ((a ^ b) & 0xffff00ffu) == 0; }

inline uint16_t bank_account_id(uint32_t team) { return uint16_t(((team & 0x3u) << 14) | ((team >> 16) & 0x3fffu)); }

struct Tx {
    uint8_t type = 0;
    int32_t amount = 0;
    uint32_t day = 0;
};

struct Sub {
    uint8_t category = 0;
    int32_t balance = 0, minimum = 0;
    uint64_t history = 0;
    size_t history_count = 0;
};

struct Account {
    uint64_t at = 0;
    uint32_t key = 0;
    std::vector<Sub> subs;

    int64_t balance() const
    {
        int64_t sum = 0;
        for (auto &s : subs)
            sum += s.balance;
        return int32_t(uint32_t(sum));
    }
    size_t cash_subs() const
    {
        size_t n = 0;
        for (auto &s : subs)
            n += s.category == CATEGORY_TEAM_CASH;
        return n;
    }
    const Sub *cash_sub() const
    {
        for (auto &s : subs)
            if (s.category == CATEGORY_TEAM_CASH)
                return &s;
        return nullptr;
    }
};

inline bool bank_account(const Mem &m, uint64_t bank, uint32_t team, Account &out)
{
    uint64_t b = 0;
    size_t n = 0;
    if (!array(m, bank + BANK_ACCOUNTS, BANK_ACCOUNT_SIZE, MAX_ACCOUNTS, b, n))
        return false;
    for (size_t i = 0; i < n; ++i) {
        uint64_t a = b + i * BANK_ACCOUNT_SIZE;
        uint32_t key = 0;
        if (!m.get(a + ACCOUNT_KEY, key))
            return false;
        if (!same_key(key, team))
            continue;
        uint64_t sb = 0;
        size_t ns = 0;
        if (!array(m, a + ACCOUNT_SUBS, SUB_SIZE, MAX_SUBS, sb, ns))
            return false;
        out = Account{};
        out.at = a;
        out.key = key;
        for (size_t k = 0; k < ns; ++k) {
            uint64_t s = sb + k * SUB_SIZE;
            Sub x;
            if (!m.get(s + SUB_CATEGORY, x.category) || !m.get(s + SUB_BALANCE, x.balance) || !m.get(s + SUB_MINIMUM, x.minimum))
                return false;
            if (!array(m, s + SUB_HISTORY, TX_SIZE, MAX_HISTORY, x.history, x.history_count))
                x.history = 0, x.history_count = 0;
            out.subs.push_back(x);
        }
        return true;
    }
    return false;
}

inline std::vector<Tx> history(const Mem &m, const Sub &s, size_t last = HISTORY_SHOWN)
{
    std::vector<Tx> out;
    size_t from = s.history_count > last ? s.history_count - last : 0;
    for (size_t i = from; i < s.history_count; ++i) {
        uint64_t t = s.history + i * TX_SIZE;
        Tx x;
        uint32_t time = 0;
        if (!m.get(t + TX_TYPE, x.type) || !m.get(t + TX_AMOUNT, x.amount) || !m.get(t + TX_TIME, time))
            break;
        x.day = time / MINUTES_PER_DAY;
        out.push_back(x);
    }
    return out;
}

struct Node {
    uint64_t at = 0;
    uint8_t state = 0;
    uint32_t stat = 0;
    int32_t phase = 0, cost = 0, days = 0, days_left = 0, ui_level = 0, ui_max = 0, workforce = 0;
    uint8_t purchased = 0;
    std::string name;

    bool building() const { return state == NODE_UNLOCKED && purchased; }
    int code() const { return state == NODE_COMPLETE ? 3 : state == NODE_LOCKED ? 0 : purchased ? 2 : 1; }
    const char *status() const
    {
        static const char *const k[] = {"locked", "available", "building", "built"};
        return k[code()];
    }
};

struct Facility {
    uint64_t at = 0;
    uint8_t type = 0;
    int32_t workforce_cap = 0, highest_phase = 0, base_workforce = 0;
    bool workforce_set = false, has_used = false;
    double workforce_used = 0;
    std::vector<uint32_t> thresholds;
    std::vector<Node> nodes;

    int level() const
    {
        int lv = 0;
        for (auto &n : nodes)
            if (n.state == NODE_COMPLETE)
                lv = std::max(lv, int(n.phase));
        return lv;
    }
    int64_t capacity() const
    {
        int64_t c = base_workforce;
        for (auto &n : nodes)
            if (n.state == NODE_COMPLETE)
                c += n.workforce;
        return c;
    }
    int phase_at(int64_t cap) const
    {
        int p = 0;
        for (uint32_t t : thresholds) {
            if (cap < int64_t(t))
                break;
            ++p;
        }
        return p;
    }
    int phase() const { return phase_at(capacity()); }
    int64_t next_phase_at() const
    {
        size_t p = size_t(phase());
        return p < thresholds.size() ? int64_t(thresholds[p]) : -1;
    }
};

struct TeamFacilities {
    uint32_t team = 0;
    bool player = false;
    std::vector<Facility> facilities;

    const Facility *find(int type) const
    {
        for (auto &f : facilities)
            if (f.type == type)
                return &f;
        return nullptr;
    }
};

inline bool read_node(const Mem &m, uint64_t at, Node &n)
{
    n.at = at;
    uint64_t name = 0;
    if (!m.get(at + NODE_STATE, n.state) || !m.get(at + NODE_STAT, n.stat) || !m.get(at + NODE_PHASE, n.phase) ||
        !m.get(at + NODE_COST, n.cost) || !m.get(at + NODE_DAYS, n.days) || !m.get(at + NODE_DAYS_LEFT, n.days_left) ||
        !m.get(at + NODE_PURCHASED, n.purchased))
        return false;
    m.get(at + NODE_WORKFORCE, n.workforce);
    m.get(at + 0xdc, n.ui_level);
    m.get(at + 0xe0, n.ui_max);
    if (m.get(at + NODE_NAME, name))
        n.name = c_string(m, name);
    return true;
}

inline void collect_nodes(const Mem &m, uint64_t list, uint64_t node_vtable, int depth, std::vector<Node> &out)
{
    uint64_t b = 0;
    size_t n = 0;
    if (depth > int(MAX_DEPTH) || !array(m, list, PAIR, MAX_NODES, b, n))
        return;
    for (size_t i = 0; i < n && out.size() < MAX_NODES; ++i) {
        uint64_t obj = 0, ctrl = 0, vt = 0;
        if (!m.get(b + i * PAIR, obj) || !m.get(b + i * PAIR + 8, ctrl) || !obj || !live_ctrl(m, ctrl) || !m.get(obj, vt) ||
            vt != node_vtable)
            continue;
        if (std::any_of(out.begin(), out.end(), [&](const Node &x) { return x.at == obj; }))
            continue;
        Node node;
        if (!read_node(m, obj, node))
            continue;
        out.push_back(node);
        collect_nodes(m, obj + NODE_CHILDREN, node_vtable, depth + 1, out);
    }
}

inline bool workforce_used(const Mem &m, uint64_t fac, double &out)
{
    uint64_t career = 0, name_at = 0, b = 0;
    uint32_t key = 0;
    size_t n = 0;
    if (!m.get(fac + FAC_CAREER, career) || !m.get(fac + FAC_KEY, key) || !m.get(fac + FAC_ATTRIBUTE, name_at) || !name_at ||
        !array(m, career + CAREER_TEAM_ATTRS, TEAM_ATTRS_SIZE, MAX_TEAM_ATTRS, b, n))
        return false;
    std::string name = c_string(m, name_at);
    if (name.empty())
        return false;
    for (size_t i = 0; i < n; ++i) {
        uint64_t e = b + i * TEAM_ATTRS_SIZE, attrs = 0, ctrl = 0, ab = 0;
        uint8_t lo = 0;
        uint16_t hi = 0;
        if (!m.get(e, lo) || !m.get(e + 2, hi) || lo != uint8_t(key) || hi != uint16_t(key >> 16))
            continue;
        size_t an = 0;
        if (!m.get(e + TEAM_ATTRS_OBJ, attrs) || !m.get(e + TEAM_ATTRS_CTRL, ctrl) || !attrs || !live_ctrl(m, ctrl) ||
            !array(m, attrs + ATTRS_LIST, PAIR, MAX_ATTRS, ab, an))
            return false;
        for (size_t k = 0; k < an; ++k) {
            uint64_t inst = 0, def = 0, def_name = 0;
            if (!m.get(ab + k * PAIR, inst) || !inst || !m.get(inst, def) || !def || !m.get(def, def_name) ||
                c_string(m, def_name) != name)
                continue;
            float v = 0, mn = 0, mx = 0;
            uint8_t has_min = 0, has_max = 0;
            if (!m.get(inst + ATTR_VALUE, v))
                return false;
            m.get(def + ATTR_DEF_HAS_MIN, has_min);
            m.get(def + ATTR_DEF_HAS_MAX, has_max);
            if (has_max && m.get(def + ATTR_DEF_MAX, mx))
                v = std::min(v, mx);
            if (has_min && m.get(def + ATTR_DEF_MIN, mn))
                v = std::max(v, mn);
            out = v;
            return true;
        }
        return false;
    }
    return false;
}

inline bool read_facilities(const Mem &m, uint64_t comp, uint64_t node_vtable, uint32_t player, bool have_player,
                            std::vector<TeamFacilities> &out, std::string &why)
{
    out.clear();
    uint64_t slots = 0, ctrl = 0, count = 0;
    if (!m.get(comp + FAC_SLOTS, slots) || !m.get(comp + FAC_CTRL, ctrl) || !m.get(comp + FAC_COUNT, count)) {
        why = "the facilities component does not read";
        return false;
    }
    if (!slots || ctrl <= slots || (ctrl - slots) % 8 || (ctrl - slots) / 8 > MAX_BUCKETS) {
        why = count ? "the facilities team map is not laid out as expected" : "no facility data";
        return false;
    }
    size_t buckets = size_t((ctrl - slots) / 8), used = 0;
    for (size_t i = 0; i < buckets; ++i) {
        uint8_t c = 0;
        if (!m.get(ctrl + i, c)) {
            why = "the facilities team map does not read";
            return false;
        }
        if (!c)
            continue;
        ++used;
        uint64_t entry = 0, data = 0;
        if (!m.get(slots + i * 8, entry) || !m.get(entry + FAC_ENTRY_DATA, data) || !data)
            continue;
        TeamFacilities t;
        if (!m.get(data + FAC_DATA_TEAM, t.team))
            continue;
        t.player = have_player && same_key(t.team, player);
        uint64_t fb = 0;
        size_t fn = 0;
        if (!array(m, data + FAC_DATA_LIST, PAIR, MAX_FACILITIES, fb, fn))
            continue;
        for (size_t k = 0; k < fn; ++k) {
            uint64_t f = 0, tree = 0;
            if (!m.get(fb + k * PAIR, f) || !f)
                continue;
            Facility fac;
            fac.at = f;
            uint8_t set = 0;
            if (!m.get(f + FAC_TYPE, fac.type))
                continue;
            m.get(f + FAC_WORKFORCE, fac.workforce_cap);
            m.get(f + FAC_WORKFORCE_SET, set);
            fac.workforce_set = set != 0;
            m.get(f + FAC_HIGHEST, fac.highest_phase);
            m.get(f + FAC_BASE_WORKFORCE, fac.base_workforce);
            uint64_t tb = 0;
            size_t tn = 0;
            if (array(m, f + FAC_THRESHOLDS, 4, MAX_PHASES, tb, tn))
                for (size_t q = 0; q < tn; ++q) {
                    uint32_t v = 0;
                    if (!m.get(tb + q * 4, v))
                        break;
                    fac.thresholds.push_back(v);
                }
            fac.has_used = workforce_used(m, f, fac.workforce_used);
            if (m.get(f + FAC_TREE, tree) && tree)
                collect_nodes(m, tree + TREE_NODES, node_vtable, 0, fac.nodes);
            t.facilities.push_back(std::move(fac));
        }
        out.push_back(std::move(t));
    }
    if (used != count) {
        out.clear();
        why = "the facilities team map count does not match";
        return false;
    }
    if (out.size() == 1 && !have_player)
        out[0].player = true;
    return true;
}

struct Sponsor {
    uint16_t id = 0;
    std::string name;
    int32_t loyalty = 0, max_loyalty = 0;
    int level = 0;
    uint8_t slot = 0;
    bool active = false;
};

inline bool read_sponsors(const Mem &m, uint64_t comp, uint32_t team, std::vector<Sponsor> &out)
{
    out.clear();
    uint64_t tb = 0;
    size_t tn = 0;
    if (!array(m, comp + SPONSOR_TEAMS, SPONSOR_TEAM_SIZE, MAX_SPONSOR_TEAMS, tb, tn) || !tb)
        return false;
    for (size_t t = 0; t < tn; ++t) {
        uint64_t rec = tb + t * SPONSOR_TEAM_SIZE;
        uint32_t key = 0;
        if (!m.get(rec + SPONSOR_TEAM_KEY, key) || !same_key(key, team))
            continue;
        uint64_t sb = 0;
        size_t sn = 0;
        if (!array(m, rec + SPONSOR_LIST, SPONSOR_SIZE, MAX_SPONSORS, sb, sn))
            return false;
        for (size_t i = 0; i < sn; ++i) {
            uint64_t e = sb + i * SPONSOR_SIZE;
            Sponsor s;
            uint64_t name = 0;
            uint8_t active = 0;
            if (!m.get(e + SPONSOR_STAT, s.id) || !m.get(e + SPONSOR_XP, s.loyalty) || !m.get(e + SPONSOR_SLOT, s.slot) ||
                !m.get(e + SPONSOR_ACTIVE, active))
                return false;
            s.active = active != 0;
            if (m.get(e + SPONSOR_NAME, name))
                s.name = c_string(m, name);
            uint64_t lb = 0;
            size_t ln = 0;
            if (array(m, e + SPONSOR_LEVELS, LEVEL_SIZE, MAX_LEVELS, lb, ln))
                for (size_t l = 0; l < ln; ++l) {
                    int32_t th = m.val<int32_t>(lb + l * LEVEL_SIZE + LEVEL_THRESHOLD, -1);
                    if (th < 0)
                        continue;
                    s.max_loyalty = std::max(s.max_loyalty, th);
                    s.level += s.loyalty >= th;
                }
            out.push_back(s);
        }
        return true;
    }
    return false;
}

inline const Sponsor *primary_sponsor(const std::vector<Sponsor> &v)
{
    for (auto &s : v)
        if (s.slot == 0 && s.active)
            return &s;
    return nullptr;
}

struct Renown {
    double points = 0;
    int level = 0;
    std::vector<uint32_t> tiers;
};

inline bool read_renown(const Mem &m, uint64_t data, Renown &out)
{
    float pts = 0;
    if (!m.get(data + RENOWN_POINTS, pts) || !std::isfinite(pts))
        return false;
    out = Renown{};
    out.points = pts;
    uint64_t cfg = 0, tb = 0;
    size_t tn = 0;
    if (m.get(data + RENOWN_CONFIG, cfg) && cfg && array(m, cfg + RENOWN_TIERS, 4, MAX_TIERS, tb, tn))
        for (size_t i = 0; i < tn; ++i) {
            uint32_t v = 0;
            if (!m.get(tb + i * 4, v))
                break;
            out.tiers.push_back(v);
            out.level += out.points >= double(v);
        }
    return true;
}

struct Season {
    int32_t id = 0, expenses = 0, cap = 0;
    float modifier = 0;
};

template <class F> bool map_each(const Mem &m, uint64_t slots_field, uint64_t ctrl_field, F &&f)
{
    uint64_t lo = 0, hi = 0;
    if (!m.get(slots_field, lo) || !m.get(ctrl_field, hi))
        return false;
    if (!lo || hi < lo || (hi - lo) % 8 || (hi - lo) / 8 > MAX_MAP_SLOTS)
        return false;
    size_t n = size_t((hi - lo) / 8);
    for (size_t i = 0; i < n; ++i) {
        uint8_t c = 0;
        uint64_t node = 0;
        if (!m.get(hi + i, c))
            return false;
        if (c && m.get(lo + i * 8, node) && node && f(node))
            return true;
    }
    return true;
}

inline bool read_cost_cap(const Mem &m, uint64_t comp, uint32_t team, std::vector<Season> &out, bool &found)
{
    out.clear();
    found = false;
    uint16_t want = bank_account_id(team);
    uint64_t team_node = 0;
    if (!map_each(m, comp + COSTCAP_SLOTS, comp + COSTCAP_CTRL, [&](uint64_t node) {
            if (m.val<uint16_t>(node) != want)
                return false;
            team_node = node;
            return true;
        }))
        return false;
    if (!team_node)
        return true;
    found = true;
    map_each(m, team_node + COSTCAP_TEAM_SEASONS, team_node + COSTCAP_TEAM_SEASONS + 8, [&](uint64_t node) {
        Season s;
        if (m.get(node, s.id) && m.get(node + SEASON_EXPENSES, s.expenses) && m.get(node + SEASON_CAP, s.cap) &&
            m.get(node + SEASON_MODIFIER, s.modifier) && s.id >= 0 && s.id < 1000 && std::isfinite(s.modifier) &&
            s.modifier >= 0 && s.modifier <= 100)
            out.push_back(s);
        return out.size() >= 64;
    });
    std::sort(out.begin(), out.end(), [](const Season &a, const Season &b) { return a.id < b.id; });
    return true;
}

inline void team_fields(Json &w, uint32_t key)
{
    w.key("team").integer(key >> 16);
    w.key("team_kind").integer(key & 0xff);
}

inline void facility_json(Json &w, const Facility &f, bool nodes)
{
    unsigned built = 0, available = 0;
    for (auto &n : f.nodes) {
        built += n.code() == 3;
        available += n.code() == 1;
    }
    w.begin_object();
    w.key("facility").str(facility_name(f.type));
    w.key("phase").integer(f.phase());
    w.key("workforce").begin_object();
    if (f.has_used)
        w.key("used").integer(int64_t(std::lround(f.workforce_used)));
    else
        w.key("used").null();
    w.key("cap").integer(f.capacity());
    w.end_object();
    int64_t next = f.next_phase_at();
    if (next >= 0)
        w.key("next_phase_at").integer(next);
    w.key("level").integer(f.level());
    w.key("highest_phase_seen").integer(f.highest_phase);
    if (f.workforce_set)
        w.key("workforce_cap_override").integer(f.workforce_cap);
    w.key("nodes_total").integer(int64_t(f.nodes.size()));
    w.key("nodes_built").integer(built);
    w.key("nodes_available").integer(available);
    w.key("building").begin_array();
    for (auto &n : f.nodes)
        if (n.building()) {
            w.begin_object();
            w.key("node").integer(n.stat);
            w.key("name").str(n.name);
            w.key("days").integer(n.days);
            w.key("days_left").integer(n.days_left);
            w.end_object();
        }
    w.end_array();
    if (nodes) {
        w.key("nodes").begin_array();
        for (auto &n : f.nodes) {
            w.begin_object();
            w.key("node").integer(n.stat);
            w.key("name").str(n.name);
            w.key("status").str(n.status());
            w.key("phase").integer(n.phase);
            w.key("workforce").integer(n.workforce);
            w.key("cost").integer(n.cost);
            w.key("days").integer(n.days);
            if (n.building())
                w.key("days_left").integer(n.days_left);
            w.end_object();
        }
        w.end_array();
    }
    w.end_object();
}

inline void levels_json(Json &w, const TeamFacilities &t)
{
    w.begin_object();
    for (auto &f : t.facilities)
        w.key(facility_name(f.type)).integer(f.level());
    w.end_object();
}

inline void phases_json(Json &w, const TeamFacilities &t)
{
    w.begin_object();
    for (auto &f : t.facilities)
        w.key(facility_name(f.type)).integer(f.phase());
    w.end_object();
}

inline std::string facilities_json(const std::vector<TeamFacilities> &teams, bool nodes)
{
    Json w;
    const TeamFacilities *mine = nullptr;
    for (auto &t : teams)
        if (t.player)
            mine = &t;
    w.begin_object();
    if (mine)
        team_fields(w, mine->team);
    w.key("facilities").begin_array();
    if (mine)
        for (auto &f : mine->facilities)
            facility_json(w, f, nodes);
    w.end_array();
    w.key("teams").begin_array();
    for (auto &t : teams) {
        w.begin_object();
        team_fields(w, t.team);
        w.key("player").boolean(t.player);
        w.key("phases");
        phases_json(w, t);
        w.key("levels");
        levels_json(w, t);
        w.end_object();
    }
    w.end_array();
    w.end_object();
    return w.text();
}

// set_facility's request: {"facility": "engineering"|"personnel"|"corporate"|0..2, "phase": 1..} builds that facility's
// upgrades a player could buy, lowest phase first, until Team HQ shows that Phase; "level": 1..4 instead completes every
// node up to that node phase; {"complete": true} finishes what is building (in "facility", or in every facility without
// it), {"node": stat id} with "complete" finishes that one node.
struct FacilityRequest {
    int type = -1;
    int level = 0;
    int phase = 0;
    bool complete = false;
    int64_t node = -1;
};

inline int facility_type(const json::Value &v)
{
    if (v.type == json::Value::Num)
        return v.n == double(int(v.n)) && v.n >= 0 && v.n <= 2 ? int(v.n) : -2;
    if (v.type == json::Value::Str) {
        for (int t = 0; t < 3; ++t)
            if (v.s == FACILITY_NAMES[t])
                return t;
        return -2;
    }
    return v.type == json::Value::Null ? -1 : -2;
}

inline bool parse_facility_request(const std::string &text, FacilityRequest &r, std::string &why)
{
    json::Value j;
    r = FacilityRequest{};
    if (!json::parse(text, j) || j.type != json::Value::Obj) {
        why = "the request is not a JSON object";
        return false;
    }
    r.type = facility_type(j["facility"]);
    if (r.type == -2) {
        why = "facility is \"engineering\", \"personnel\", \"corporate\" or 0..2";
        return false;
    }
    const json::Value &lv = j["level"], &ph = j["phase"], &done = j["complete"], &node = j["node"];
    if (done.type != json::Value::Null && done.type != json::Value::Bool) {
        why = "complete is true or false";
        return false;
    }
    r.complete = done.type == json::Value::Bool && done.b;
    if (node.type != json::Value::Null) {
        if (node.type != json::Value::Num || node.n != double(int64_t(node.n)) || node.n < 0 || node.n > 4294967295.0) {
            why = "node is a node stat id";
            return false;
        }
        r.node = int64_t(node.n);
    }
    if (lv.type != json::Value::Null) {
        if (lv.type != json::Value::Num || lv.n != double(int(lv.n)) || lv.n < 1 || lv.n > MAX_LEVEL) {
            why = "level is 1.." + std::to_string(MAX_LEVEL);
            return false;
        }
        r.level = int(lv.n);
    }
    if (ph.type != json::Value::Null) {
        if (ph.type != json::Value::Num || ph.n != double(int(ph.n)) || ph.n < 1 || ph.n > int(MAX_PHASES)) {
            why = "phase is 1.." + std::to_string(MAX_PHASES);
            return false;
        }
        r.phase = int(ph.n);
    }
    if (r.level && r.phase) {
        why = "phase and level are separate requests";
        return false;
    }
    if ((r.level || r.phase) && (r.complete || r.node >= 0)) {
        why = std::string(r.phase ? "phase" : "level") + " and complete/node are separate requests";
        return false;
    }
    if ((r.level || r.phase) && r.type < 0) {
        why = std::string(r.phase ? "phase" : "level") + " needs a facility";
        return false;
    }
    if (!r.level && !r.phase && !r.complete) {
        why = "the request needs phase, level or complete";
        return false;
    }
    if (r.node >= 0 && !r.complete) {
        why = "node needs complete";
        return false;
    }
    return true;
}

// The nodes a level request completes in one pass: unlocked nodes at or below the level. Completing one unlocks its
// children, so the caller repeats passes until one completes nothing.
inline std::vector<size_t> level_pass(const Facility &f, int level)
{
    std::vector<size_t> out;
    for (size_t i = 0; i < f.nodes.size(); ++i)
        if (f.nodes[i].state == NODE_UNLOCKED && f.nodes[i].phase <= level)
            out.push_back(i);
    return out;
}

// The nodes a phase request builds next: unlocked nodes a player could buy at the facility's current Phase, lowest node
// phase first, cut once their workforce takes the cap to the requested Phase.
inline std::vector<size_t> phase_pass(const Facility &f, int phase)
{
    std::vector<size_t> c, out;
    int now = f.phase();
    for (size_t i = 0; i < f.nodes.size(); ++i)
        if (f.nodes[i].state == NODE_UNLOCKED && f.nodes[i].phase <= std::max(now, 1))
            c.push_back(i);
    std::stable_sort(c.begin(), c.end(), [&](size_t a, size_t b) { return f.nodes[a].phase < f.nodes[b].phase; });
    int64_t cap = f.capacity();
    for (size_t i : c) {
        if (f.phase_at(cap) >= phase)
            break;
        out.push_back(i);
        cap += f.nodes[i].workforce;
    }
    return out;
}

inline void write_value(Json &w, const json::Value &v)
{
    switch (v.type) {
    case json::Value::Null:
        w.null();
        break;
    case json::Value::Bool:
        w.boolean(v.b);
        break;
    case json::Value::Num:
        v.n == double(int64_t(v.n)) ? (void)w.integer(int64_t(v.n)) : (void)w.num(v.n);
        break;
    case json::Value::Str:
        w.str(v.s);
        break;
    case json::Value::Arr:
        w.begin_array();
        for (auto &x : v.a)
            write_value(w, x);
        w.end_array();
        break;
    case json::Value::Obj:
        w.begin_object();
        for (auto &[k, x] : v.o) {
            w.key(k.c_str());
            write_value(w, x);
        }
        w.end_object();
        break;
    }
}

// The request text the test agent's set passes on: a JSON string as it is, any other value written back as JSON.
inline std::string request_text(const json::Value &v)
{
    if (v.type == json::Value::Str)
        return v.s;
    Json w;
    write_value(w, v);
    return w.text();
}

}
