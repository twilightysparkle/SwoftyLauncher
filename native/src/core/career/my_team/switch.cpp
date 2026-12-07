#include "core/career/my_team/my_team.hpp"

#include "core/career/my_team/offers_logic.hpp"
#include "core/career/my_team/switch_logic.hpp"
#include "core/career/ops/entrants.hpp"
#include "core/career/ops/tables.hpp"
#include "core/career/walk.hpp"
#include "core/hooks/core_events.hpp"
#include "core/runtime/flow_thread.hpp"
#include "core/runtime/json.hpp"
#include "core/runtime/runtime.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstring>
#include <mutex>
#include <string>
#include <vector>

// The Team Principal move (switch_logic.hpp has the layouts and what moves) and the offers popup.
//
// switch_team runs on the game's flow thread in a loaded My Team career: it reads the entrant vector and the two
// components the player's team is keyed on (OwnerSetupComponent, MyTeamFacilitiesComponent), runs the logic over the
// game's own memory and, once it succeeded, does what the game's own team setup does for a team that gets a player:
// - Game_MyTeamTeamAttributeSet_FindOrCreate(MyTeamAttributesComponent, team) gives the team its My Team attributes;
// - the team's sponsor offers the player has unlocked are discovered (Career_Sponsors_Discover, the loop
//   Career_Sponsors_Initialise runs for a new team) and marked seen, so Team HQ lists them without a popup flood.
// Both are best effort: a build that lacks a binding skips the step and the move stands.
//
// With release_old every row left on the old team is released afterwards the way the game releases a driver
// (Career_Set_EntrantData_Thunk with no team), so a slot close finds no row of it. The release is the last step and
// cannot be rolled back; the move itself already stands when a release fails, and the failure is reported.
//
// What a New Team (kind 1) player leaves behind: the created team keeps its two rows (the player's former driver and
// his teammate) and its facilities, owner-less and run by the AI like any other team. The grid keeps its team count,
// the My Team world keeps its garage for it and its R&D tree (trees.user_defined) is bought for by the AI. The core's
// adopted-career recognition (adopt.cpp) tells such a career from an adopted one by that kind 1 team.
//
// The offers popup is the game's confirm popup (popup_confirm, the same one the resume screen uses), so it works with
// any pad and on a headless display. Its two buttons are labelled by lang overrides for the key pair the resume gate
// uses, put back to the resume gate's own text when the popup is answered.
namespace career::my_team {

namespace {

namespace sw = switch_logic;
namespace of = offers_logic;
namespace live = career::ops::live;
namespace mem = swofty::mem;
using career::walk::fits;
using career::walk::Json;

constexpr uint32_t OFFER_SWITCHED = 0, OFFER_DISMISSED = 1, OFFER_FAILED = 2, OFFER_UNAVAILABLE = 3;

constexpr const char *OWNER = "k_Career_OwnerSetupComponentDesc";
constexpr const char *FACILITIES = "k_Career_MyTeamFacilitiesComponentDesc";
constexpr const char *ATTRIBUTES = "k_Career_MyTeamAttributesComponentDesc";
constexpr const char *SPONSORS = "k_Career_CareerSponsorsComponentDesc";
constexpr const char *ATTRIBUTE_SET = "Game_MyTeamTeamAttributeSet_FindOrCreate";
constexpr const char *DISCOVER = "Career_Sponsors_Discover";

constexpr uintptr_t OWNER_MAP_SLOTS = 0x370, OWNER_MAP_CTRL = 0x378, OWNER_MAP_COUNT = 0x380;
constexpr uintptr_t RECORDS_MULT = 0x3c0, RECORDS_SLOTS = 0x3c8, RECORDS_CTRL = 0x3d0, RECORDS_COUNT = 0x3d8,
                    RECORDS_MASK = 0x3e0, RECORDS_DIST = 0x3f0, RECORDS_SHIFT = 0x3f4;
constexpr uintptr_t FAC_SLOTS = 0x2b8, FAC_CTRL = 0x2c0, FAC_COUNT = 0x2c8;
constexpr uintptr_t SPONSOR_TEAMS = 0x298, SPONSOR_TEAMS_END = 0x2a0, SPONSOR_TEAM_KEY = 0x08, SPONSOR_RECORDS = 0x18,
                    SPONSOR_RECORDS_END = 0x20, SPONSOR_RECORD_ID = 0x28, SPONSOR_RECORD_SEEN = 0x128, SPONSOR_OFFERS = 0x520,
                    SPONSOR_OFFERS_END = 0x528, SPONSOR_DEF_ID = 0x28, SPONSOR_DEF_LOCKED = 0x110;
constexpr size_t SPONSOR_TEAM = 0x88, SPONSOR_RECORD = 0x160, MAX_SPONSOR_TEAMS = 64, MAX_SPONSOR_RECORDS = 512;
constexpr const char *YES_KEY = "lng_swofty_load_anyway", *NO_KEY = "lng_swofty_back";

struct Maps {
    sw::Context ctx;
    uintptr_t entity = 0;
};

bool map_header(uintptr_t comp, uintptr_t slots_at, uintptr_t ctrl_at, uint8_t ***slots, uint8_t **ctrl, size_t &total)
{
    uintptr_t s = 0, c = 0;
    if (!mem::read(comp + slots_at, s) || !mem::read(comp + ctrl_at, c) || !s || c <= s || (c - s) % sizeof(void *))
        return false;
    total = (c - s) / sizeof(void *);
    if (total > sw::kMaxMapSlots || !live::writable(s, total * sizeof(void *)) || !live::writable(c, total))
        return false;
    *slots = reinterpret_cast<uint8_t **>(s);
    *ctrl = reinterpret_cast<uint8_t *>(c);
    return true;
}

sw::Error gather(Maps &m)
{
    m.entity = live::entity();
    uintptr_t e = m.entity;
    uintptr_t b = live::rdv<uintptr_t>(e + offsetof(live::g::CareerEntity, entrants_begin));
    uintptr_t en = live::rdv<uintptr_t>(e + offsetof(live::g::CareerEntity, entrants_end));
    if (!e || !b || en <= b || (en - b) % sw::kEntrantRecordSize || (en - b) / sw::kEntrantRecordSize > sw::kMaxEntrants ||
        !live::writable(b, en - b))
        return sw::Error::no_human_entrant;
    m.ctx.rows = reinterpret_cast<sw::Row *>(b);
    m.ctx.count = (en - b) / sw::kEntrantRecordSize;
    m.ctx.busy = live::entity_busy(e);

    uintptr_t owner = live::component(OWNER);
    if (!owner)
        return sw::Error::owner_map_missing;
    if (!map_header(owner, OWNER_MAP_SLOTS, OWNER_MAP_CTRL, &m.ctx.owners.slots, &m.ctx.owners.ctrl, m.ctx.owners.total) ||
        !mem::read(owner + OWNER_MAP_COUNT, m.ctx.owners.count))
        return sw::Error::owner_map_missing;

    sw::RecordMap &r = m.ctx.records;
    if (!map_header(owner, RECORDS_SLOTS, RECORDS_CTRL, &r.slots, &r.ctrl, r.total) ||
        !mem::read(owner + RECORDS_MULT, r.hash_mult) || !mem::read(owner + RECORDS_COUNT, r.count) ||
        !mem::read(owner + RECORDS_MASK, r.mask) || !mem::read(owner + RECORDS_DIST, r.dist_inc) ||
        !mem::read(owner + RECORDS_SHIFT, r.shift))
        return sw::Error::owner_record_map_invalid;

    uintptr_t fac = live::component(FACILITIES);
    if (!fac)
        return sw::Error::facilities_map_invalid;
    if (!map_header(fac, FAC_SLOTS, FAC_CTRL, &m.ctx.facilities.slots, &m.ctx.facilities.ctrl, m.ctx.facilities.total) ||
        !mem::read(fac + FAC_COUNT, m.ctx.facilities.count))
        return sw::Error::facilities_map_invalid;
    return sw::Error::ok;
}

bool ensure_attributes(uint32_t team)
{
    uintptr_t fn = live::bind(ATTRIBUTE_SET), comp = live::component(ATTRIBUTES);
    if (!fn || !comp || !mem::in_image(fn))
        return false;
    reinterpret_cast<void *(*)(void *, uint32_t)>(fn)(reinterpret_cast<void *>(comp), team);
    return true;
}

uint32_t discover_sponsors(uint32_t team)
{
    uintptr_t fn = live::bind(DISCOVER), sp = live::component(SPONSORS);
    if (!fn || !sp || !mem::in_image(fn))
        return 0;
    uintptr_t tb = 0, te = 0, ob = 0, oe = 0;
    if (!mem::read(sp + SPONSOR_TEAMS, tb) || !mem::read(sp + SPONSOR_TEAMS_END, te) || !mem::read(sp + SPONSOR_OFFERS, ob) ||
        !mem::read(sp + SPONSOR_OFFERS_END, oe) || !tb || te <= tb || (te - tb) % SPONSOR_TEAM ||
        (te - tb) / SPONSOR_TEAM > MAX_SPONSOR_TEAMS || !ob || oe < ob || (oe - ob) % sizeof(uintptr_t) ||
        (oe - ob) / sizeof(uintptr_t) > MAX_SPONSOR_RECORDS)
        return 0;
    uintptr_t team_rec = 0;
    for (uintptr_t p = tb; p < te; p += SPONSOR_TEAM) {
        uint32_t k = 0;
        if (mem::read(p + SPONSOR_TEAM_KEY, k) && sw::same_key(k, team)) {
            team_rec = p;
            break;
        }
    }
    if (!team_rec)
        return 0;
    auto discover = reinterpret_cast<void (*)(void *, int16_t, uint32_t)>(fn);
    uint32_t added = 0;
    for (uintptr_t p = ob; p < oe; p += sizeof(uintptr_t)) {
        uintptr_t def = 0;
        int32_t locked = 1;
        int16_t id = -1;
        if (!mem::read(p, def) || !def || !mem::read(def + SPONSOR_DEF_LOCKED, locked) || locked != 0 ||
            !mem::read(def + SPONSOR_DEF_ID, id) || id < 0)
            continue;
        uintptr_t rb = 0, re = 0;
        if (!mem::read(team_rec + SPONSOR_RECORDS, rb) || !mem::read(team_rec + SPONSOR_RECORDS_END, re) || re < rb)
            break;
        bool owned = false;
        for (uintptr_t r = rb; r < re; r += SPONSOR_RECORD) {
            int16_t rid = -1;
            if (mem::read(r + SPONSOR_RECORD_ID, rid) && rid == id) {
                owned = true;
                break;
            }
        }
        if (!owned) {
            discover(reinterpret_cast<void *>(sp), id, team);
            ++added;
        }
    }
    uintptr_t rb = 0, re = 0;
    if (mem::read(team_rec + SPONSOR_RECORDS, rb) && mem::read(team_rec + SPONSOR_RECORDS_END, re) && re >= rb &&
        (re - rb) % SPONSOR_RECORD == 0 && (re - rb) / SPONSOR_RECORD <= MAX_SPONSOR_RECORDS)
        for (uintptr_t r = rb; r < re; r += SPONSOR_RECORD)
            if (live::writable(r + SPONSOR_RECORD_SEEN, 1))
                *reinterpret_cast<uint8_t *>(r + SPONSOR_RECORD_SEEN) = 1;
    return added;
}

std::string team_text(uint32_t key)
{
    live::labels();
    std::string l = live::team_label(sw::stat_of(key));
    return (l.empty() ? std::to_string(sw::stat_of(key)) : l) + (sw::kind_of(key) ? " (created team)" : "");
}

std::string economy_line()
{
    char buf[1400] = {};
    size_t len = 0;
    if (snapshot(buf, sizeof buf, &len) != SWOFTY_ASSET_OK)
        return "(economy unreadable)";
    return std::string(buf, std::min<size_t>(len, 700));
}

struct Moved {
    int code = SWOFTY_ASSET_OK;
    std::string error;
    uint32_t from = sw::kNoKey, to = sw::kNoKey;
    uint32_t driver = 0;
    uint32_t released = 0;
};

Moved move(uint32_t to_team, uint32_t to_kind, uint32_t flags)
{
    Moved out;
    out.to = sw::team_key(to_team, to_kind);
    if (!runtime::on_flow_thread()) {
        out.code = SWOFTY_ASSET_LATE;
        out.error = "called off the game's flow thread";
        return out;
    }
    const SwoftyCareer *c = runtime::career_table();
    SwoftyCareerState st{};
    if (!c || !c->state || c->state(&st) != SWOFTY_ASSET_OK || !st.loaded || st.mode != SWOFTY_CAREER_MY_TEAM) {
        out.code = SWOFTY_ASSET_LATE;
        out.error = "no My Team career is loaded";
        return out;
    }
    Maps m;
    sw::Error g = gather(m);
    if (g != sw::Error::ok) {
        out.code = SWOFTY_ASSET_LATE;
        out.error = sw::error_name(g);
        swofty::log("[myteam] switch to %s refused: %s", team_text(out.to).c_str(), out.error.c_str());
        return out;
    }
    swofty::log("[myteam] switch to %s (flags %u): economy before %s", team_text(out.to).c_str(), flags, economy_line().c_str());
    sw::Outcome o = sw::execute(m.ctx, out.to, flags);
    if (o.error != sw::Error::ok) {
        out.code = (o.error == sw::Error::bad_request || o.error == sw::Error::invalid_team_key) ? int(SWOFTY_ASSET_INVALID)
                                                                                                 : int(SWOFTY_REFUSED);
        out.error = sw::error_name(o.error);
        swofty::log("[myteam] switch to %s refused: %s", team_text(out.to).c_str(), out.error.c_str());
        return out;
    }
    out.from = o.from;
    out.driver = o.new_driver;
    bool attrs = ensure_attributes(o.to);
    uint32_t sponsors = discover_sponsors(o.to);
    swofty::log("[myteam] switched Team Principal: %s -> %s (human row %d -> %d, driver %u -> %u, livery fixed %d, records %s, "
                "attributes %s, %u sponsor offers discovered)",
                team_text(o.from).c_str(), team_text(o.to).c_str(), o.human, o.target, sw::stat_of(o.old_driver),
                sw::stat_of(o.new_driver), o.fixed_livery ? 1 : 0, o.records_swapped ? "traded" : "moved",
                attrs ? "ensured" : "not ensured", sponsors);
    for (int idx : o.old_rows) {
        std::vector<live::Row> rows;
        if (!live::entrant_rows(m.entity, rows) || size_t(idx) >= rows.size()) {
            out.error = "released " + std::to_string(out.released) + " rows, then the entrants stopped reading";
            break;
        }
        const live::Row &r = rows[size_t(idx)];
        if (live::human(r.rec))
            continue;
        if (live::write_row(m.entity, r, live::released_data(r), 0, r.rec.car_number))
            ++out.released;
        else
            out.error = "a row of the old team could not be released";
    }
    if (flags & sw::kReleaseOld)
        swofty::log("[myteam] switch: released %u of %zu rows of %s%s%s", out.released, o.old_rows.size(),
                    team_text(o.from).c_str(), out.error.empty() ? "" : ": ", out.error.c_str());
    swofty::log("[myteam] switch: economy after %s", economy_line().c_str());
    swofty_core::hooks::events::my_team_team_switched(sw::stat_of(o.from), sw::kind_of(o.from), sw::stat_of(o.to),
                                                      sw::kind_of(o.to), flags, out.released);
    return out;
}

std::string moved_json(const Moved &m)
{
    Json w;
    w.begin_object().key("ok").boolean(m.code == SWOFTY_ASSET_OK).key("code").integer(m.code).key("error").str(m.error);
    w.key("from").begin_object().key("team").integer(sw::stat_of(m.from)).key("kind").integer(sw::kind_of(m.from)).end_object();
    w.key("to").begin_object().key("team").integer(sw::stat_of(m.to)).key("kind").integer(sw::kind_of(m.to)).end_object();
    w.key("driver").integer(sw::stat_of(m.driver)).key("released").integer(m.released).end_object();
    return w.text();
}

struct Open {
    bool active = false;
    bool accepting = false;
    of::Event ev;
    std::string current;
};

std::mutex lock;
Open cur;
uint32_t last_token = 0;

void set_labels(const of::Event &e)
{
    const SwoftyLang *l = runtime::lang_table();
    if (!l || !l->override_set)
        return;
    l->override_set(nullptr, YES_KEY, of::yes_label(e).c_str());
    l->override_set(nullptr, NO_KEY, of::no_label(e).c_str());
}

void restore_labels()
{
    const SwoftyLang *l = runtime::lang_table();
    if (!l || !l->override_set)
        return;
    l->override_set(nullptr, YES_KEY, "Load Anyway");
    l->override_set(nullptr, NO_KEY, "Back");
}

void answered(void *, void **answer);
void unavailable(void *);

bool raise()
{
    of::Event e;
    {
        std::lock_guard<std::mutex> g(lock);
        e = cur.ev;
    }
    set_labels(e);
    return runtime::popup_confirm(of::heading(e), of::body(e), reinterpret_cast<void *>(&answered), nullptr, unavailable,
                                  "swofty_core") == SWOFTY_ASSET_OK;
}

void finish(uint32_t outcome, uint32_t team, uint32_t kind, int code, const std::string &message)
{
    uint32_t token;
    {
        std::lock_guard<std::mutex> g(lock);
        token = cur.ev.token;
        cur = {};
    }
    restore_labels();
    swofty::log("[myteam] offers %u ended: outcome %u team %u kind %u code %d %s", token, outcome, team, kind, code,
                message.c_str());
    swofty_core::hooks::events::my_team_offer_result(token, outcome, team, kind, code, message.c_str());
}

void accept_index(size_t index)
{
    std::lock_guard<std::mutex> g(lock);
    if (!cur.active)
        return;
    cur.ev.index = index;
    cur.accepting = true;
}

void answered(void *, void **answer)
{
    std::string text;
    uintptr_t str = 0;
    if (answer && mem::read(reinterpret_cast<uintptr_t>(answer), str) && str)
        mem::c_string(str + 9, text, 32);
    of::Step step;
    {
        std::lock_guard<std::mutex> g(lock);
        if (!cur.active)
            return;
        step = of::answer(cur.ev, text == "load_anyway");
        if (step == of::Step::accept)
            cur.accepting = true;
        swofty::log("[myteam] offers %u: answered \"%s\" on offer %zu: %s", cur.ev.token, text.c_str(), cur.ev.index,
                    step == of::Step::accept ? "accepted"
                    : step == of::Step::show ? "next offer"
                                             : "stay");
    }
    restore_labels();
    if (step == of::Step::dismissed)
        finish(OFFER_DISMISSED, 0x3fff, 0, 0, "the player stayed");
    else if (step == of::Step::show && !raise())
        unavailable(nullptr);
}

void unavailable(void *)
{
    bool forced;
    {
        std::lock_guard<std::mutex> g(lock);
        if (!cur.active)
            return;
        forced = cur.ev.forced;
    }
    restore_labels();
    swofty::log("[myteam] offers: the game could not show the popup%s", forced ? "; the first offer is signed" : "");
    if (forced)
        accept_index(0);
    else
        finish(OFFER_UNAVAILABLE, 0x3fff, 0, SWOFTY_ASSET_UNAVAILABLE, "the popup could not be shown");
}

bool my_team_loaded()
{
    const SwoftyCareer *c = runtime::career_table();
    SwoftyCareerState st{};
    return c && c->state && c->state(&st) == SWOFTY_ASSET_OK && st.loaded && st.mode == SWOFTY_CAREER_MY_TEAM;
}

}

int switch_team(uint32_t to_team, uint32_t to_kind, uint32_t flags, char *json_out, size_t cap, size_t *len)
{
    if (to_team >= 0x3fff || to_kind > 1) {
        Moved bad;
        bad.code = SWOFTY_ASSET_INVALID;
        bad.error = "the destination is not a team";
        std::string t = moved_json(bad);
        fits(t, json_out, cap, len);
        return bad.code;
    }
    Moved m = move(to_team, to_kind, flags);
    std::string t = moved_json(m);
    fits(t, json_out, cap, len);
    return m.code;
}

int offers(SwoftyText request, uint32_t *token)
{
    if (!request.data || !request.size)
        return SWOFTY_ASSET_INVALID;
    if (!runtime::on_flow_thread() || !my_team_loaded())
        return SWOFTY_ASSET_LATE;
    json::Value j;
    if (!json::parse(std::string(request.data, request.size), j) || j.type != json::Value::Obj)
        return SWOFTY_ASSET_INVALID;
    of::Event e;
    e.title = j["title"].str();
    e.text = j["text"].str();
    e.forced = j["forced"].type == json::Value::Bool && j["forced"].b;
    e.flags = uint32_t(j["flags"].num(0));
    Maps m;
    bool maps = gather(m) == sw::Error::ok;
    for (const json::Value &o : j["offers"].a) {
        int team = -1;
        if (o["team"].type == json::Value::Num)
            team = int(o["team"].n);
        else if (o["team"].type == json::Value::Str) {
            const std::string &ref = o["team"].s;
            team = live::resolve_team(ref.find('/') == std::string::npos ? "game/" + ref : ref);
        }
        uint32_t kind = uint32_t(o["kind"].num(0));
        if (team < 0 || team >= 0x3fff || kind > 1)
            continue;
        if (maps) {
            sw::Plan p = sw::plan(m.ctx.rows, m.ctx.count, sw::team_key(uint32_t(team), kind), e.flags, m.ctx.busy);
            if (p.error != sw::Error::ok && p.error != sw::Error::entity_busy) {
                swofty::log("[myteam] offers: %s is dropped from the list: %s",
                            team_text(sw::team_key(uint32_t(team), kind)).c_str(), sw::error_name(p.error));
                continue;
            }
        }
        of::Offer f;
        f.team = uint32_t(team);
        f.kind = kind;
        f.name = o["name"].str();
        if (f.name.empty()) {
            live::labels();
            std::string l = live::team_label(f.team);
            f.name = l.empty() ? std::to_string(f.team) : team_display_name(l);
        }
        f.line = o["line"].str();
        e.offers.push_back(std::move(f));
    }
    if (!of::valid(e))
        return SWOFTY_ASSET_INVALID;
    {
        std::lock_guard<std::mutex> g(lock);
        if (cur.active)
            return SWOFTY_ASSET_LATE;
        e.token = ++last_token;
        cur = {};
        cur.active = true;
        cur.ev = e;
    }
    if (token)
        *token = e.token;
    swofty::log("[myteam] offers %u: %zu offer(s), %s, flags %u", e.token, e.offers.size(), e.forced ? "forced" : "voluntary",
                e.flags);
    if (!raise())
        unavailable(nullptr);
    return SWOFTY_ASSET_OK;
}

void switch_tick()
{
    of::Event e;
    {
        std::lock_guard<std::mutex> g(lock);
        if (!cur.active || !cur.accepting)
            return;
        cur.accepting = false;
        e = cur.ev;
    }
    const of::Offer &o = e.offers[e.index];
    Moved m = move(o.team, o.kind, e.flags);
    if (m.code == SWOFTY_ASSET_OK) {
        finish(OFFER_SWITCHED, o.team, o.kind, m.error.empty() ? int(SWOFTY_ASSET_OK) : int(SWOFTY_REFUSED), m.error);
        return;
    }
    bool give_up;
    std::string failure;
    {
        std::lock_guard<std::mutex> g(lock);
        if (!cur.active)
            return;
        give_up = of::move_failed(cur.ev, m.error) == of::Failed::give_up;
        failure = cur.ev.failure;
    }
    if (give_up)
        finish(OFFER_FAILED, 0x3fff, 0, m.code, failure);
    else if (!raise())
        unavailable(nullptr);
}

bool switch_test_set(const std::string &path, const std::string &text, std::string &out, std::string &why)
{
    std::string p = path.substr(std::string("my_team.").size());
    json::Value j;
    bool obj = json::parse(text, j) && j.type == json::Value::Obj;
    if (p == "switch") {
        if (!obj) {
            why = "my_team.switch takes {\"team\": stat id or label, \"kind\": 0, \"flags\": 0}";
            return false;
        }
        int team = -1;
        if (j["team"].type == json::Value::Num)
            team = int(j["team"].n);
        else {
            const std::string &ref = j["team"].s;
            team = ref.empty() ? -1 : live::resolve_team(ref.find('/') == std::string::npos ? "game/" + ref : ref);
        }
        if (team < 0) {
            why = "my_team.switch: no such team";
            return false;
        }
        Moved m = move(uint32_t(team), uint32_t(j["kind"].num(0)), uint32_t(j["flags"].num(0)));
        out = moved_json(m);
        if (m.code != SWOFTY_ASSET_OK) {
            why = out;
            return false;
        }
        return true;
    }
    if (p == "offers") {
        if (!obj) {
            why = "my_team.offers takes the offers request as a JSON object";
            return false;
        }
        uint32_t token = 0;
        int r = offers({text.data(), text.size()}, &token);
        Json w;
        w.begin_object().key("code").integer(r).key("token").integer(token).end_object();
        out = w.text();
        if (r != SWOFTY_ASSET_OK) {
            why = out;
            return false;
        }
        return true;
    }
    why = "my_team sets switch ({\"team\", \"kind\", \"flags\"}) and offers (the request JSON)";
    return false;
}

bool switch_test_read(const std::string &path, std::string &out, std::string &why)
{
    std::string p = path.substr(std::string("my_team.").size());
    if (p != "switch_state") {
        why = "my_team reads switch_state";
        return false;
    }
    if (!runtime::on_flow_thread() || !my_team_loaded()) {
        why = "no My Team career, or off the flow thread";
        return false;
    }
    Maps m;
    sw::Error g = gather(m);
    if (g != sw::Error::ok) {
        why = sw::error_name(g);
        return false;
    }
    Json w;
    w.begin_object().key("rows").begin_array();
    for (size_t i = 0; i < m.ctx.count; ++i) {
        const sw::Row &r = m.ctx.rows[i];
        if (sw::is_none(r.team_stat_id) && !sw::is_human(r))
            continue;
        w.begin_object()
            .key("i")
            .integer(int64_t(i))
            .key("team")
            .integer(sw::stat_of(r.team_stat_id))
            .key("kind")
            .integer(sw::kind_of(r.team_stat_id))
            .key("driver")
            .integer(sw::stat_of(sw::driver_of(r)))
            .key("seat")
            .integer(sw::position_of(r))
            .key("number")
            .integer(r.car_number)
            .key("human")
            .boolean(sw::is_human(r))
            .end_object();
    }
    w.end_array().key("owner_map").begin_array();
    for (size_t i = 0; i < m.ctx.owners.total; ++i) {
        if (m.ctx.owners.ctrl[i] == 0 || !m.ctx.owners.slots[i])
            continue;
        uint16_t pk = 0;
        std::memcpy(&pk, m.ctx.owners.slots[i] + 0x50, sizeof pk);
        w.begin_object()
            .key("team")
            .integer(sw::stat_of(sw::unpack_key(pk)))
            .key("kind")
            .integer(sw::kind_of(sw::unpack_key(pk)))
            .key("human")
            .boolean((m.ctx.owners.slots[i][0x4b] & 0x10) != 0)
            .end_object();
    }
    w.end_array().key("records").begin_array();
    for (size_t i = 0; i < m.ctx.records.total; ++i) {
        if (m.ctx.records.ctrl[i] == 0 || !m.ctx.records.slots[i])
            continue;
        uint16_t pk = 0;
        std::memcpy(&pk, m.ctx.records.slots[i], sizeof pk);
        uint8_t *rec = nullptr;
        std::memcpy(&rec, m.ctx.records.slots[i] + sw::kOwnerEntryRecord, sizeof rec);
        uint32_t d = 0;
        if (rec && mem::readable(rec + sw::kOwnerRecordDriver, 4))
            std::memcpy(&d, rec + sw::kOwnerRecordDriver, sizeof d);
        w.begin_object()
            .key("team")
            .integer(sw::stat_of(sw::unpack_key(pk)))
            .key("kind")
            .integer(sw::kind_of(sw::unpack_key(pk)))
            .key("slot")
            .integer(int64_t(i))
            .key("found")
            .boolean(sw::find_record(m.ctx.records, pk) == i)
            .key("driver")
            .integer(sw::stat_of(d))
            .end_object();
    }
    w.end_array().key("facilities").begin_array();
    for (size_t i = 0; i < m.ctx.facilities.total; ++i) {
        if (m.ctx.facilities.ctrl[i] == 0 || !m.ctx.facilities.slots[i])
            continue;
        uint8_t *data = nullptr;
        std::memcpy(&data, m.ctx.facilities.slots[i] + 8, sizeof data);
        if (!data || !mem::readable(data + 0x28, 8))
            continue;
        uint32_t k = 0;
        uint16_t f = 0;
        std::memcpy(&k, data + 0x28, sizeof k);
        std::memcpy(&f, data + 0x2c, sizeof f);
        w.begin_object()
            .key("team")
            .integer(sw::stat_of(k))
            .key("kind")
            .integer(sw::kind_of(k))
            .key("ai_auto")
            .integer(f)
            .end_object();
    }
    w.end_array().end_object();
    out = w.text();
    return true;
}

}
