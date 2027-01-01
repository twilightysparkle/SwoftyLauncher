#pragma once

#include <cmath>
#include <cstdint>
#include <string>
#include <vector>

// What the adoption decides from plain values (adopt.cpp; native/test/my_team_adopt_test.cpp): the keys, which rows of
// the adopted team keep a seat, which one carries the team's real car, and the adoption's JSON.
namespace career::my_team::adopt_logic {

constexpr uint32_t NONE = 0xffffffffu;
constexpr uint32_t NO_KEY = 0x3fff0000u;

inline uint32_t team_key(uint32_t stat) { return stat << 16; }
inline uint32_t driver_key(uint32_t stat) { return stat << 16; }
inline bool same_team(uint32_t a, uint32_t b) { return ((a ^ b) & 0xffff00ffu) == 0; }
inline bool same_driver(uint32_t a, uint32_t b) { return ((a ^ b) & 0xffff00ffu) == 0; }
inline bool none(uint32_t key) { return (key & 0xffff0000u) == NO_KEY; }

struct Adoption {
    bool pending = false;
    bool applied = false;
    uint32_t team = 0;
    uint32_t teammate = NONE;
    uint32_t driver = NONE;
    std::string group;
    std::string path;
    uintptr_t wizard = 0;
    uint32_t option = 0;
    bool test = false;
};

enum class Loaded { nothing, building, done, dropped };

// The game builds a new career in the background and it loads while the wizard is still open, before or after the team
// pick: a My Team career with no save key and an adoption the creation has not used yet is that career, and keeps the
// pick. A dropped pick stays in `dropped` for the creation of the same wizard (for_create).
inline Loaded career_loaded(Adoption &state, Adoption &dropped, bool my_team, bool saved)
{
    if (!state.pending)
        return Loaded::nothing;
    if (state.path.empty() && my_team && !saved)
        return Loaded::building;
    Loaded out = state.path.empty() ? Loaded::dropped : Loaded::done;
    dropped = out == Loaded::dropped ? state : Adoption{};
    state = {};
    return out;
}

// The adoption the career about to be created takes: the pending one, else the pick this same wizard lost to a load.
inline Adoption for_create(const Adoption &state, const Adoption &dropped, uintptr_t wizard)
{
    if (state.pending)
        return state;
    return wizard && dropped.pending && dropped.wizard == wizard ? dropped : Adoption{};
}

struct Seat {
    uint32_t team = NO_KEY;
    uint32_t driver = NO_KEY;
    uint32_t vehicle = NO_KEY;
    bool human = false;
    bool reserve = false;
};

struct Plan {
    int player = -1;
    int seat = -1;
    int recruit = -1;
    bool seated_elsewhere = false;
    uint32_t player_driver = NO_KEY;
    uint32_t keep = NO_KEY;
    std::vector<uint32_t> release;
};

// player: the team's human row. seat: the first other row on the team that holds a game database car (kind 0), not the
// created My Team car the game added for the career: its car, livery and badge become the team's. keep: the requested
// teammate's row when the team has one, else his teamless row (recruit: the game seated the player in his place), else
// his row on another team (recruit, seated_elsewhere: line_up moves him to the adopted team, the way a teamless
// recruit is; a race row is taken before a reserve row, and the other team's seat stays empty until the season's own
// line-up fills it), else the seat row's driver. Every other race row on the team is released; a reserve row (no car,
// team position 2 or more) stays.
inline Plan plan(const std::vector<Seat> &rows, uint32_t team, uint32_t teammate, uint32_t created_vehicle)
{
    Plan p;
    for (size_t i = 0; i < rows.size(); i++) {
        const Seat &r = rows[i];
        if (!same_team(r.team, team))
            continue;
        if (r.human && p.player < 0) {
            p.player = int(i);
            p.player_driver = r.driver;
        } else if (!r.human && p.seat < 0 && !none(r.vehicle) && (r.vehicle & 0xff) == 0 && r.vehicle != created_vehicle) {
            p.seat = int(i);
        }
    }
    if (teammate != NONE)
        for (auto &r : rows)
            if (same_team(r.team, team) && !r.human && same_driver(r.driver, teammate)) {
                p.keep = r.driver;
                break;
            }
    if (teammate != NONE && none(p.keep))
        for (size_t i = 0; i < rows.size(); i++)
            if (!rows[i].human && none(rows[i].team) && same_driver(rows[i].driver, teammate)) {
                p.recruit = int(i);
                p.keep = rows[i].driver;
                break;
            }
    if (teammate != NONE && none(p.keep))
        for (int pass = 0; pass < 2 && none(p.keep); pass++)
            for (size_t i = 0; i < rows.size(); i++)
                if (!rows[i].human && !none(rows[i].team) && !same_team(rows[i].team, team) &&
                    same_driver(rows[i].driver, teammate) && (pass == 1 || !rows[i].reserve)) {
                    p.recruit = int(i);
                    p.seated_elsewhere = true;
                    p.keep = rows[i].driver;
                    break;
                }
    if (none(p.keep) && p.seat >= 0)
        p.keep = rows[size_t(p.seat)].driver;
    for (auto &r : rows)
        if (same_team(r.team, team) && !r.human && !r.reserve && !same_driver(r.driver, p.keep))
            p.release.push_back(r.driver);
    return p;
}

// The adopted team's two race drivers decide who the player is: the player races as the team's driver who is not the
// picked teammate, and the teammate is the driver the game must keep out of the player's seat (setup record +0xf0).
// With no teammate picked, or one who is not in either seat, the player takes seat 0 and seat 1 stays.
// A requested driver (adopt's "driver", such as a historic season's real seat 0 driver who is not on the stock grid
// team) is the player whatever the seats hold; the teammate is then the requested one, else the seat driver who is not
// the player (seat 0 first).
struct Drivers {
    uint32_t player = NO_KEY;
    uint32_t teammate = NO_KEY;
};

inline Drivers drivers(uint32_t seat0, uint32_t seat1, uint32_t teammate, uint32_t driver = NONE)
{
    if (driver != NONE && !none(driver)) {
        if (teammate != NONE && !none(teammate) && !same_driver(teammate, driver))
            return {driver, teammate};
        uint32_t other = !none(seat0) && !same_driver(seat0, driver) ? seat0 : seat1;
        return {driver, none(other) || same_driver(other, driver) ? NO_KEY : other};
    }
    if (teammate != NONE && !none(seat0) && !none(seat1)) {
        if (same_driver(teammate, seat0))
            return {seat1, seat0};
        if (same_driver(teammate, seat1))
            return {seat0, seat1};
    }
    if (!none(seat0))
        return {seat0, seat1};
    return {seat1, NO_KEY};
}

// The team position field (high byte set = valid, low byte = seat 0 or 1) for the teammate: the other seat when the
// player already holds his or the teammate has none.
inline uint16_t other_seat(uint16_t field, int pos, int player_pos)
{
    if (player_pos < 0 || player_pos > 1 || (pos >= 0 && pos != player_pos))
        return field;
    return uint16_t((pos < 0 ? 0x0100u : field & 0xff00u) | uint16_t(player_pos ^ 1));
}

// A kind-0 team is a game database team; the stock team icons (Konnersport, Zenith) are database teams too but are the
// game's own My Team picks, not an adopted grid team.
inline bool existing(uint32_t kind, const std::string &label)
{
    return kind == 0 && !label.empty() && label.rfind("konnersport", 0) != 0 && label.rfind("zenith", 0) != 0;
}

inline std::string quoted(const std::string &s)
{
    std::string out = "\"";
    for (char c : s) {
        if (c == '"' || c == '\\')
            out += '\\';
        if (static_cast<unsigned char>(c) >= 0x20)
            out += c;
    }
    return out + "\"";
}

struct GridDriver {
    uint32_t stat = NONE;
    std::string label, name;
};

struct GridTeam {
    uint32_t stat = NONE;
    std::string label, name;
    std::vector<GridDriver> drivers;
};

// One seat of an entrant list: its team gets a row the first time it appears, and each driver is listed once.
inline void add_seat(std::vector<GridTeam> &teams, const GridTeam &team, const GridDriver &driver)
{
    if (team.label.empty() || driver.label.empty())
        return;
    GridTeam *t = nullptr;
    for (auto &x : teams)
        if (x.label == team.label)
            t = &x;
    if (!t) {
        teams.push_back({team.stat, team.label, team.name, {}});
        t = &teams.back();
    }
    for (auto &d : t->drivers)
        if (d.label == driver.label)
            return;
    t->drivers.push_back(driver);
}

// The label of labels that names want: the same label, else the first that starts with it, else the first that holds it.
inline std::string closest(const std::vector<std::string> &labels, const std::string &want)
{
    for (int pass = 0; pass < 3; pass++)
        for (auto &l : labels)
            if (pass == 0 ? l == want : pass == 1 ? l.rfind(want, 0) == 0 : l.find(want) != std::string::npos)
                return l;
    return {};
}

inline std::string grid_json(const std::vector<GridTeam> &teams)
{
    auto stat = [](uint32_t s) { return s == NONE ? std::string("null") : std::to_string(s); };
    std::string out = "[";
    for (auto &t : teams) {
        out += std::string(out.size() > 1 ? "," : "") + "{\"team\":" + stat(t.stat) + ",\"label\":" + quoted(t.label) +
               ",\"name\":" + quoted(t.name) + ",\"drivers\":[";
        for (size_t i = 0; i < t.drivers.size(); i++)
            out += std::string(i ? "," : "") + "{\"driver\":" + stat(t.drivers[i].stat) +
                   ",\"label\":" + quoted(t.drivers[i].label) + ",\"name\":" + quoted(t.drivers[i].name) + "}";
        out += "]}";
    }
    return out + "]";
}

struct Offer {
    int16_t id = -1;
    uint32_t bonus = 0;
    bool scaled = false;
    float modifier = 0.0f;
    bool locked = false;
};

inline int64_t offer_bonus(const Offer &o)
{
    if (!o.scaled)
        return o.bonus;
    float v = (o.modifier * float(o.bonus) + float(o.bonus)) / 1000.0f;
    return int64_t(std::trunc(v + std::copysign(0.49999997f, v))) * 1000;
}

inline int first_offer(const std::vector<Offer> &offers)
{
    int best = -1;
    for (size_t i = 0; i < offers.size(); i++)
        if (offers[i].id >= 0 && !offers[i].locked && (best < 0 || offer_bonus(offers[i]) > offer_bonus(offers[size_t(best)])))
            best = int(i);
    return best;
}

constexpr uint8_t DRIVER_SIGNING_BONUS = 16;

inline bool waived(uint8_t type, uintptr_t account, uintptr_t from, uintptr_t to)
{
    return type == DRIVER_SIGNING_BONUS && from && account >= from && account < to;
}

// The sponsor's livery pass (Career_MyTeam_ApplyLiveryDriverCustomisations) reads the human row's vehicle customisation
// and faults on one that is none. It is skipped while an adopted career is created (building), for the adopted team's key
// by the live read, for that key by the answer latched when the adoption was known while the live read fails (the season
// transition rebuilds the rows), for any key in an adopted career whose human row cannot be read, and for any career whose
// human row holds no customisation.
enum class KitSkip { none, building, adopted, latched, unread, no_customisation };

struct KitState {
    bool building = false;
    bool live_read = false;
    bool live_existing = false;
    uint32_t live_team = NO_KEY;
    bool latched = false;
    uint32_t latched_team = NO_KEY;
    bool row_read = false;
    uint32_t human_customisation = NO_KEY;
};

inline KitSkip kit_skip(const KitState &s, uint32_t key)
{
    if (s.building)
        return KitSkip::building;
    if (s.live_read && s.live_existing && same_team(s.live_team, key))
        return KitSkip::adopted;
    if (!s.live_read && s.latched && same_team(s.latched_team, key))
        return KitSkip::latched;
    if (!s.row_read && (s.latched || (s.live_read && s.live_existing)))
        return KitSkip::unread;
    if (s.row_read && none(s.human_customisation))
        return KitSkip::no_customisation;
    return KitSkip::none;
}

constexpr uint32_t CATCH_UP_TRIES = 7;
constexpr uint8_t TITLE_SLOT = 0;
constexpr uint8_t CORPORATE_INCOME = 2, SPONSOR_PAYMENT = 4, RUNNING_COST = 11, DRIVER_SALARY = 17;

inline bool started(const std::vector<uint8_t> &types)
{
    for (uint8_t t : types)
        if (t == CORPORATE_INCOME || t == SPONSOR_PAYMENT || t == RUNNING_COST || t == DRIVER_SALARY)
            return true;
    return false;
}

struct Threshold {
    float renown = 0.0f;
    float tier = 0.0f;
};

inline std::vector<size_t> reached(const std::vector<Threshold> &all, float renown, const std::vector<float> &passed)
{
    std::vector<size_t> out;
    for (size_t i = 0; i < all.size(); ++i) {
        bool seen = false;
        for (float p : passed)
            seen = seen || p == all[i].renown;
        if (!seen && all[i].renown <= renown)
            out.push_back(i);
    }
    return out;
}

struct Sponsor {
    int16_t id = -1;
    uint8_t slot = TITLE_SLOT;
    float tier = 0.0f;
};

inline std::vector<int16_t> discoverable(const std::vector<Sponsor> &all, float tier, const std::vector<int16_t> &owned)
{
    std::vector<int16_t> out;
    for (const Sponsor &s : all) {
        bool has = false;
        for (int16_t o : owned)
            has = has || o == s.id;
        if (s.id >= 0 && s.slot == TITLE_SLOT && s.tier == tier && !has)
            out.push_back(s.id);
    }
    return out;
}

inline std::string adoption_json(uint32_t team, const std::string &team_label, uint32_t teammate,
                                 const std::string &teammate_label, const std::string &group, const std::string &state,
                                 uint32_t driver = NONE, const std::string &driver_label = std::string())
{
    std::string out = "{\"team\":" + std::to_string(team) + ",\"team_label\":" + quoted(team_label);
    if (teammate != NONE)
        out += ",\"teammate\":" + std::to_string(teammate) + ",\"teammate_label\":" + quoted(teammate_label);
    if (driver != NONE)
        out += ",\"driver\":" + std::to_string(driver) + ",\"driver_label\":" + quoted(driver_label);
    return out + ",\"data_group\":" + quoted(group) + ",\"state\":" + quoted(state) + "}";
}

}
