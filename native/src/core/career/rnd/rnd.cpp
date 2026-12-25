#include "core/career/rnd/rnd.hpp"
#include "core/career/rnd/rnd_logic.hpp"
#include "core/career/ops/entrants.hpp"
#include "core/runtime/flow_thread.hpp"

#include "core/runtime/runtime.hpp"

#include <swofty/game.hpp>
#include <swofty/mem.hpp>

#include <cstring>
#include <functional>
#include <mutex>
#include <string>
#include <unordered_map>
#include <vector>

// SwoftyCareerRnd (SwoftyCoreCareerRnd): every team's R&D in both career modes, ported from the Career Mode Editor's
// rnd.cpp (0.4.11). Every edit is one of the game's own transitions:
// - Career_Start_UpgradeResearch / Career_Start_UpgradeDevelopment: the U-level starts. An end day equal to the start
//   day is the game's instant branch (never Failed); the component start debits RP before it calls these, so no RP
//   is charged. Development exists only in the research -> develop -> fit lifecycle (g_Career_UpgradeLifecycle 2).
// - Career_Cancel_UpgradeResearch / Career_Cancel_UpgradeDevelopment (no refund), to restart an upgrade already in
//   progress with a new length.
// - site_Career_RnDPurchaseRequestEntry, the R&D screen's purchase request handler: fit, unfit and cancel with the
//   refund, as the buttons do.
// - Car_Reset_LastFittedUpgrade (the per-upgrade step of the game's reset-all), then Career_Post_UpgradeFittedRatio.
// The game's functions refresh availability themselves in Upgrades modes 1/2 (My Team); in mode 0 (Driver Career)
// they only invalidate the owner cache, so after a change the op runs the pass the game's next R&D query would run,
// Career_Set_UpgradesOwner for the team's owner. Tyres (department 4) upgrades move only when swofty.rnd-tyres-thermal
// admits them in the mutators' department gates; otherwise they answer dept_unsupported.
namespace career::rnd {

namespace {

namespace g = swofty::game;
namespace live = career::ops::live;
namespace mem = swofty::mem;

static_assert(offsetof(g::UpgradesComponent, upgrades_begin) == COMP_UPGRADES &&
              offsetof(g::UpgradesComponent, career_time) == COMP_TIME &&
              offsetof(g::CareerTimeComponent, current_minutes) == TIME_MINUTES);
static_assert(sizeof(g::Upgrades) == UP_SIZE && offsetof(g::Upgrades, mode) == UP_MODE &&
              offsetof(g::Upgrades, team_key) == UP_KEY && offsetof(g::Upgrades, trees) == UP_TREES &&
              offsetof(g::Upgrades, tree_count) == UP_TREE_COUNT && offsetof(g::Upgrades, owner_cache) == UP_OWNER_CACHE);
static_assert(sizeof(g::UpgradeTree) == TREE_SIZE && offsetof(g::UpgradeTree, instances_begin) == TREE_INSTANCES);
static_assert(sizeof(g::UpgradeInstance) == INST_SIZE && offsetof(g::UpgradeInstance, name) == INST_NAME &&
              offsetof(g::UpgradeInstance, node_hash) == INST_HASH && offsetof(g::UpgradeInstance, cost) == INST_COST &&
              offsetof(g::UpgradeInstance, cost_to_develop) == INST_COST_DEV &&
              offsetof(g::UpgradeInstance, num_days_to_research) == INST_DAYS &&
              offsetof(g::UpgradeInstance, num_days_to_develop) == INST_DAYS_DEV &&
              offsetof(g::UpgradeInstance, department) == INST_DEPT &&
              offsetof(g::UpgradeInstance, unlock_at_facility_level) == INST_UNLOCK &&
              offsetof(g::UpgradeInstance, row_flag) == INST_ROW &&
              offsetof(g::UpgradeInstance, research_start_day) == INST_RES_START &&
              offsetof(g::UpgradeInstance, research_end_day) == INST_RES_END &&
              offsetof(g::UpgradeInstance, develop_start_day) == INST_DEV_START &&
              offsetof(g::UpgradeInstance, develop_end_day) == INST_DEV_END &&
              offsetof(g::UpgradeInstance, states_begin) == INST_STATES);
static_assert(sizeof(g::UpgradeStateEntry) == STATE_SIZE && offsetof(g::UpgradeStateEntry, owner) == STATE_OWNER &&
              offsetof(g::UpgradeStateEntry, day) == STATE_DAY && offsetof(g::UpgradeStateEntry, state) == STATE_STATE &&
              offsetof(g::UpgradeStateEntry, adaptation) == STATE_ADAPT &&
              offsetof(g::UpgradeStateEntry, enabled) == STATE_ENABLED &&
              offsetof(g::UpgradeStateEntry, facility_locked) == STATE_LOCKED);

constexpr const char *COMP = "k_Career_UpgradesComponentDesc";
constexpr const char *LIFECYCLE = "g_Career_UpgradeLifecycle";
constexpr const char *START_RESEARCH = "Career_Start_UpgradeResearch";
constexpr const char *START_DEVELOP = "Career_Start_UpgradeDevelopment";
constexpr const char *CANCEL_RESEARCH = "Career_Cancel_UpgradeResearch";
constexpr const char *CANCEL_DEVELOP = "Career_Cancel_UpgradeDevelopment";
constexpr const char *PURCHASE = "site_Career_RnDPurchaseRequestEntry";
constexpr const char *RESET = "Car_Reset_LastFittedUpgrade";
constexpr const char *FITTED_RATIO = "Career_Post_UpgradeFittedRatio";
constexpr const char *REFRESH = "Career_Refresh_UpgradeAvailability";
constexpr const char *SET_OWNER = "Career_Set_UpgradesOwner";

using PurchaseRequestFn = uint64_t(void *comp, uint32_t owner, void *inst, uint32_t option, uint8_t arg5, uint8_t cancel);

alignas(16) uint8_t rng[0xa00];

bool real_read(uint64_t at, void *out, size_t n, void *)
{
    if (!at || !mem::readable(uintptr_t(at), n))
        return false;
    std::memcpy(out, reinterpret_cast<const void *>(uintptr_t(at)), n);
    return true;
}

constexpr Mem M{real_read, nullptr};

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

int done(const char *op, const Fail &f)
{
    static std::mutex lock;
    static std::unordered_map<std::string, std::string> last;
    if (f.code != SWOFTY_ASSET_OK) {
        std::lock_guard<std::mutex> l(lock);
        std::string &was = last[op];
        if (was != f.why)
            swofty::log("[rnd] %s: %s (result %d; logged once until the reason changes)", op, f.why.c_str(), f.code);
        was = f.why;
    }
    return f.code;
}

bool needs(std::initializer_list<const char *> ids, Fail &f)
{
    live::Needs n;
    if (n.ok(ids))
        return true;
    return f.set(SWOFTY_ASSET_UNAVAILABLE, "binding(s) not resolved: " + n.missing);
}

bool ready(Ctx &c, Fail &f, bool writes)
{
    if (!runtime::on_flow_thread())
        return f.set(SWOFTY_ASSET_LATE, "called off the game's flow thread");
    if (!needs({COMP, LIFECYCLE}, f))
        return false;
    if (writes && !needs({START_RESEARCH, START_DEVELOP, CANCEL_RESEARCH, CANCEL_DEVELOP, PURCHASE, RESET, FITTED_RATIO, REFRESH,
                          SET_OWNER},
                         f))
        return false;
    uintptr_t e = live::entity();
    if (!e)
        return f.set(SWOFTY_ASSET_LATE, "no career is loaded");
    uintptr_t comp = live::component(COMP);
    if (!comp)
        return f.set(SWOFTY_ASSET_LATE, "the career has no UpgradesComponent");
    std::vector<live::Row> rows;
    if (!live::entrant_rows(e, rows))
        return f.set(SWOFTY_ASSET_LATE, "the career's entrants do not read");
    std::vector<Entrant> es;
    for (auto &r : rows)
        es.push_back({r.rec.team_stat_id, live::driver_of(r.rec), live::human(r.rec)});
    std::string why;
    if (!load(M, comp, es, c, why))
        return f.set(SWOFTY_ASSET_LATE, why);
    // A new My Team career loads before its player is entered; the game's purchase request faults on it there.
    if (writes && c.humans == 0)
        return f.set(SWOFTY_ASSET_LATE, "the career has no player yet");
    return true;
}

bool develop_lifecycle()
{
    uint8_t v = 0;
    uintptr_t a = live::bind(LIFECYCLE);
    return a && mem::read(a, v) && v == 2;
}

template <class T> T *fn(const char *id) { return reinterpret_cast<T *>(live::bind(id)); }

void refresh_team(const Team &t, uint16_t day)
{
    uint8_t mode = M.val<uint8_t>(t.up + UP_MODE);
    if (mode == 1 || mode == 2)
        fn<g::Career_Refresh_UpgradeAvailability_t>(REFRESH)(reinterpret_cast<void *>(t.up), day);
    else if (mode == 0 && owner_valid(t.owner))
        fn<g::Career_Set_UpgradesOwner_t>(SET_OWNER)(reinterpret_cast<void *>(t.up), t.owner);
    else if (mode == 0)
        reinterpret_cast<g::Upgrades *>(t.up)->owner_cache = OWNER_NONE;
}

void after_change(const Team &t, uint16_t day)
{
    if (M.val<uint8_t>(t.up + UP_MODE) == 0)
        refresh_team(t, day);
}

void start_research(const Team &t, uint64_t inst, uint16_t day, uint16_t end)
{
    std::memset(rng, 0, sizeof rng);
    fn<g::Career_Start_UpgradeResearch_t>(START_RESEARCH)(reinterpret_cast<void *>(t.up), owner_for(t, last_of(M, inst)),
                                                          reinterpret_cast<void *>(inst), day, end, 0, 0, rng, 1);
}

void start_develop(const Team &t, uint64_t inst, uint16_t day, uint16_t end)
{
    std::memset(rng, 0, sizeof rng);
    fn<g::Career_Start_UpgradeDevelopment_t>(START_DEVELOP)(reinterpret_cast<void *>(t.up), owner_for(t, last_of(M, inst)),
                                                            reinterpret_cast<void *>(inst), day, end, 0, 0, 0, rng, 1);
}

bool cancel_research(const Team &t, uint64_t inst, uint16_t day)
{
    fn<g::Career_Cancel_UpgradeResearch_t>(CANCEL_RESEARCH)(reinterpret_cast<void *>(t.up), owner_for(t, last_of(M, inst)),
                                                            reinterpret_cast<void *>(inst), day);
    return last_of(M, inst).state != InProgress;
}

bool cancel_develop(const Team &t, uint64_t inst, uint16_t day)
{
    fn<g::Career_Cancel_UpgradeDevelopment_t>(CANCEL_DEVELOP)(reinterpret_cast<void *>(t.up), owner_for(t, last_of(M, inst)),
                                                              reinterpret_cast<void *>(inst), day);
    return last_of(M, inst).state != InDevelopment;
}

uint64_t purchase_request(const Ctx &c, const Team &t, uint64_t inst, bool cancel)
{
    return fn<PurchaseRequestFn>(PURCHASE)(reinterpret_cast<void *>(c.comp), owner_for(t, last_of(M, inst)),
                                           reinterpret_cast<void *>(inst), 0, 0, cancel ? 1 : 0);
}

// One transition toward the stage; a reason when it stopped. An instant development that stays in development is
// cancelled again, as the Career Mode Editor does.
const char *run(const Ctx &c, const Team &t, uint64_t inst, Stage st, bool dev, uint16_t end)
{
    Step s = plan(last_of(M, inst), st, dev);
    bool instant = end == c.day;
    switch (s.act) {
    case Act::Done:
        return nullptr;
    case Act::Stop:
        return s.why;
    case Act::RestartResearch:
        if (!cancel_research(t, inst, c.day))
            return "game_refused";
        [[fallthrough]];
    case Act::StartResearch:
        start_research(t, inst, c.day, end);
        return nullptr;
    case Act::RestartDevelop:
        if (!cancel_develop(t, inst, c.day))
            return "game_refused";
        [[fallthrough]];
    case Act::StartDevelop:
        start_develop(t, inst, c.day, end);
        if (instant && last_of(M, inst).state == InDevelopment) {
            cancel_develop(t, inst, c.day);
            return "game_refused";
        }
        return nullptr;
    }
    return "unknown_state";
}

void log_move(const char *op, const Team &t, const Inst &i, uint8_t from, uint8_t to, const char *note)
{
    swofty::log("[rnd] %s team 0x%08x car %u \"%s\" 0x%08x %s: %s -> %s%s%s", op, t.key, unsigned(i.tree), i.name.c_str(), i.hash,
                dept_name(i.dept), state_name(from), state_name(to), note ? ", " : "", note ? note : "");
}

std::mutex &last_lock()
{
    static std::mutex m;
    return m;
}

std::string &last_text()
{
    static std::string s;
    return s;
}

void keep(const Ctx &c, const Team &t, const std::vector<Inst> &is, const std::vector<std::string> &why)
{
    std::string j = result_json(M, c, t, is, why);
    std::lock_guard<std::mutex> l(last_lock());
    last_text() = std::move(j);
}

struct Prep {
    Ctx c;
    const Team *t = nullptr;
    Request r;
    std::vector<Inst> is;
};

bool prepare(SwoftyText request, Prep &p, Fail &f, bool one)
{
    std::string why;
    if (!parse_request(request.data ? std::string(request.data, request.size) : std::string(), p.r, why))
        return f.set(SWOFTY_ASSET_INVALID, why);
    if (one && p.r.all)
        return f.set(SWOFTY_ASSET_INVALID, "this call takes one upgrade, not all");
    if (!ready(p.c, f, true))
        return false;
    p.t = find_team(p.c, p.r.team);
    if (!p.t)
        return f.set(SWOFTY_ASSET_INVALID, p.r.team < 0 ? "the career has no player team in R&D" : "no such team key");
    p.is = pick(M, *p.t, p.r);
    if (p.is.empty())
        return f.set(SWOFTY_ASSET_INVALID, "no such upgrade for this team");
    return true;
}

int advance(const char *op, SwoftyText request, Stage st)
{
    Fail f;
    Prep p;
    if (!prepare(request, p, f, false))
        return done(op, f);
    bool dev = develop_lifecycle();
    if (st == Stage::Develop && !dev) {
        f.set(SWOFTY_REFUSED, "this career's R&D has no development stage");
        return done(op, f);
    }
    uint16_t end = uint16_t(p.c.day + p.r.days);
    std::vector<uint8_t> from(p.is.size());
    for (size_t n = 0; n < p.is.size(); ++n)
        from[n] = last_of(M, p.is[n].at).state;
    std::vector<std::string> why(p.is.size());
    size_t reached = 0, changed = 0;
    if (p.r.days) {
        uint8_t want = st == Stage::Research ? InProgress : InDevelopment;
        for (size_t n = 0; n < p.is.size(); ++n) {
            Last a = last_of(M, p.is[n].at);
            Step s = plan(a, st, dev);
            bool fits = st == Stage::Research ? (s.act == Act::StartResearch || s.act == Act::RestartResearch)
                                              : (s.act == Act::StartDevelop || s.act == Act::RestartDevelop);
            if (!fits) {
                why[n] = s.why ? s.why : "wrong_state";
                continue;
            }
            if (const char *r = run(p.c, *p.t, p.is[n].at, st, dev, end)) {
                why[n] = r;
                continue;
            }
            Inst now;
            read_inst(M, p.is[n].at, p.is[n].tree, now);
            uint16_t e = st == Stage::Research ? now.res_end : now.dev_end;
            if (last_of(M, p.is[n].at).state == want && e == end)
                ++reached;
            else
                why[n] = p.is[n].dept == DEPT_TYRES ? "dept_unsupported" : "game_refused";
        }
        after_change(*p.t, p.c.day);
    } else {
        int passes = p.r.all ? 32 : 1;
        for (int pass = 0; pass < passes; ++pass) {
            bool moved = false;
            for (size_t n = 0; n < p.is.size(); ++n) {
                for (int k = 0; k < 6; ++k) {
                    Last a = last_of(M, p.is[n].at);
                    if (!a.count || done_for(a.state, st, dev))
                        break;
                    const char *r = run(p.c, *p.t, p.is[n].at, st, dev, end);
                    Last b = last_of(M, p.is[n].at);
                    if (r) {
                        why[n] = r;
                        break;
                    }
                    if (b.state == a.state && b.count == a.count) {
                        why[n] = p.is[n].dept == DEPT_TYRES ? "dept_unsupported" : "game_refused";
                        break;
                    }
                    why[n].clear();
                    moved = true;
                }
            }
            if (!moved)
                break;
            after_change(*p.t, p.c.day);
        }
        for (size_t n = 0; n < p.is.size(); ++n)
            if (done_for(last_of(M, p.is[n].at).state, st, dev))
                ++reached;
    }
    for (size_t n = 0; n < p.is.size(); ++n) {
        uint8_t to = last_of(M, p.is[n].at).state;
        changed += to != from[n];
        if (to != from[n] || !p.r.all)
            log_move(op, *p.t, p.is[n], from[n], to, why[n].empty() ? nullptr : why[n].c_str());
    }
    keep(p.c, *p.t, p.is, why);
    swofty::log("[rnd] %s team 0x%08x%s%s, %d day(s): %zu of %zu upgrade(s) moved, %zu at the stage", op, p.t->key,
                p.r.all ? " all" : "", p.r.all && p.r.dept >= 0 ? (std::string(" ") + dept_name(p.r.dept)).c_str() : "", p.r.days,
                changed, p.is.size(), reached);
    bool ok = p.r.all ? (changed > 0 || reached == p.is.size()) : reached == p.is.size();
    if (!ok) {
        f.set(SWOFTY_REFUSED, nothing_moved(why));
        return done(op, f);
    }
    return SWOFTY_ASSET_OK;
}

enum class Button { Fit, Unfit, Cancel };

int press(const char *op, SwoftyText request, Button b)
{
    Fail f;
    Prep p;
    if (!prepare(request, p, f, true))
        return done(op, f);
    if (p.is.size() != 1) {
        f.set(SWOFTY_ASSET_INVALID, "the upgrade is on both cars: name the car (0 or 1)");
        return done(op, f);
    }
    const Inst &i = p.is[0];
    Last a = last_of(M, i.at);
    bool dev = develop_lifecycle();
    const char *wrong = nullptr;
    if (b == Button::Fit && (!dev || a.state != PendingFitting))
        wrong = dev ? "the upgrade is not waiting to be fitted" : "this career's R&D fits upgrades itself";
    else if (b == Button::Unfit && (!dev || a.state != Completed))
        wrong = dev ? "the upgrade is not fitted" : "this career's R&D fits upgrades itself";
    else if (b == Button::Cancel && a.state != InProgress && a.state != InDevelopment)
        wrong = "the upgrade is not in progress";
    else if (b != Button::Cancel && (a.adaptation == ADAPT_NEEDED || a.adaptation == ADAPTING))
        wrong = "adaptation_pending";
    std::vector<std::string> why(1);
    if (wrong) {
        why[0] = wrong;
        keep(p.c, *p.t, p.is, why);
        f.set(SWOFTY_REFUSED, wrong);
        return done(op, f);
    }
    uint64_t rc = purchase_request(p.c, *p.t, i.at, b == Button::Cancel);
    after_change(*p.t, p.c.day);
    Last z = last_of(M, i.at);
    bool ok = rc != 0 && (b == Button::Fit     ? z.state == Completed
                          : b == Button::Unfit ? z.state == PendingFitting
                                               : z.state != a.state);
    if (!ok)
        why[0] = i.dept == DEPT_TYRES ? "dept_unsupported" : "game_refused";
    log_move(op, *p.t, i, a.state, z.state, ok ? (b == Button::Cancel ? "cancelled with the refund" : nullptr) : why[0].c_str());
    keep(p.c, *p.t, p.is, why);
    if (!ok) {
        f.set(SWOFTY_REFUSED, why[0]);
        return done(op, f);
    }
    return SWOFTY_ASSET_OK;
}

int text_out(const std::string &s, char *json, size_t cap, size_t *len)
{
    if (!walk::fits(s, json, cap, len))
        return SWOFTY_TOO_SMALL;
    return SWOFTY_ASSET_OK;
}

int api_teams(char *json, size_t cap, size_t *len)
{
    Fail f;
    Ctx c;
    if (!ready(c, f, false))
        return done("teams", f);
    return text_out(teams_json(M, c, develop_lifecycle()), json, cap, len);
}

int api_upgrades(int64_t team, char *json, size_t cap, size_t *len)
{
    Fail f;
    Ctx c;
    if (team < -1 || team > int64_t(UINT32_MAX)) {
        f.set(SWOFTY_ASSET_INVALID, "team is -1 or a team key");
        return done("upgrades", f);
    }
    if (!ready(c, f, false))
        return done("upgrades", f);
    const Team *t = find_team(c, team);
    if (!t) {
        f.set(team < 0 ? SWOFTY_ASSET_LATE : SWOFTY_ASSET_INVALID,
              team < 0 ? "the career has no player team in R&D" : "no such team key");
        return done("upgrades", f);
    }
    return text_out(upgrades_json(M, c, *t, develop_lifecycle()), json, cap, len);
}

int api_research(SwoftyText r) { return advance("research", r, Stage::Research); }
int api_develop(SwoftyText r) { return advance("develop", r, Stage::Develop); }
int api_fit(SwoftyText r) { return press("fit", r, Button::Fit); }
int api_unfit(SwoftyText r) { return press("unfit", r, Button::Unfit); }
int api_cancel(SwoftyText r) { return press("cancel", r, Button::Cancel); }

int api_reset(SwoftyText request)
{
    Fail f;
    Prep p;
    if (!prepare(request, p, f, false))
        return done("reset", f);
    std::vector<uint8_t> from(p.is.size());
    std::vector<std::string> why(p.is.size());
    bool any_fitted = false;
    for (size_t n = 0; n < p.is.size(); ++n) {
        Last l = last_of(M, p.is[n].at);
        from[n] = l.state;
        if (!l.ok)
            continue;
        if (p.is[n].dept >= DEPT_TYRES) {
            why[n] = "dept_unsupported";
            continue;
        }
        fn<g::Car_Reset_LastFittedUpgrade_t>(RESET)(reinterpret_cast<void *>(p.is[n].at));
        any_fitted |= l.state == Completed || l.adaptation;
    }
    refresh_team(*p.t, p.c.day);
    if (any_fitted)
        for (size_t n = 0; n < p.is.size(); ++n)
            if (from[n] == Completed) {
                fn<g::Career_Post_UpgradeFittedRatio_t>(FITTED_RATIO)(reinterpret_cast<void *>(p.t->up),
                                                                      reinterpret_cast<void *>(p.is[n].at), 0);
                break;
            }
    size_t ok = 0;
    for (size_t n = 0; n < p.is.size(); ++n) {
        Last l = last_of(M, p.is[n].at);
        if (why[n].empty() && l.count && l.state <= Available)
            ++ok;
        else if (why[n].empty())
            why[n] = "game_refused";
        if (l.state != from[n] || !p.r.all)
            log_move("reset", *p.t, p.is[n], from[n], l.state, why[n].empty() ? nullptr : why[n].c_str());
    }
    keep(p.c, *p.t, p.is, why);
    swofty::log("[rnd] reset team 0x%08x: %zu of %zu upgrade(s) back to unresearched", p.t->key, ok, p.is.size());
    if (!ok || (!p.r.all && ok != p.is.size())) {
        f.set(SWOFTY_REFUSED, nothing_moved(why));
        return done("reset", f);
    }
    return SWOFTY_ASSET_OK;
}

int api_last(char *json, size_t cap, size_t *len)
{
    std::lock_guard<std::mutex> l(last_lock());
    if (last_text().empty())
        return SWOFTY_ASSET_UNAVAILABLE;
    return text_out(last_text(), json, cap, len);
}

}

const SwoftyCareerRnd table = {sizeof(SwoftyCareerRnd),
                               SWOFTY_CAREER_RND_VERSION,
                               api_teams,
                               api_upgrades,
                               api_research,
                               api_develop,
                               api_fit,
                               api_unfit,
                               api_cancel,
                               api_reset,
                               api_last};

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
    case SWOFTY_TOO_SMALL:
        return "too small";
    default:
        return "failed";
    }
}

