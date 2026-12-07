#pragma once

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>
#include <vector>

// The Team Principal move of a My Team career (switch.cpp), apart from the game so the host test can run it on buffers.
//
// What the running career keys the player's team on (docs/std/systems/my-team.md, research by the My Team lanes):
// - the human entrant row (EntrantRecord +0x4b bit 0x10), 0x88 bytes each in the career entity's vector;
// - OwnerSetupComponent +0x348: a map from the user identity to the packed u16 team key (entry +0x50, stat | kind << 14);
// - OwnerSetupComponent +0x3a8: the team_owners robin-hood node map, packed team key -> owner record (entry +0x08 the
//   record, +0x10 its control block), the record's +0x130 holding the owner's driver key;
// - MyTeamFacilitiesComponent +0x290: per team facility data, +0x2c the ai_auto flag (0x0101 the AI runs it, 0 the player).
// Everything else (bank account, resource points wallet, R&D trees, facilities, sponsor records, cost cap, renown) is
// kept per team key, so it stays with its team: moving the human row moves the player to the destination's bank, RP,
// R&D and facilities, which is what a Team Principal move means.
//
// The move swaps the 68-byte identity block (+0x08..+0x4b: the user identity and ordinal_flags with the human bit)
// between the player's row and a race seat of the destination; every other field stays on its own row, so the old team
// keeps its two drivers and car (now AI run) and the destination's driver in that seat becomes the player's row. The
// owner maps are re-pointed, the old team's facilities go back to the AI and the destination's to the player. The
// destination's owner record, when it has one (the player was there before), trades places with the old team's.
// Any failure puts back everything written before it.
//
// An old team that is about to close is released after the move (flag release_old): every row still on it becomes a
// teamless free agent, as the game releases a driver, so the old team holds no row at all and a slot close can take it.
namespace career::my_team::switch_logic {

constexpr uint32_t kNoKey = 0x3fff0000u;
constexpr uint32_t kHumanBit = 0x10000000u;
constexpr uint32_t kRealTeamLivery = 0x00000000u;
constexpr uint16_t kFacilityAiAuto = 0x0101u;
constexpr uint16_t kFacilityPlayer = 0x0000u;
constexpr uint32_t kReleaseOld = 1;
constexpr uint32_t kKnownFlags = kReleaseOld;

constexpr size_t kEntrantRecordSize = 0x88;
constexpr size_t kIdentityOffset = 0x08;
constexpr size_t kIdentityBlockBytes = 0x44;
constexpr size_t kMaxEntrants = 256;
constexpr size_t kMaxMapSlots = 512;
constexpr size_t kOwnerEntryRecord = 0x08;
constexpr size_t kOwnerEntryControl = 0x10;
constexpr size_t kOwnerEntryTail = 0x18;
constexpr size_t kOwnerRecordDriver = 0x130;

struct Row {
    uint64_t vtable = 0;
    uint8_t identity[0x40] = {};
    uint32_t ordinal_flags = 0;
    uint8_t _pad_0x4c[0x4] = {};
    uint8_t id_lo = 0;
    uint8_t _pad_0x51 = 0;
    uint16_t id_hi = 0x3fff;
    uint32_t driver_customisation = 0;
    uint32_t team_stat_id = kNoKey;
    uint32_t vehicle_ref = kNoKey;
    uint32_t driver_reg_value = kNoKey;
    uint32_t vehicle_customisation = kNoKey;
    uint32_t badge_stat_id = kNoKey;
    uint8_t _pad_0x6c[0x4] = {};
    uint64_t subobj_vtable = 0;
    uint32_t const_ffff0012 = 0xffff0012u;
    uint8_t _pad_0x7c[0x4] = {};
    uint16_t team_position = 0;
    uint8_t _pad_0x82 = 0;
    uint8_t car_number = 0xff;
    uint8_t _pad_0x84[0x4] = {};
};
static_assert(sizeof(Row) == kEntrantRecordSize);
static_assert(offsetof(Row, identity) == kIdentityOffset);
static_assert(offsetof(Row, ordinal_flags) == 0x48);
static_assert(offsetof(Row, id_lo) == 0x50);
static_assert(offsetof(Row, team_stat_id) == 0x58);
static_assert(offsetof(Row, vehicle_ref) == 0x5c);
static_assert(offsetof(Row, vehicle_customisation) == 0x64);
static_assert(offsetof(Row, team_position) == 0x80);
static_assert(offsetof(Row, car_number) == 0x83);

inline uint32_t team_key(uint32_t stat, uint32_t kind = 0) { return (stat << 16) | (kind & 0xffu); }
inline uint32_t stat_of(uint32_t key) { return key >> 16; }
inline uint32_t kind_of(uint32_t key) { return key & 0xffu; }
inline bool is_none(uint32_t key) { return (key & 0xffff0000u) == kNoKey; }
inline bool same_key(uint32_t a, uint32_t b) { return ((a ^ b) & 0xffff00ffu) == 0; }
inline bool is_human(const Row &r) { return (r.ordinal_flags & kHumanBit) != 0; }
inline bool has_car(const Row &r) { return !is_none(r.vehicle_ref); }
inline int position_of(const Row &r) { return (r.team_position >> 8) ? int(r.team_position & 0xffu) : -1; }

inline uint32_t driver_of(const Row &r)
{
    uint32_t v = 0;
    std::memcpy(&v, &r.id_lo, sizeof v);
    return v;
}

inline uint16_t pack_key(uint32_t key) { return static_cast<uint16_t>((key >> 16) | ((key & 0x3u) << 14)); }
inline uint32_t unpack_key(uint16_t packed) { return (uint32_t(packed & 0x3fffu) << 16) | uint32_t((packed >> 14) & 0x3u); }

inline bool valid_team_key(uint32_t key) { return !is_none(key) && kind_of(key) < 2 && stat_of(key) < 0x3fffu; }

enum class Error {
    ok,
    bad_request,
    same_team,
    invalid_team_key,
    entity_busy,
    no_human_entrant,
    multiple_human_entrants,
    target_team_no_seat,
    owner_map_missing,
    owner_map_not_found,
    owner_record_map_invalid,
    owner_record_not_found,
    owner_record_rekey_failed,
    owner_record_unverified,
    facilities_map_invalid,
    facilities_team_not_found,
};

inline const char *error_name(Error e)
{
    switch (e) {
    case Error::ok:
        return "ok";
    case Error::bad_request:
        return "unknown flags in the request";
    case Error::same_team:
        return "the destination is already the player's team";
    case Error::invalid_team_key:
        return "the destination is not a team key";
    case Error::entity_busy:
        return "the career is updating its entrants";
    case Error::no_human_entrant:
        return "no human entrant row";
    case Error::multiple_human_entrants:
        return "more than one human entrant row";
    case Error::target_team_no_seat:
        return "the destination has no AI race seat with a car";
    case Error::owner_map_missing:
        return "the owner team map is unreadable";
    case Error::owner_map_not_found:
        return "the owner team map has no entry for the player's team";
    case Error::owner_record_map_invalid:
        return "the owner record map is unreadable";
    case Error::owner_record_not_found:
        return "the owner record map has no record for the player's team";
    case Error::owner_record_rekey_failed:
        return "the owner record map ran out of room";
    case Error::owner_record_unverified:
        return "the owner record map did not read back as written";
    case Error::facilities_map_invalid:
        return "the facilities map is unreadable";
    case Error::facilities_team_not_found:
        return "the facilities map lacks the old or the new team";
    }
    return "unknown";
}

struct Plan {
    Error error = Error::ok;
    int human = -1;
    int target = -1;
    uint32_t from = kNoKey;
    uint32_t to = kNoKey;
    uint32_t old_driver = 0;
    uint32_t new_driver = 0;
    bool fix_livery = false;
    std::vector<int> old_rows;
};

inline Plan plan(const Row *rows, size_t count, uint32_t to_team, uint32_t flags, bool entity_busy)
{
    Plan p;
    if (flags & ~kKnownFlags) {
        p.error = Error::bad_request;
        return p;
    }
    if (entity_busy) {
        p.error = Error::entity_busy;
        return p;
    }
    if (!valid_team_key(to_team)) {
        p.error = Error::invalid_team_key;
        return p;
    }
    if (!rows || count == 0 || count > kMaxEntrants) {
        p.error = Error::no_human_entrant;
        return p;
    }
    int humans = 0;
    for (size_t i = 0; i < count; ++i)
        if (is_human(rows[i])) {
            ++humans;
            p.human = int(i);
        }
    if (humans == 0) {
        p.error = Error::no_human_entrant;
        return p;
    }
    if (humans > 1) {
        p.error = Error::multiple_human_entrants;
        return p;
    }
    p.from = rows[p.human].team_stat_id;
    p.to = to_team;
    if (!valid_team_key(p.from)) {
        p.error = Error::no_human_entrant;
        return p;
    }
    if (same_key(p.from, to_team)) {
        p.error = Error::same_team;
        return p;
    }
    int best = -1, best_pos = 999;
    for (size_t i = 0; i < count; ++i) {
        const Row &r = rows[i];
        if (is_human(r) || !same_key(r.team_stat_id, to_team) || !has_car(r))
            continue;
        int pos = position_of(r);
        if (pos >= 0 && pos <= 1 && pos < best_pos)
            best_pos = pos, best = int(i);
    }
    if (best < 0) {
        p.error = Error::target_team_no_seat;
        return p;
    }
    p.target = best;
    p.old_driver = driver_of(rows[p.human]);
    p.new_driver = driver_of(rows[p.target]);
    p.fix_livery = is_none(rows[p.target].vehicle_customisation);
    if (flags & kReleaseOld)
        for (size_t i = 0; i < count; ++i)
            if (same_key(rows[i].team_stat_id, p.from))
                p.old_rows.push_back(int(i));
    return p;
}

struct SwapUndo {
    int human = -1, target = -1;
    uint32_t prev_livery = kNoKey;
    bool applied = false;
};

inline void swap_identity(Row &a, Row &b)
{
    uint8_t tmp[kIdentityBlockBytes];
    std::memcpy(tmp, reinterpret_cast<const uint8_t *>(&a) + kIdentityOffset, kIdentityBlockBytes);
    std::memcpy(reinterpret_cast<uint8_t *>(&a) + kIdentityOffset, reinterpret_cast<const uint8_t *>(&b) + kIdentityOffset,
                kIdentityBlockBytes);
    std::memcpy(reinterpret_cast<uint8_t *>(&b) + kIdentityOffset, tmp, kIdentityBlockBytes);
}

inline SwapUndo apply_swap(Row *rows, const Plan &p)
{
    SwapUndo u;
    if (p.error != Error::ok || !rows || p.human < 0 || p.target < 0)
        return u;
    Row &a = rows[p.human];
    Row &b = rows[p.target];
    u.human = p.human;
    u.target = p.target;
    u.prev_livery = b.vehicle_customisation;
    swap_identity(a, b);
    if (p.fix_livery)
        b.vehicle_customisation = kRealTeamLivery;
    u.applied = true;
    return u;
}

inline void undo_swap(Row *rows, const SwapUndo &u)
{
    if (!u.applied || !rows)
        return;
    swap_identity(rows[u.human], rows[u.target]);
    rows[u.target].vehicle_customisation = u.prev_livery;
}

struct OwnerMap {
    uint8_t **slots = nullptr;
    uint8_t *ctrl = nullptr;
    size_t total = 0;
    uint64_t count = 0;
};

struct OwnerMapUndo {
    uint8_t *entry = nullptr;
    uint16_t prev = 0;
    bool applied = false;
};

inline Error repoint_owner(const OwnerMap &m, uint32_t from, uint32_t to, OwnerMapUndo &u)
{
    u = {};
    if (!m.slots || !m.ctrl || m.total == 0 || m.total > kMaxMapSlots || m.count == 0)
        return Error::owner_map_missing;
    uint16_t want_from = pack_key(from), want_to = pack_key(to);
    for (size_t i = 0; i < m.total; ++i) {
        if (m.ctrl[i] == 0 || !m.slots[i])
            continue;
        uint8_t *entry = m.slots[i];
        uint16_t cur = 0;
        std::memcpy(&cur, entry + 0x50, sizeof cur);
        if ((entry[0x4b] & 0x10u) && cur == want_from) {
            u.entry = entry;
            u.prev = cur;
            std::memcpy(entry + 0x50, &want_to, sizeof want_to);
            u.applied = true;
            return Error::ok;
        }
    }
    return Error::owner_map_not_found;
}

inline void undo_repoint(const OwnerMapUndo &u)
{
    if (u.applied && u.entry)
        std::memcpy(u.entry + 0x50, &u.prev, sizeof u.prev);
}

struct RecordMap {
    uint64_t hash_mult = 0;
    uint8_t **slots = nullptr;
    uint8_t *ctrl = nullptr;
    size_t total = 0;
    uint64_t count = 0;
    uint64_t mask = 0;
    uint32_t dist_inc = 0;
    uint8_t shift = 0;
};

struct Hash {
    size_t idx = 0;
    uint32_t info = 0;
};

inline Hash hash_record_key(const RecordMap &m, uint16_t packed)
{
    uint64_t h = uint64_t(packed) * m.hash_mult;
    h = (h >> 33) ^ h;
    uint32_t info = m.dist_inc + ((static_cast<uint32_t>(h) & 0x1fu) >> (m.shift & 0x3fu));
    return {static_cast<size_t>((h >> 5) & m.mask), info};
}

inline size_t find_record(const RecordMap &m, uint16_t packed)
{
    if (!m.slots || !m.ctrl || m.total == 0 || m.mask == 0 || m.dist_inc == 0)
        return m.total;
    auto [idx, info] = hash_record_key(m, packed);
    while (idx < m.total && info <= m.ctrl[idx]) {
        if (info == m.ctrl[idx] && m.slots[idx]) {
            uint16_t k = 0;
            std::memcpy(&k, m.slots[idx], sizeof k);
            if (k == packed)
                return idx;
        }
        ++idx;
        info += m.dist_inc;
    }
    return m.total;
}

struct RecordUndo {
    bool applied = false;
    bool swapped = false;
    std::vector<uint8_t *> slots;
    std::vector<uint8_t> ctrl;
    uint8_t *entry = nullptr;
    uint16_t prev_key = 0;
    uint8_t *record = nullptr;
    uint32_t prev_driver = kNoKey;
    uint8_t *other_record = nullptr;
    uint32_t prev_other_driver = kNoKey;
    uint8_t *swap_a = nullptr, *swap_b = nullptr;
    uint8_t swap_a_tail[kOwnerEntryTail - kOwnerEntryRecord] = {};
    uint8_t swap_b_tail[kOwnerEntryTail - kOwnerEntryRecord] = {};
};

inline bool valid_record_map(const RecordMap &m)
{
    return m.slots && m.ctrl && m.total != 0 && m.total <= kMaxMapSlots && m.count != 0 && m.mask != 0 && m.dist_inc != 0 &&
           m.mask + 1 <= m.total;
}

inline uint8_t *record_of(uint8_t *entry)
{
    uint8_t *rec = nullptr;
    std::memcpy(&rec, entry + kOwnerEntryRecord, sizeof rec);
    return rec;
}

inline Error rekey_records(const RecordMap &m, uint32_t from, uint32_t to, uint32_t new_driver, uint32_t old_driver,
                           RecordUndo &u)
{
    u = {};
    if (!valid_record_map(m))
        return Error::owner_record_map_invalid;
    uint16_t pf = pack_key(from), pt = pack_key(to);
    size_t from_idx = find_record(m, pf);
    if (from_idx >= m.total)
        return Error::owner_record_not_found;
    size_t to_idx = find_record(m, pt);
    if (to_idx < m.total) {
        uint8_t *ef = m.slots[from_idx], *et = m.slots[to_idx];
        u.swapped = true;
        u.swap_a = ef;
        u.swap_b = et;
        constexpr size_t n = kOwnerEntryTail - kOwnerEntryRecord;
        std::memcpy(u.swap_a_tail, ef + kOwnerEntryRecord, n);
        std::memcpy(u.swap_b_tail, et + kOwnerEntryRecord, n);
        uint8_t tmp[n];
        std::memcpy(tmp, ef + kOwnerEntryRecord, n);
        std::memcpy(ef + kOwnerEntryRecord, et + kOwnerEntryRecord, n);
        std::memcpy(et + kOwnerEntryRecord, tmp, n);
        if (uint8_t *rec = record_of(et)) {
            u.record = rec;
            std::memcpy(&u.prev_driver, rec + kOwnerRecordDriver, sizeof u.prev_driver);
            std::memcpy(rec + kOwnerRecordDriver, &new_driver, sizeof new_driver);
        }
        if (uint8_t *rec = record_of(ef)) {
            u.other_record = rec;
            std::memcpy(&u.prev_other_driver, rec + kOwnerRecordDriver, sizeof u.prev_other_driver);
            std::memcpy(rec + kOwnerRecordDriver, &old_driver, sizeof old_driver);
        }
        u.applied = true;
        return Error::ok;
    }
    u.slots.assign(m.slots, m.slots + m.total);
    u.ctrl.assign(m.ctrl, m.ctrl + m.total);
    uint8_t *entry = m.slots[from_idx];
    u.entry = entry;
    u.prev_key = pf;
    uint8_t *rec = record_of(entry);
    if (rec) {
        u.record = rec;
        std::memcpy(&u.prev_driver, rec + kOwnerRecordDriver, sizeof u.prev_driver);
    }
    size_t cur = from_idx;
    while (cur + 1 < m.total && m.ctrl[cur + 1] >= uint32_t(2u * m.dist_inc)) {
        m.slots[cur] = m.slots[cur + 1];
        m.ctrl[cur] = static_cast<uint8_t>(m.ctrl[cur + 1] - m.dist_inc);
        ++cur;
    }
    m.slots[cur] = nullptr;
    m.ctrl[cur] = 0;
    std::memcpy(entry, &pt, sizeof pt);
    if (rec)
        std::memcpy(rec + kOwnerRecordDriver, &new_driver, sizeof new_driver);
    auto [idx, info] = hash_record_key(m, pt);
    uint8_t *carry = entry;
    uint32_t carry_info = info;
    while (idx < m.total && carry_info <= 0xffu) {
        if (m.ctrl[idx] == 0) {
            m.slots[idx] = carry;
            m.ctrl[idx] = static_cast<uint8_t>(carry_info);
            u.applied = true;
            return Error::ok;
        }
        if (carry_info > m.ctrl[idx]) {
            std::swap(carry, m.slots[idx]);
            uint8_t was = m.ctrl[idx];
            m.ctrl[idx] = static_cast<uint8_t>(carry_info);
            carry_info = was;
        }
        ++idx;
        carry_info += m.dist_inc;
    }
    std::memcpy(m.slots, u.slots.data(), m.total * sizeof(uint8_t *));
    std::memcpy(m.ctrl, u.ctrl.data(), m.total);
    std::memcpy(entry, &pf, sizeof pf);
    if (rec)
        std::memcpy(rec + kOwnerRecordDriver, &u.prev_driver, sizeof u.prev_driver);
    u = {};
    return Error::owner_record_rekey_failed;
}

inline bool records_read_back(const RecordMap &m, uint32_t from, uint32_t to, bool swapped)
{
    size_t t = find_record(m, pack_key(to));
    size_t f = find_record(m, pack_key(from));
    return t < m.total && (swapped ? f < m.total : f >= m.total);
}

inline void undo_records(const RecordMap &m, const RecordUndo &u)
{
    if (!u.applied)
        return;
    if (u.swapped) {
        constexpr size_t n = kOwnerEntryTail - kOwnerEntryRecord;
        std::memcpy(u.swap_a + kOwnerEntryRecord, u.swap_a_tail, n);
        std::memcpy(u.swap_b + kOwnerEntryRecord, u.swap_b_tail, n);
        if (u.record)
            std::memcpy(u.record + kOwnerRecordDriver, &u.prev_driver, sizeof u.prev_driver);
        if (u.other_record)
            std::memcpy(u.other_record + kOwnerRecordDriver, &u.prev_other_driver, sizeof u.prev_other_driver);
        return;
    }
    if (u.record)
        std::memcpy(u.record + kOwnerRecordDriver, &u.prev_driver, sizeof u.prev_driver);
    if (u.entry)
        std::memcpy(u.entry, &u.prev_key, sizeof u.prev_key);
    if (m.slots && m.ctrl && u.slots.size() == m.total && u.ctrl.size() == m.total) {
        std::memcpy(m.slots, u.slots.data(), m.total * sizeof(uint8_t *));
        std::memcpy(m.ctrl, u.ctrl.data(), m.total);
    }
}

struct FacilityMap {
    uint8_t **slots = nullptr;
    uint8_t *ctrl = nullptr;
    size_t total = 0;
    uint64_t count = 0;
};

struct FacilityUndo {
    uint8_t *from_data = nullptr, *to_data = nullptr;
    uint16_t prev_from = 0, prev_to = 0;
    bool applied = false;
};

inline Error hand_facilities(const FacilityMap &m, uint32_t from, uint32_t to, FacilityUndo &u)
{
    u = {};
    if (!m.slots || !m.ctrl || m.total == 0 || m.total > kMaxMapSlots || m.count == 0)
        return Error::facilities_map_invalid;
    uint8_t *fd = nullptr, *td = nullptr;
    for (size_t i = 0; i < m.total; ++i) {
        if (m.ctrl[i] == 0 || !m.slots[i])
            continue;
        uint8_t *data = nullptr;
        std::memcpy(&data, m.slots[i] + 8, sizeof data);
        if (!data)
            continue;
        uint32_t key = 0;
        std::memcpy(&key, data + 0x28, sizeof key);
        if (same_key(key, from))
            fd = data;
        else if (same_key(key, to))
            td = data;
    }
    if (!fd || !td)
        return Error::facilities_team_not_found;
    u.from_data = fd;
    u.to_data = td;
    std::memcpy(&u.prev_from, fd + 0x2c, sizeof u.prev_from);
    std::memcpy(&u.prev_to, td + 0x2c, sizeof u.prev_to);
    uint16_t ai = kFacilityAiAuto, pl = kFacilityPlayer;
    std::memcpy(fd + 0x2c, &ai, sizeof ai);
    std::memcpy(td + 0x2c, &pl, sizeof pl);
    u.applied = true;
    return Error::ok;
}

inline void undo_facilities(const FacilityUndo &u)
{
    if (!u.applied)
        return;
    std::memcpy(u.from_data + 0x2c, &u.prev_from, sizeof u.prev_from);
    std::memcpy(u.to_data + 0x2c, &u.prev_to, sizeof u.prev_to);
}

struct Context {
    Row *rows = nullptr;
    size_t count = 0;
    bool busy = false;
    OwnerMap owners;
    RecordMap records;
    FacilityMap facilities;
};

struct Outcome {
    Error error = Error::ok;
    int human = -1;
    int target = -1;
    uint32_t from = kNoKey;
    uint32_t to = kNoKey;
    uint32_t old_driver = 0;
    uint32_t new_driver = 0;
    bool fixed_livery = false;
    bool records_swapped = false;
    std::vector<int> old_rows;
};

inline Outcome execute(Context &c, uint32_t to_team, uint32_t flags)
{
    Outcome out;
    Plan p = plan(c.rows, c.count, to_team, flags, c.busy);
    out.error = p.error;
    if (p.error != Error::ok)
        return out;
    SwapUndo swap = apply_swap(c.rows, p);
    OwnerMapUndo owner;
    if (Error e = repoint_owner(c.owners, p.from, p.to, owner); e != Error::ok) {
        undo_swap(c.rows, swap);
        out.error = e;
        return out;
    }
    RecordUndo rec;
    if (Error e = rekey_records(c.records, p.from, p.to, p.new_driver, p.old_driver, rec); e != Error::ok) {
        undo_repoint(owner);
        undo_swap(c.rows, swap);
        out.error = e;
        return out;
    }
    if (!records_read_back(c.records, p.from, p.to, rec.swapped)) {
        undo_records(c.records, rec);
        undo_repoint(owner);
        undo_swap(c.rows, swap);
        out.error = Error::owner_record_unverified;
        return out;
    }
    FacilityUndo fac;
    if (Error e = hand_facilities(c.facilities, p.from, p.to, fac); e != Error::ok) {
        undo_records(c.records, rec);
        undo_repoint(owner);
        undo_swap(c.rows, swap);
        out.error = e;
        return out;
    }
    out.human = p.human;
    out.target = p.target;
    out.from = p.from;
    out.to = p.to;
    out.old_driver = p.old_driver;
    out.new_driver = p.new_driver;
    out.fixed_livery = p.fix_livery;
    out.records_swapped = rec.swapped;
    out.old_rows = p.old_rows;
    return out;
}

}
