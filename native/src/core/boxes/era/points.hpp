#pragma once

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <optional>
#include <string>
#include <vector>

#include "swofty_api.h"

namespace runtime::era {

// Points per box (content.package rules.points). A setup mode keeps its weekend structures in a vector at +0x190
// (begin +0x198, end +0x1a0, 0x88 each, the sprint flag at +0x80); a structure keeps its sessions at +0x00 (begin
// +0x08, end +0x10, 16 bytes each: +0x00 the parsed standings preset or 0, +0x08 the session id, 15-17 = race,
// race_2, race_3). The game resolves a session's standings label to a pointer into the game setup registry's preset
// vector (g_Game_Scenarios +0xe0: begin +0xe8, end +0xf0, 0x20 each) when it parses the mode, and the standings
// recompute reads the pointer live. A preset holds its points levels at +0x08 / +0x10 (0x18 each: +0x00 the
// fastest lap rule byte, +0x04 the bonus, +0x08 the points column, whose i32 values run from +0x08 to +0x10);
// level 0 is the full race, then the reduced_points_data rows. Presets carry no label, so the era picker finds the
// one the boot apply added for the box by its points (find_points_preset) and points the race sessions of every
// swofty_f1 mode's non-sprint structures at it, and with the switch on the main race of its sprint structures
// (PointsSwaps); the sprint itself keeps the game's points.
constexpr size_t MODE_WEEKENDS_BEGIN = 0x198, MODE_WEEKENDS_END = 0x1a0, WEEKEND_SIZE = 0x88, WEEKEND_SPRINT = 0x80;
constexpr size_t WEEKEND_SESSIONS_BEGIN = 0x08, WEEKEND_SESSIONS_END = 0x10, SESSION_SIZE = 0x10, SESSION_ID = 0x08;
constexpr size_t SCENARIOS_PRESETS_BEGIN = 0xe8, SCENARIOS_PRESETS_END = 0xf0, PRESET_SIZE = 0x20;
constexpr size_t PRESET_LEVELS_BEGIN = 0x08, PRESET_LEVELS_END = 0x10, LEVEL_SIZE = 0x18;
constexpr size_t LEVEL_RULE = 0x00, LEVEL_BONUS = 0x04, LEVEL_POINTS = 0x08, COLUMN_BEGIN = 0x08, COLUMN_END = 0x10;
constexpr uint32_t SESSION_RACE = 15, SESSION_RACE_3 = 17;
constexpr size_t WEEKENDS_MAX = 16, SESSIONS_MAX = 64, PRESETS_MAX = 4096, LEVELS_MAX = 8, PLACES_MAX = 64;

using Readable = std::function<bool(const void *, size_t)>;

struct PointsWant {
    std::vector<int32_t> full;
    std::vector<std::vector<int32_t>> reduced;
    int32_t bonus = 0;
    uint8_t rule = 0;
};

template <class T> inline bool peek(const Readable &ok, const void *base, size_t off, T &out)
{
    if (!base)
        return false;
    auto *p = static_cast<const uint8_t *>(base) + off;
    if (!ok(p, sizeof(T)))
        return false;
    std::memcpy(&out, p, sizeof(T));
    return true;
}

inline bool level_is(const Readable &ok, const uint8_t *level, const std::vector<int32_t> &points, int32_t bonus, uint8_t rule)
{
    uint8_t r = 0;
    int32_t b = 0;
    const uint8_t *column = nullptr, *begin = nullptr, *end = nullptr;
    if (!peek(ok, level, LEVEL_RULE, r) || !peek(ok, level, LEVEL_BONUS, b) || !peek(ok, level, LEVEL_POINTS, column) ||
        !peek(ok, column, COLUMN_BEGIN, begin) || !peek(ok, column, COLUMN_END, end))
        return false;
    if (r != rule || (rule && b != bonus) || end < begin || size_t(end - begin) != points.size() * 4 ||
        points.size() > PLACES_MAX || !ok(begin, size_t(end - begin)))
        return false;
    return !std::memcmp(begin, points.data(), points.size() * 4);
}

// The parsed preset whose full and reduced points, fastest lap rule and bonus are the box's, or nullptr.
inline const uint8_t *find_points_preset(const Readable &ok, const uint8_t *begin, const uint8_t *end, const PointsWant &want)
{
    if (!begin || end <= begin || size_t(end - begin) % PRESET_SIZE || size_t(end - begin) / PRESET_SIZE > PRESETS_MAX)
        return nullptr;
    for (const uint8_t *p = begin; p < end; p += PRESET_SIZE) {
        const uint8_t *lb = nullptr, *le = nullptr;
        if (!peek(ok, p, PRESET_LEVELS_BEGIN, lb) || !peek(ok, p, PRESET_LEVELS_END, le) || le < lb ||
            size_t(le - lb) % LEVEL_SIZE)
            continue;
        size_t levels = size_t(le - lb) / LEVEL_SIZE;
        if (!levels || levels > LEVELS_MAX || !level_is(ok, lb, want.full, want.bonus, want.rule))
            continue;
        bool same = true;
        for (size_t i = 1; i < levels && i <= want.reduced.size() && same; i++)
            same = level_is(ok, lb + i * LEVEL_SIZE, want.reduced[i - 1], want.bonus, want.rule);
        if (same)
            return p;
    }
    return nullptr;
}

// Whether a sprint weekend's main race takes the box's points. In a co-op career each game counts for itself and the two
// players' launchers may differ, so there it keeps the mode's points on both sides.
inline bool sprint_weekends_run(bool on, bool room_career) { return on && !room_career; }

// The race sessions (race, race_2, race_3) of a setup mode's non-sprint weekend structures that hold a preset, and with
// `sprint_weekends` the main race of each sprint structure: the last of its race sessions, when it lists two or more.
inline std::vector<uint64_t *> race_sessions(const Readable &ok, uint8_t *mode, bool sprint_weekends)
{
    std::vector<uint64_t *> out;
    uint8_t *wb = nullptr, *we = nullptr;
    if (!peek(ok, mode, MODE_WEEKENDS_BEGIN, wb) || !peek(ok, mode, MODE_WEEKENDS_END, we) || !wb || we < wb ||
        size_t(we - wb) % WEEKEND_SIZE || size_t(we - wb) / WEEKEND_SIZE > WEEKENDS_MAX)
        return out;
    for (uint8_t *w = wb; w < we; w += WEEKEND_SIZE) {
        uint8_t sprint = 1;
        uint8_t *sb = nullptr, *se = nullptr;
        if (!peek(ok, w, WEEKEND_SPRINT, sprint) || (sprint && !sprint_weekends) || !peek(ok, w, WEEKEND_SESSIONS_BEGIN, sb) ||
            !peek(ok, w, WEEKEND_SESSIONS_END, se) || !sb || se < sb || size_t(se - sb) % SESSION_SIZE ||
            size_t(se - sb) / SESSION_SIZE > SESSIONS_MAX)
            continue;
        std::vector<uint64_t *> races;
        for (uint8_t *s = sb; s < se; s += SESSION_SIZE) {
            uint32_t id = 0;
            uint64_t preset = 0;
            if (peek(ok, s, SESSION_ID, id) && id >= SESSION_RACE && id <= SESSION_RACE_3 && peek(ok, s, 0, preset) && preset)
                races.push_back(reinterpret_cast<uint64_t *>(s));
        }
        if (!sprint)
            out.insert(out.end(), races.begin(), races.end());
        else if (races.size() > 1)
            out.push_back(races.back());
    }
    return out;
}

// The points a session runs on, read from a setup mode's weekend structures: the main race's preset (the last race
// session of a non-sprint structure, else of a sprint structure) and the sprint's (the first of a sprint structure's
// race sessions when it lists two or more). Level 0 of a preset is the full race: the points per place with the trailing
// zeros cut, and the fastest lap rule and bonus. A fastest lap rule other than 0 pays its bonus to a finish in the top ten.
constexpr size_t ACTIVE_PLACES_MAX = 32;
constexpr int32_t FASTEST_LAP_LIMIT = 10;

struct ActivePoints {
    std::vector<int32_t> race, sprint;
    int32_t bonus = 0;
    uint8_t rule = 0;
    uint64_t race_preset = 0, sprint_preset = 0;
    int64_t race_index = -1;
    int32_t fastest_lap_limit() const { return rule && bonus ? FASTEST_LAP_LIMIT : 0; }
};

inline SwoftyPointsSystem points_report(const ActivePoints &a, const std::string &box)
{
    SwoftyPointsSystem out{};
    out.source = box.empty() ? SWOFTY_POINTS_FROM_GAME : SWOFTY_POINTS_FROM_BOX;
    out.preset = box.empty() && a.race_index >= 0 ? int32_t(a.race_index) : -1;
    out.race_count = uint32_t(a.race.size());
    out.sprint_count = uint32_t(a.sprint.size());
    for (size_t i = 0; i < a.race.size() && i < SWOFTY_POINTS_MAX_PLACES; i++)
        out.race[i] = a.race[i];
    for (size_t i = 0; i < a.sprint.size() && i < SWOFTY_POINTS_MAX_PLACES; i++)
        out.sprint[i] = a.sprint[i];
    out.fastest_lap_bonus = a.rule ? a.bonus : 0;
    out.fastest_lap_limit = a.fastest_lap_limit();
    std::strncpy(out.box, box.c_str(), SWOFTY_POINTS_BOX_MAX - 1);
    return out;
}

inline bool read_full_level(const Readable &ok, const uint8_t *preset, std::vector<int32_t> &points, int32_t &bonus,
                            uint8_t &rule)
{
    const uint8_t *lb = nullptr, *le = nullptr, *column = nullptr, *begin = nullptr, *end = nullptr;
    if (!peek(ok, preset, PRESET_LEVELS_BEGIN, lb) || !peek(ok, preset, PRESET_LEVELS_END, le) || !lb || le < lb ||
        size_t(le - lb) < LEVEL_SIZE || size_t(le - lb) % LEVEL_SIZE || !peek(ok, lb, LEVEL_RULE, rule) ||
        !peek(ok, lb, LEVEL_BONUS, bonus) || !peek(ok, lb, LEVEL_POINTS, column) || !peek(ok, column, COLUMN_BEGIN, begin) ||
        !peek(ok, column, COLUMN_END, end) || !begin || end < begin || size_t(end - begin) % 4 ||
        size_t(end - begin) / 4 > PLACES_MAX || !ok(begin, size_t(end - begin)))
        return false;
    points.assign(size_t(end - begin) / 4, 0);
    if (!points.empty())
        std::memcpy(points.data(), begin, points.size() * 4);
    while (!points.empty() && !points.back())
        points.pop_back();
    if (points.size() > ACTIVE_PLACES_MAX)
        points.resize(ACTIVE_PLACES_MAX);
    return true;
}

inline std::optional<ActivePoints> active_points(const Readable &ok, const uint8_t *mode, const uint8_t *presets_begin,
                                                 const uint8_t *presets_end)
{
    const uint8_t *wb = nullptr, *we = nullptr;
    if (!peek(ok, mode, MODE_WEEKENDS_BEGIN, wb) || !peek(ok, mode, MODE_WEEKENDS_END, we) || !wb || we < wb ||
        size_t(we - wb) % WEEKEND_SIZE || size_t(we - wb) / WEEKEND_SIZE > WEEKENDS_MAX)
        return std::nullopt;
    uint64_t main_plain = 0, main_sprint = 0, sprint = 0;
    for (const uint8_t *w = wb; w < we; w += WEEKEND_SIZE) {
        uint8_t is_sprint = 0;
        const uint8_t *sb = nullptr, *se = nullptr;
        if (!peek(ok, w, WEEKEND_SPRINT, is_sprint) || !peek(ok, w, WEEKEND_SESSIONS_BEGIN, sb) ||
            !peek(ok, w, WEEKEND_SESSIONS_END, se) || !sb || se < sb || size_t(se - sb) % SESSION_SIZE ||
            size_t(se - sb) / SESSION_SIZE > SESSIONS_MAX)
            continue;
        std::vector<uint64_t> races;
        for (const uint8_t *s = sb; s < se; s += SESSION_SIZE) {
            uint32_t id = 0;
            uint64_t preset = 0;
            if (peek(ok, s, SESSION_ID, id) && id >= SESSION_RACE && id <= SESSION_RACE_3 && peek(ok, s, 0, preset) && preset)
                races.push_back(preset);
        }
        if (races.empty())
            continue;
        if (!is_sprint) {
            main_plain = races.back();
            continue;
        }
        main_sprint = races.back();
        if (races.size() > 1)
            sprint = races.front();
    }
    ActivePoints out;
    out.race_preset = main_plain ? main_plain : main_sprint;
    if (!out.race_preset ||
        !read_full_level(ok, reinterpret_cast<const uint8_t *>(out.race_preset), out.race, out.bonus, out.rule))
        return std::nullopt;
    if (sprint) {
        int32_t bonus = 0;
        uint8_t rule = 0;
        if (read_full_level(ok, reinterpret_cast<const uint8_t *>(sprint), out.sprint, bonus, rule))
            out.sprint_preset = sprint;
        else
            out.sprint.clear();
    }
    auto at = reinterpret_cast<const uint8_t *>(out.race_preset);
    if (presets_begin && presets_end > presets_begin && at >= presets_begin && at < presets_end &&
        size_t(at - presets_begin) % PRESET_SIZE == 0)
        out.race_index = int64_t(size_t(at - presets_begin) / PRESET_SIZE);
    return out;
}

// The race sessions the era picker pointed at a box's preset, with the pointer each held before, so a box without a
// points rule, a stock box or a career load puts the game's presets back (only where the pointer is still the one
// written).
class PointsSwaps {
public:
    void swap(uint64_t *session, uint64_t preset)
    {
        if (!session)
            return;
        Swap *s = find(session);
        if (!s) {
            swaps_.push_back({session, *session, preset});
            s = &swaps_.back();
        }
        s->written = preset;
        *session = preset;
    }

    size_t put_back()
    {
        size_t n = 0;
        for (auto &s : swaps_) {
            if (*s.session != s.written)
                continue;
            *s.session = s.original;
            n++;
        }
        swaps_.clear();
        rule_.clear();
        return n;
    }

    // Drops the swaps without reading or writing the sessions, which the game may have freed.
    size_t forget()
    {
        size_t n = swaps_.size();
        swaps_.clear();
        rule_.clear();
        return n;
    }

    size_t active() const { return swaps_.size(); }

    bool wrote(uint64_t preset) const
    {
        for (const auto &s : swaps_)
            if (s.written == preset && *s.session == preset)
                return true;
        return false;
    }

    void name(std::string rule) { rule_ = std::move(rule); }
    const std::string &name() const { return rule_; }

private:
    struct Swap {
        uint64_t *session;
        uint64_t original, written;
    };
    Swap *find(const uint64_t *session)
    {
        for (auto &s : swaps_)
            if (s.session == session)
                return &s;
        return nullptr;
    }
    std::vector<Swap> swaps_;
    std::string rule_;
};

}
