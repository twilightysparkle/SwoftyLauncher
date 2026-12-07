#include "core/career/my_team/offers_logic.hpp"
#include "core/career/my_team/switch_logic.hpp"

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <vector>

namespace sl = career::my_team::switch_logic;
namespace ol = career::my_team::offers_logic;

static int failures, checks;

#define CHECK(cond, msg)                                                                                                         \
    do {                                                                                                                         \
        checks++;                                                                                                                \
        if (cond) {                                                                                                              \
            printf("ok  : %s\n", msg);                                                                                           \
        } else {                                                                                                                 \
            printf("FAIL: %s (line %d)\n", msg, __LINE__);                                                                       \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

namespace {

constexpr size_t kCap = 64;

struct World {
    size_t teams = 10;
    std::vector<sl::Row> rows;
    std::vector<uint8_t *> owner_slots;
    std::vector<uint8_t> owner_ctrl;
    std::vector<std::vector<uint8_t>> owner_entries;
    std::vector<uint8_t *> rec_slots;
    std::vector<uint8_t> rec_ctrl;
    std::vector<std::vector<uint8_t>> rec_entries, rec_bodies;
    std::vector<uint8_t *> fac_slots;
    std::vector<uint8_t> fac_ctrl;
    std::vector<std::vector<uint8_t>> fac_entries, fac_data;
    sl::Context ctx;

    uint32_t team_stat(size_t t) const { return uint32_t(10 + t); }

    void init(uint32_t player_stat, uint32_t player_kind = 0, bool no_livery = false)
    {
        rows.assign(teams * 2, sl::Row{});
        for (size_t t = 0; t < teams; ++t) {
            uint32_t stat = team_stat(t);
            bool player_team = stat == player_stat;
            uint32_t kind = player_team ? player_kind : 0;
            for (int seat = 0; seat < 2; ++seat) {
                sl::Row &r = rows[t * 2 + size_t(seat)];
                r.vtable = 0x145600000ull;
                uint32_t d = sl::team_key(uint32_t(100 + t * 2 + size_t(seat)));
                std::memcpy(&r.id_lo, &d, sizeof d);
                r.team_stat_id = sl::team_key(stat, kind);
                r.vehicle_ref = sl::team_key(200 + uint32_t(t), kind);
                r.badge_stat_id = sl::team_key(300 + uint32_t(t));
                r.vehicle_customisation = no_livery ? sl::kNoKey : sl::kRealTeamLivery;
                r.team_position = uint16_t(0x0100u | uint16_t(seat));
                r.car_number = uint8_t(10 + t * 2 + size_t(seat));
                if (player_team && seat == 0) {
                    std::memset(r.identity, 0xAA, sizeof r.identity);
                    r.ordinal_flags = sl::kHumanBit | 1u;
                    r.vehicle_customisation = sl::kRealTeamLivery;
                } else {
                    std::memset(r.identity, int(0x10 + t * 2 + size_t(seat)), sizeof r.identity);
                    r.ordinal_flags = uint32_t(100 + t * 2 + size_t(seat));
                }
            }
        }
        owner_slots.assign(kCap, nullptr);
        owner_ctrl.assign(kCap, 0);
        owner_entries.assign(1, std::vector<uint8_t>(0x60, 0));
        owner_entries[0][0x4b] = 0x10;
        uint16_t pk = sl::pack_key(sl::team_key(player_stat, player_kind));
        std::memcpy(owner_entries[0].data() + 0x50, &pk, sizeof pk);
        owner_slots[3] = owner_entries[0].data();
        owner_ctrl[3] = 0x41;

        rec_slots.assign(kCap, nullptr);
        rec_ctrl.assign(kCap, 0);
        rec_entries.clear();
        rec_bodies.clear();
        ctx.records.hash_mult = 0x9e3779b97f4a7c15ull;
        ctx.records.mask = 0x1f;
        ctx.records.dist_inc = 0x20;
        ctx.records.shift = 0;
        rebind();
        add_record(sl::team_key(player_stat, player_kind), sl::team_key(100 + (player_stat - 10) * 2));

        fac_slots.assign(kCap, nullptr);
        fac_ctrl.assign(kCap, 0);
        fac_entries.clear();
        fac_data.clear();
        for (size_t t = 0; t < teams; ++t) {
            uint32_t key = sl::team_key(team_stat(t), team_stat(t) == player_stat ? player_kind : 0);
            fac_data.emplace_back(0x80, 0);
            std::memcpy(fac_data.back().data() + 0x28, &key, sizeof key);
            uint16_t flag = team_stat(t) == player_stat ? sl::kFacilityPlayer : sl::kFacilityAiAuto;
            std::memcpy(fac_data.back().data() + 0x2c, &flag, sizeof flag);
            fac_entries.emplace_back(0x18, 0);
            uint8_t *dp = fac_data.back().data();
            std::memcpy(fac_entries.back().data() + 8, &dp, sizeof dp);
            fac_slots[t + 1] = fac_entries.back().data();
            fac_ctrl[t + 1] = 0x20;
        }
        rebind();
    }

    void add_record(uint32_t key, uint32_t driver)
    {
        rec_bodies.emplace_back(0x180, 0);
        std::memcpy(rec_bodies.back().data() + 0x130, &driver, sizeof driver);
        rec_entries.emplace_back(0x20, 0);
        uint16_t pk = sl::pack_key(key);
        std::memcpy(rec_entries.back().data(), &pk, sizeof pk);
        uint8_t *bp = rec_bodies.back().data();
        std::memcpy(rec_entries.back().data() + 8, &bp, sizeof bp);
        uint64_t marker = 0xC0DE0000u + rec_entries.size();
        std::memcpy(rec_entries.back().data() + 0x10, &marker, sizeof marker);
        auto [idx, info] = sl::hash_record_key(ctx.records, pk);
        uint8_t *cur = rec_entries.back().data();
        uint32_t ci = info;
        while (idx < kCap) {
            if (rec_ctrl[idx] == 0) {
                rec_slots[idx] = cur;
                rec_ctrl[idx] = uint8_t(ci);
                break;
            }
            if (ci > rec_ctrl[idx]) {
                std::swap(cur, rec_slots[idx]);
                uint8_t was = rec_ctrl[idx];
                rec_ctrl[idx] = uint8_t(ci);
                ci = was;
            }
            ++idx;
            ci += ctx.records.dist_inc;
        }
        rebind();
    }

    void rebind()
    {
        ctx.rows = rows.data();
        ctx.count = rows.size();
        ctx.busy = false;
        ctx.owners = {owner_slots.data(), owner_ctrl.data(), owner_slots.size(), 1};
        ctx.records.slots = rec_slots.data();
        ctx.records.ctrl = rec_ctrl.data();
        ctx.records.total = rec_slots.size();
        ctx.records.count = rec_entries.size();
        ctx.facilities = {fac_slots.data(), fac_ctrl.data(), fac_slots.size(), fac_entries.size()};
    }

    uint16_t facility(uint32_t stat) const
    {
        for (auto &d : fac_data) {
            uint32_t k = 0;
            std::memcpy(&k, d.data() + 0x28, sizeof k);
            if (sl::stat_of(k) == stat) {
                uint16_t f = 0;
                std::memcpy(&f, d.data() + 0x2c, sizeof f);
                return f;
            }
        }
        return 0xffff;
    }

    uint16_t owner_team() const
    {
        uint16_t pk = 0;
        std::memcpy(&pk, owner_entries[0].data() + 0x50, sizeof pk);
        return pk;
    }

    uint32_t record_driver(uint32_t key) const
    {
        size_t i = sl::find_record(ctx.records, sl::pack_key(key));
        if (i >= ctx.records.total)
            return 0xffffffffu;
        uint8_t *rec = nullptr;
        std::memcpy(&rec, rec_slots[i] + 8, sizeof rec);
        uint32_t d = 0;
        std::memcpy(&d, rec + 0x130, sizeof d);
        return d;
    }

    int humans() const
    {
        int n = 0;
        for (auto &r : rows)
            n += sl::is_human(r);
        return n;
    }

    int human_index() const
    {
        for (size_t i = 0; i < rows.size(); ++i)
            if (sl::is_human(rows[i]))
                return int(i);
        return -1;
    }

    std::vector<uint8_t> image() const
    {
        std::vector<uint8_t> out;
        auto put = [&](const void *p, size_t n) { out.insert(out.end(), (const uint8_t *)p, (const uint8_t *)p + n); };
        put(rows.data(), rows.size() * sizeof(sl::Row));
        put(owner_entries[0].data(), owner_entries[0].size());
        put(rec_slots.data(), rec_slots.size() * sizeof(uint8_t *));
        put(rec_ctrl.data(), rec_ctrl.size());
        for (auto &e : rec_entries)
            put(e.data(), e.size());
        for (auto &b : rec_bodies)
            put(b.data(), b.size());
        for (auto &d : fac_data)
            put(d.data(), d.size());
        return out;
    }
};

uint32_t key(uint32_t stat, uint32_t kind = 0) { return sl::team_key(stat, kind); }

void keys()
{
    CHECK(sl::pack_key(key(42)) == 42u && sl::unpack_key(42) == key(42), "a kind 0 key packs to its stat id");
    CHECK(sl::pack_key(key(7, 1)) == ((1u << 14) | 7u) && sl::unpack_key(uint16_t((1u << 14) | 7u)) == key(7, 1),
          "a kind 1 key packs the kind into the top bits");
    CHECK(sl::valid_team_key(key(7, 1)) && sl::valid_team_key(key(7)) && !sl::valid_team_key(sl::kNoKey) &&
              !sl::valid_team_key(key(7, 2)),
          "a team key is a stat id of kind 0 or 1");
    CHECK(sl::same_key(key(7), key(7) | 0x100), "the middle byte is not part of a team key");
}

void guards()
{
    World w;
    w.init(10);
    auto run = [&](uint32_t to, uint32_t flags = 0) { return sl::plan(w.rows.data(), w.rows.size(), to, flags, w.ctx.busy); };
    CHECK(run(key(10)).error == sl::Error::same_team, "moving to the player's own team is refused");
    CHECK(run(sl::kNoKey).error == sl::Error::invalid_team_key, "no destination is refused");
    CHECK(run(key(11), 0x80).error == sl::Error::bad_request, "unknown flags are refused");
    CHECK(run(key(99)).error == sl::Error::target_team_no_seat, "a team with no rows is refused");
    w.ctx.busy = true;
    CHECK(sl::plan(w.rows.data(), w.rows.size(), key(11), 0, true).error == sl::Error::entity_busy,
          "an entrant update in progress is refused");
    w.ctx.busy = false;
    w.rows[6].vehicle_ref = sl::kNoKey;
    w.rows[7].vehicle_ref = sl::kNoKey;
    CHECK(run(key(13)).error == sl::Error::target_team_no_seat, "a destination without cars is refused");
    w.rows[8].team_position = 0;
    w.rows[9].team_position = 0x0102;
    CHECK(run(key(14)).error == sl::Error::target_team_no_seat, "a destination without a race seat is refused");
    w.rows[4].ordinal_flags |= sl::kHumanBit;
    CHECK(run(key(11)).error == sl::Error::multiple_human_entrants, "two human rows are refused");
    w.rows[0].ordinal_flags &= ~sl::kHumanBit;
    w.rows[4].ordinal_flags &= ~sl::kHumanBit;
    CHECK(run(key(11)).error == sl::Error::no_human_entrant, "no human row is refused");
}

void adopted_move()
{
    World w;
    w.init(10, 0, true);
    uint8_t human_id[sl::kIdentityBlockBytes];
    std::memcpy(human_id, (uint8_t *)&w.rows[0] + sl::kIdentityOffset, sizeof human_id);
    uint32_t d10 = sl::driver_of(w.rows[0]), d12 = sl::driver_of(w.rows[4]), car12 = w.rows[4].vehicle_ref;
    uint8_t n10 = w.rows[0].car_number, n12 = w.rows[4].car_number;
    uint32_t seat12_1 = sl::driver_of(w.rows[5]);

    sl::Outcome o = sl::execute(w.ctx, key(12), 0);
    CHECK(o.error == sl::Error::ok && o.human == 0 && o.target == 4 && o.from == key(10) && o.to == key(12),
          "a move to team 12 plans the human row and seat 0 of team 12");
    CHECK(w.humans() == 1 && w.human_index() == 4, "exactly one human row, now team 12's seat 0");
    CHECK(std::memcmp((uint8_t *)&w.rows[4] + sl::kIdentityOffset, human_id, sizeof human_id) == 0,
          "the human identity block moved to the new row");
    CHECK(sl::driver_of(w.rows[0]) == d10 && sl::driver_of(w.rows[4]) == d12 && sl::driver_of(w.rows[5]) == seat12_1,
          "every driver stays on his own row, so the old team keeps its drivers");
    CHECK(w.rows[4].vehicle_ref == car12 && w.rows[4].vehicle_customisation == sl::kRealTeamLivery && o.fixed_livery,
          "the car is kept and a 2026 seat with no livery gets the real team one");
    CHECK(w.rows[0].car_number == n10 && w.rows[4].car_number == n12, "car numbers stay with their drivers");
    CHECK(sl::same_key(w.rows[0].team_stat_id, key(10)) && sl::same_key(w.rows[4].team_stat_id, key(12)), "no row changes team");
    CHECK(w.owner_team() == sl::pack_key(key(12)), "the owner map names the new team");
    CHECK(sl::find_record(w.ctx.records, sl::pack_key(key(12))) < w.ctx.records.total &&
              sl::find_record(w.ctx.records, sl::pack_key(key(10))) >= w.ctx.records.total,
          "the owner record moved to the new team's key");
    CHECK(w.record_driver(key(12)) == d12, "the owner record holds the new seat's driver");
    CHECK(w.facility(10) == sl::kFacilityAiAuto && w.facility(12) == sl::kFacilityPlayer,
          "the old team's facilities go to the AI, the new team's to the player");

    sl::Outcome o2 = sl::execute(w.ctx, key(15), 0);
    CHECK(o2.error == sl::Error::ok && w.human_index() == 10 && w.facility(12) == sl::kFacilityAiAuto &&
              w.facility(15) == sl::kFacilityPlayer,
          "a second move works from the new team");
    sl::Outcome o3 = sl::execute(w.ctx, key(10), 0);
    CHECK(o3.error == sl::Error::ok && w.human_index() == 0 && w.owner_team() == sl::pack_key(key(10)) &&
              w.facility(10) == sl::kFacilityPlayer && w.humans() == 1,
          "moving back to the first team works");
    CHECK(sl::find_record(w.ctx.records, sl::pack_key(key(10))) < w.ctx.records.total, "its record is found again");
}

void new_team_move()
{
    World w;
    w.init(10, 1);
    CHECK(sl::same_key(w.rows[0].team_stat_id, key(10, 1)) && w.owner_team() == sl::pack_key(key(10, 1)),
          "a New Team player starts on a kind 1 team");
    sl::Outcome o = sl::execute(w.ctx, key(13), 0);
    CHECK(o.error == sl::Error::ok && o.from == key(10, 1) && w.human_index() == 6, "a kind 1 team moves to a kind 0 team");
    CHECK(w.owner_team() == sl::pack_key(key(13)) && sl::find_record(w.ctx.records, sl::pack_key(key(13))) < w.ctx.records.total,
          "the maps name the kind 0 team");
    CHECK(sl::kind_of(w.rows[0].team_stat_id) == 1 && sl::kind_of(w.rows[1].team_stat_id) == 1 && !sl::is_human(w.rows[0]) &&
              !sl::is_human(w.rows[1]),
          "the abandoned kind 1 team keeps its two rows, with no human");
    CHECK(w.facility(10) == sl::kFacilityAiAuto && w.facility(13) == sl::kFacilityPlayer,
          "the abandoned team is AI run, the new team the player's");
    sl::Outcome back = sl::execute(w.ctx, key(10, 1), 0);
    CHECK(back.error == sl::Error::ok && w.human_index() == 0 && w.owner_team() == sl::pack_key(key(10, 1)),
          "the player can return to the kind 1 team");
}

void release_old()
{
    World w;
    w.init(10);
    sl::Outcome o = sl::execute(w.ctx, key(12), sl::kReleaseOld);
    CHECK(o.error == sl::Error::ok && o.old_rows.size() == 2 && o.old_rows[0] == 0 && o.old_rows[1] == 1,
          "release_old lists both rows of the old team, including the player's former row");
    CHECK(w.humans() == 1 && w.human_index() == 4, "the move itself is the same");
    World v;
    v.init(10);
    sl::Outcome p = sl::execute(v.ctx, key(12), 0);
    CHECK(p.old_rows.empty(), "without release_old no row is listed");
}

void rollbacks()
{
    {
        World w;
        w.init(10);
        auto before = w.image();
        w.fac_data[2][0x28] = 0x77;
        auto before_broken = w.image();
        sl::Outcome o = sl::execute(w.ctx, key(12), 0);
        CHECK(o.error == sl::Error::facilities_team_not_found, "a facilities map without the destination fails");
        CHECK(w.image() == before_broken && !before.empty(), "and everything written before it is put back");
    }
    {
        World w;
        w.init(10);
        w.owner_entries[0][0x4b] = 0;
        auto before = w.image();
        sl::Outcome o = sl::execute(w.ctx, key(12), 0);
        CHECK(o.error == sl::Error::owner_map_not_found && w.image() == before,
              "an owner map without the human entry fails whole");
    }
    {
        World w;
        w.init(10);
        w.owner_slots.assign(kCap, nullptr);
        w.owner_ctrl.assign(kCap, 0);
        w.rebind();
        w.ctx.owners.count = 0;
        auto before = w.image();
        sl::Outcome o = sl::execute(w.ctx, key(12), 0);
        CHECK(o.error == sl::Error::owner_map_missing && w.image() == before, "an empty owner map fails whole");
    }
    {
        World w;
        w.init(10);
        for (auto &s : w.rec_slots)
            s = nullptr;
        for (auto &c : w.rec_ctrl)
            c = 0;
        auto before = w.image();
        sl::Outcome o = sl::execute(w.ctx, key(12), 0);
        CHECK(o.error == sl::Error::owner_record_not_found && w.image() == before,
              "a record map without the old team's record fails whole");
    }
    {
        World w;
        w.init(10);
        w.ctx.records.mask = 0;
        auto before = w.image();
        sl::Outcome o = sl::execute(w.ctx, key(12), 0);
        CHECK(o.error == sl::Error::owner_record_map_invalid && w.image() == before, "an unreadable record map fails whole");
    }
}

void shared_record()
{
    World w;
    w.init(10);
    w.add_record(key(12), 4242);
    uint32_t d12 = sl::driver_of(w.rows[4]);
    uint32_t d10 = sl::driver_of(w.rows[0]);
    sl::Outcome o = sl::execute(w.ctx, key(12), 0);
    CHECK(o.error == sl::Error::ok && o.records_swapped, "a destination that has a record trades records with the old team");
    CHECK(w.record_driver(key(12)) == d12 && w.record_driver(key(10)) == d10,
          "each team's record holds its own seat driver, the player's record is under the new team");
    uint8_t *e12 = w.rec_slots[sl::find_record(w.ctx.records, sl::pack_key(key(12)))];
    uint64_t marker = 0;
    std::memcpy(&marker, e12 + 0x10, sizeof marker);
    CHECK(marker == 0xC0DE0001u, "the control block travels with the record");
    auto after = w.image();
    sl::Outcome back = sl::execute(w.ctx, key(10), 0);
    CHECK(back.error == sl::Error::ok && w.record_driver(key(10)) == d10, "moving back swaps them again");
    (void)after;
}

void collisions()
{
    for (uint64_t mult : {0x9e3779b97f4a7c15ull, 0xff51afd7ed558ccdull, 0x2545f4914f6cdd1dull, 0xc4ceb9fe1a85ec53ull}) {
        World w;
        w.teams = 14;
        w.init(10);
        w.ctx.records.hash_mult = mult;
        w.rec_slots.assign(kCap, nullptr);
        w.rec_ctrl.assign(kCap, 0);
        w.rec_entries.clear();
        w.rec_bodies.clear();
        w.rebind();
        w.add_record(key(10), sl::team_key(100));
        for (uint32_t s = 11; s < 24; s += 2)
            w.add_record(key(s), 5000 + s);
        w.add_record(key(77, 1), 9);
        sl::Outcome o = sl::execute(w.ctx, key(12), 0);
        CHECK(o.error == sl::Error::ok, "a move through a crowded record map works");
        bool all = true;
        for (uint32_t s = 11; s < 24; s += 2)
            if (s != 12 && sl::find_record(w.ctx.records, sl::pack_key(key(s))) >= w.ctx.records.total)
                all = false;
        all = all && sl::find_record(w.ctx.records, sl::pack_key(key(77, 1))) < w.ctx.records.total;
        CHECK(all, "the other records are all still found after the shift");
    }
}

void offers_flow()
{
    ol::Event e;
    e.forced = false;
    e.offers = {{1, 0, "Alpha", "a"}, {2, 0, "Beta", ""}, {3, 1, "Gamma", "c"}};
    CHECK(ol::valid(e), "three offers are valid");
    CHECK(ol::heading(e) == "Team Principal offers (1 of 3)", "heading counts the offers");
    CHECK(ol::body(e).find("> 1. Alpha - a") != std::string::npos, "the current offer is marked");
    CHECK(ol::no_label(e) == "Next offer", "no button moves on");
    CHECK(ol::answer(e, false) == ol::Step::show && e.index == 1, "no goes to the next offer");
    CHECK(ol::answer(e, false) == ol::Step::show && e.index == 2, "no goes to the last offer");
    CHECK(ol::no_label(e) == "Stay", "a voluntary last offer says stay");
    CHECK(ol::answer(e, false) == ol::Step::dismissed, "stay dismisses a voluntary event");
    e.index = 1;
    CHECK(ol::answer(e, true) == ol::Step::accept && e.index == 1, "yes accepts the offer on screen");
    e.forced = true;
    e.index = 2;
    CHECK(ol::no_label(e) == "Next offer", "a forced event never says stay");
    CHECK(ol::answer(e, false) == ol::Step::show && e.index == 0, "a forced event wraps round");
    CHECK(ol::move_failed(e, "x") == ol::Failed::retry, "a first failure retries");
    ol::move_failed(e, "x");
    CHECK(ol::move_failed(e, "x") == ol::Failed::give_up, "the third failure gives up");
    CHECK(ol::body(e).find("did not go through") != std::string::npos, "the failure shows in the text");
    ol::Event bad;
    CHECK(!ol::valid(bad), "no offers is invalid");
    bad.offers = {{0x3fff, 0, "x", ""}};
    CHECK(!ol::valid(bad), "a team key out of range is invalid");
}

}

int main()
{
    offers_flow();
    keys();
    guards();
    adopted_move();
    new_team_move();
    release_old();
    rollbacks();
    shared_record();
    collisions();
    printf("%d checks, %d failed\n", checks, failures);
    return failures ? 1 : 0;
}
