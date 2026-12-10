#pragma once
#include <algorithm>
#include <functional>
#include <string>
#include <vector>

namespace career::calendar {

constexpr const char *TABLE = "schedule.track_lists#track_event_list";
constexpr const char *LIST = "swofty_career_calendar";
constexpr const char *SOURCE_LIST = "F1_2026_full_plus";
constexpr const char *LENGTH_TABLE =
    "schedule.dynamic_event_data.default_ui_track_list_data#custom_dynamic_available_track_list_data";
constexpr const char *LENGTH_ROWS[] = {"swofty_career_Long", "swofty_career_Medium", "swofty_career_Short"};
constexpr size_t MAX_ROUNDS = 27;

struct Round {
    int round = 0;
    std::string venue;
};

struct Skipped {
    int round = 0;
    std::string venue, why;
};

struct Plan {
    std::vector<std::string> events;
    std::vector<std::string> codes;
    std::vector<Skipped> skipped;
};

struct Resolved {
    bool installed = false;
    std::string code;
};

inline std::string event_for(const std::string &code, const std::vector<std::string> &known)
{
    for (const char *suffix : {"_26", ""}) {
        std::string want = "rw_" + code + suffix;
        if (std::find(known.begin(), known.end(), want) != known.end())
            return want;
    }
    return {};
}

inline Plan plan(std::vector<Round> rounds, const std::vector<std::string> &known,
                 const std::function<Resolved(const std::string &)> &resolve)
{
    Plan p;
    std::stable_sort(rounds.begin(), rounds.end(), [](const Round &a, const Round &b) { return a.round < b.round; });
    for (auto &r : rounds) {
        Resolved v = resolve(r.venue);
        if (!v.installed) {
            p.skipped.push_back({r.round, r.venue, "no installed track provides the venue"});
            continue;
        }
        std::string event = event_for(v.code, known);
        if (event.empty()) {
            p.skipped.push_back({r.round, r.venue, "track " + v.code + " has no calendar event in the game"});
            continue;
        }
        if (std::find(p.events.begin(), p.events.end(), event) != p.events.end()) {
            p.skipped.push_back({r.round, r.venue, "an earlier round already races " + v.code});
            continue;
        }
        if (p.events.size() >= MAX_ROUNDS) {
            p.skipped.push_back({r.round, r.venue, "the game's calendar list holds " + std::to_string(MAX_ROUNDS) + " rounds"});
            continue;
        }
        p.events.push_back(event);
        p.codes.push_back(v.code);
    }
    return p;
}

inline std::string venue_name(std::string v)
{
    if (!v.empty() && v.back() == '?')
        v.pop_back();
    return v;
}

inline std::string summary(const Plan &p, size_t rounds)
{
    std::string s = std::to_string(p.events.size()) + " of " + std::to_string(rounds) + " round(s)";
    for (auto &k : p.skipped)
        s += "; round " + std::to_string(k.round) + " " + k.venue + " skipped (" + k.why + ")";
    return s;
}

inline std::string field_event(size_t i) { return "fixed_event_reference_" + std::to_string(i) + ".event_name"; }

}