bool json_call(const std::function<int(char *, size_t, size_t *)> &call, std::string &out, std::string &why)
{
    size_t len = 0;
    int r = call(nullptr, 0, &len);
    if (r == SWOFTY_TOO_SMALL) {
        std::string buf(len + 1, '\0');
        r = call(buf.data(), buf.size(), &len);
        if (r == SWOFTY_ASSET_OK) {
            out = buf.c_str();
            return true;
        }
    }
    why = std::string("rnd: ") + result_name(r);
    return false;
}

}

bool test_read(const std::string &path, std::string &out, std::string &why)
{
    std::string p = path.substr(std::string("rnd.").size());
    if (p == "teams")
        return json_call(api_teams, out, why);
    if (p == "last")
        return json_call(api_last, out, why);
    if (p == "upgrades" || p.rfind("upgrades.", 0) == 0) {
        int64_t team = -1;
        if (p.size() > 9) {
            char *end = nullptr;
            unsigned long long v = strtoull(p.c_str() + 9, &end, 0);
            if (!end || *end || v > UINT32_MAX) {
                why = "rnd.upgrades.<team key>";
                return false;
            }
            team = int64_t(v);
        }
        return json_call([team](char *j, size_t c, size_t *l) { return api_upgrades(team, j, c, l); }, out, why);
    }
    why = "rnd reads teams, upgrades, upgrades.<team key> and last";
    return false;
}

bool test_set(const std::string &path, const std::string &request, std::string &out, std::string &why)
{
    std::string p = path.substr(std::string("rnd.").size());
    SwoftyText t{request.data(), request.size()};
    int r = SWOFTY_ASSET_INVALID;
    if (p == "research")
        r = api_research(t);
    else if (p == "develop")
        r = api_develop(t);
    else if (p == "fit")
        r = api_fit(t);
    else if (p == "unfit")
        r = api_unfit(t);
    else if (p == "cancel")
        r = api_cancel(t);
    else if (p == "reset")
        r = api_reset(t);
    else {
        why = "rnd sets research, develop, fit, unfit, cancel and reset (the request as a JSON value)";
        return false;
    }
    std::string last;
    json_call(api_last, last, why);
    if (r != SWOFTY_ASSET_OK) {
        why = std::string("rnd: ") + result_name(r) + (last.empty() ? "" : " " + last);
        return false;
    }
    out = last.empty() ? "null" : last;
    return true;
}

}

extern "C" __declspec(dllexport) const SwoftyCareerRnd *SwoftyCoreCareerRnd(void) { return &career::rnd::table; }
