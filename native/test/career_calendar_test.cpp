// Host-native unit test for a data career's calendar plan (native/src/core/career/calendar_logic.hpp) and its data
// ratings plan (native/src/core/career/ops/data_ratings_logic.hpp). Built and run by native/test/run_tests.sh career_calendar.

#include "core/assets/dbread_logic.hpp"
#include "core/career/calendar_logic.hpp"
#include "core/career/ops/data_ratings_logic.hpp"

#include <cstdio>
#include <map>
#include <string>
#include <vector>

namespace cal = career::calendar;
namespace dr = career::ops::data_ratings;

static int failed = 0;

static void expect(bool ok, const std::string &what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok)
        failed++;
}

int main()
{
    std::vector<std::string> known = {"rw_melbourne_26", "rw_bahrain_26", "rw_monaco_26", "rw_texas_26", "rw_imola"};
    std::map<std::string, std::string> installed = {{"venue/albert_park", "melbourne"},
                                                    {"venue/bahrain", "bahrain"},
                                                    {"venue/monaco", "monaco"},
                                                    {"venue/imola", "imola"},
                                                    {"venue/hockenheimring", "hockenheim"}};
    auto resolve = [&](const std::string &v) {
        std::string id = cal::venue_name(v);
        auto it = installed.find(id);
        return cal::Resolved{it != installed.end(), it == installed.end() ? std::string() : it->second};
    };
    std::vector<cal::Round> rounds = {{3, "venue/monaco"},          {1, "venue/albert_park"}, {2, "venue/sepang?"},
                                      {4, "venue/hockenheimring?"}, {5, "venue/imola"},       {6, "venue/monaco"}};
    cal::Plan p = cal::plan(rounds, known, resolve);
    expect(p.events == std::vector<std::string>{"rw_melbourne_26", "rw_monaco_26", "rw_imola"},
           "rounds run in round order and name the game's race weekend events");
    expect(p.skipped.size() == 3, "an uninstalled venue, a track with no event and a repeated track are skipped");
    expect(p.skipped[0].round == 2 && p.skipped[0].why.find("no installed track") != std::string::npos,
           "round 2 (Sepang, not installed) is skipped for its venue");
    expect(p.skipped[1].round == 4 && p.skipped[1].why.find("no calendar event") != std::string::npos,
           "round 4 (Hockenheim, installed, no event) is skipped for its event");
    expect(p.skipped[2].round == 6 && p.skipped[2].why.find("already races") != std::string::npos, "a repeated track is skipped");
    expect(cal::event_for("texas", known) == "rw_texas_26" && cal::event_for("imola", known) == "rw_imola" &&
               cal::event_for("brazil", known).empty(),
           "the event is rw_<code>_26, else rw_<code>, else none");
    expect(cal::summary(p, rounds.size()).find("3 of 6 round(s)") == 0, "the summary counts the rounds");

    std::vector<cal::Round> many;
    std::vector<std::string> events;
    for (int i = 0; i < 30; i++) {
        installed["venue/v" + std::to_string(i)] = "t" + std::to_string(i);
        events.push_back("rw_t" + std::to_string(i) + "_26");
        many.push_back({i + 1, "venue/v" + std::to_string(i)});
    }
    cal::Plan big = cal::plan(many, events, resolve);
    expect(big.events.size() == cal::MAX_ROUNDS && big.skipped.size() == 3, "a list holds at most 27 rounds");

    dbread::TableKeys plain = dbread::table_keys("entrants.teams");
    dbread::TableKeys spec = dbread::table_keys(cal::TABLE);
    dbread::TableKeys same = dbread::table_keys("schedule.track_lists#track_event_list");
    expect(plain.ok && spec.ok && spec.row_prefix == same.row_prefix && spec.count_key == same.count_key,
           "a table spec names its row word after #");
    expect(spec.row_prefix != dbread::table_keys("schedule.track_lists").row_prefix, "and differs from the derived row word");

    std::vector<dr::Record> all = {{"a/2014/x", "pack/2014", "game/x", 1, 2, 3, 4},
                                   {"a/2015/x", "pack/2015", "game/x", 1, 2, 3, 4},
                                   {"a/2014/none", "pack/2014", "", 1, 2, 3, 4}};
    dr::Plan rp = dr::plan(all, {"pack/2014"});
    expect(rp.use.size() == 1 && rp.use[0].id == "a/2014/x" && rp.other_seasons == 2,
           "the ratings of the season's own records are used, other seasons and driverless records are not");
    float v[4];
    dr::values(rp.use[0], v);
    expect(v[0] == 1 && v[3] == 4 && dr::STAT_IDS[0] == 0 && dr::STAT_IDS[3] == 4,
           "experience, racecraft, awareness and pace go to stats 0, 1, 3 and 4");
    return failed ? 1 : 0;
}
