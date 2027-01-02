// Host-native unit test for the race dates warning (native/src/core/career/race_dates_warning_logic.hpp).
// Built and run by native/test/run_tests.sh race_dates_warning.

#include "core/career/race_dates_warning_logic.hpp"

#include <cstdio>
#include <string>

namespace hc = runtime::hub_calendar;
namespace rw = runtime::race_dates_warning;
using rw::Kind;

static int failed = 0;

static void expect(bool ok, const std::string &what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok)
        failed++;
}

static hc::Weekend weekend(uint32_t round, uint32_t rounds, uint32_t progress, uint32_t complete = 0, uint32_t sessions = 5)
{
    hc::Weekend w;
    w.round = round, w.rounds = rounds, w.progress = progress, w.sessions = sessions;
    w.complete = progress == hc::WEEKEND_COMPLETE ? sessions : complete;
    w.to_come = round <= rounds ? rounds - round : 0;
    return w;
}

static hc::RaceDates dates(size_t weekends, size_t begun, size_t left, size_t outside = 0)
{
    hc::RaceDates d;
    d.weekends = weekends, d.begun = begun, d.left = d.later = left, d.outside = outside;
    d.first = 0, d.last = 313;
    return d;
}

static std::string show(const rw::Warning &w) { return rw::describe(w); }

static void silent(const hc::RaceDates &d, const hc::Weekend &w, const std::string &what, uint32_t season = 0,
                   int championship = 0)
{
    rw::Warning got = rw::judge(d, w, season, championship);
    expect(got.kind == Kind::none, "silent: " + what + (got.kind == Kind::none ? "" : ", but " + show(got)));
}

static void warns(const hc::RaceDates &d, const hc::Weekend &w, Kind kind, uint32_t last, const std::string &what,
                  uint32_t season = 0, int championship = 0)
{
    rw::Warning got = rw::judge(d, w, season, championship);
    expect(got.kind == kind && got.last == last && got.rounds == w.rounds, "warns: " + what + ": " + show(got));
}

static void normal_careers()
{
    silent(dates(24, 0, 24), weekend(1, 24, hc::WEEKEND_NOT_STARTED), "a career just started");
    silent(dates(24, 4, 20), weekend(4, 24, hc::WEEKEND_COMPLETE), "after round 4 of 24");
    silent(dates(15, 6, 9), weekend(6, 15, hc::WEEKEND_COMPLETE), "a season of 15 rounds in its second year", 1, 1);
    silent(dates(12, 0, 12), weekend(1, 10, hc::WEEKEND_NOT_STARTED), "more dates than rounds");
    silent(dates(0, 0, 0), weekend(1, 24, hc::WEEKEND_NOT_STARTED), "a new season whose calendar holds no race weekend yet");

    for (uint32_t rounds : {10u, 16u, 24u})
        for (uint32_t round = 1; round <= rounds; ++round) {
            size_t after = rounds - round;
            std::string at = "round " + std::to_string(round) + " of " + std::to_string(rounds);
            silent(dates(rounds, round - 1, after + 1), weekend(round, rounds, hc::WEEKEND_NOT_STARTED), at + " to come");
            hc::RaceDates running = dates(rounds, round, after);
            running.begun_today = 1;
            silent(running, weekend(round, rounds, hc::WEEKEND_NOT_STARTED), at + " opened, no session begun");
            silent(running, weekend(round, rounds, hc::WEEKEND_IN_PROGRESS), at + " begun, no session complete");
            for (uint32_t done = 1; done < 7; ++done)
                silent(running, weekend(round, rounds, hc::WEEKEND_IN_PROGRESS, done, 7),
                       at + ", a sprint weekend after " + std::to_string(done) + " of 7 sessions");
            silent(running, weekend(round, rounds, hc::WEEKEND_COMPLETE, 0, 7), at + " complete, its days still running");
            silent(dates(rounds, round, after), weekend(round, rounds, hc::WEEKEND_COMPLETE), at + " complete");
        }
}

static void season_end()
{
    silent(dates(16, 16, 0), weekend(16, 16, hc::WEEKEND_COMPLETE), "the last race is done");
    silent(dates(16, 16, 0), weekend(1, 16, hc::WEEKEND_NOT_STARTED),
           "the championship is in the next season, the calendar still at the end of the old one", 0, 1);
    silent(dates(16, 0, 16), weekend(1, 16, hc::WEEKEND_NOT_STARTED), "the next season's first day", 1, 1);
}

static void doubt()
{
    hc::RaceDates d = dates(18, 0, 17);
    d.past = d.waiting_today = 1;
    silent(d, weekend(1, 18, hc::WEEKEND_NOT_STARTED), "a weekend whose days run and that has not started");
    silent(d, weekend(1, 18, hc::WEEKEND_IN_PROGRESS), "the same one, saved as in progress");
    d = dates(10, 4, 5);
    d.same_day = 1, d.later = 6;
    silent(d, weekend(4, 10, hc::WEEKEND_COMPLETE), "two race weekends on one day");
    d = dates(10, 4, 3);
    d.unknown = 1;
    silent(d, weekend(4, 10, hc::WEEKEND_COMPLETE), "a calendar item that does not read");
    d = dates(10, 4, 3);
    d.last = -1;
    silent(d, weekend(4, 10, hc::WEEKEND_COMPLETE), "a season with no last day");
    silent(dates(10, 4, 3), weekend(4, 10, hc::WEEKEND_COMPLETE), "a championship season that does not read", 0, -1);
    silent(dates(10, 4, 3), hc::Weekend{}, "a weekend that does not read");
    silent(dates(10, 4, 3), weekend(11, 10, hc::WEEKEND_COMPLETE), "a round past the last one");
}

static void lost_dates()
{
    warns(dates(20, 5, 15), weekend(5, 22, hc::WEEKEND_COMPLETE), Kind::repair, 20, "22 rounds, 20 dates, after round 5", 4, 4);
    warns(dates(20, 19, 1), weekend(19, 22, hc::WEEKEND_COMPLETE), Kind::repair, 20, "one date left", 4, 4);
    hc::RaceDates d = dates(20, 20, 0);
    d.begun_today = 1;
    warns(d, weekend(20, 22, hc::WEEKEND_IN_PROGRESS, 3), Kind::repair, 20, "in the last weekend with a date", 4, 4);
    warns(dates(20, 20, 0), weekend(20, 22, hc::WEEKEND_COMPLETE), Kind::gone, 20, "after it", 4, 4);
    warns(dates(0, 0, 0), weekend(21, 22, hc::WEEKEND_IN_PROGRESS), Kind::gone, 20,
          "round 21 opened on the next year's first day", 5, 4);
    warns(dates(0, 0, 0), weekend(21, 22, hc::WEEKEND_IN_PROGRESS), Kind::gone, 20, "two years on", 7, 4);
    warns(dates(18, 14, 4), weekend(14, 20, hc::WEEKEND_COMPLETE), Kind::repair, 18, "20 rounds, 18 dates", 2, 2);
    warns(dates(17, 5, 12), weekend(5, 19, hc::WEEKEND_COMPLETE), Kind::repair, 17, "19 rounds, 17 dates");
    warns(dates(17, 5, 12), weekend(6, 19, hc::WEEKEND_NOT_STARTED), Kind::repair, 17, "the same before round 6");
    warns(dates(13, 12, 1), weekend(12, 17, hc::WEEKEND_COMPLETE), Kind::repair, 13, "17 rounds, 13 dates", 1, 1);
}

static void date_past_the_season()
{
    warns(dates(13, 11, 1, 1), weekend(10, 13, hc::WEEKEND_COMPLETE), Kind::repair, 11,
          "as many race weekends as rounds, one outside the season, one begun too early", 3, 3);
    hc::RaceDates d = dates(13, 11, 0, 1);
    d.left = d.waiting_today = 1;
    warns(d, weekend(10, 13, hc::WEEKEND_COMPLETE), Kind::repair, 11, "the same on the day the next date begins", 3, 3);
    hc::Weekend w = weekend(10, 13, hc::WEEKEND_COMPLETE);
    w.to_come = 1;
    warns(d, w, Kind::ask, 11, "a round that would go has started or does not read", 3, 3);
    rw::Warning two = rw::judge(d, weekend(10, 13, hc::WEEKEND_COMPLETE), 3, 3, false);
    expect(two.kind == Kind::ask && two.last == 11, "the same with two players: " + show(two));
    warns(dates(13, 12, 0, 1), weekend(11, 13, hc::WEEKEND_COMPLETE), Kind::gone, 11, "the round after", 3, 3);
    warns(dates(0, 0, 0), weekend(12, 13, hc::WEEKEND_IN_PROGRESS), Kind::gone, 11, "the next year's first day", 4, 3);
}

static void race_day()
{
    hc::RaceDates d = dates(13, 10, 2);
    d.waiting_today = 1;
    silent(d, weekend(10, 13, hc::WEEKEND_COMPLETE), "the next date runs and has not started, the season in step");
    d = dates(13, 11, 2);
    d.begun_today = 1;
    silent(d, weekend(10, 13, hc::WEEKEND_COMPLETE), "the next date runs and has started, the season in step");
    d = dates(13, 10, 3);
    d.begun_today = 1;
    silent(d, weekend(10, 13, hc::WEEKEND_COMPLETE), "the round's own date still runs, the season in step");

    d = dates(12, 10, 1);
    d.waiting_today = 1;
    warns(d, weekend(10, 14, hc::WEEKEND_COMPLETE), Kind::repair, 12, "two dates short as the next one begins");
    d = dates(20, 20, 0);
    d.begun_today = 1;
    hc::Weekend done = weekend(20, 22, hc::WEEKEND_COMPLETE);
    silent(d, done, "two dates short while a begun date runs over a complete round");
    expect(rw::judge(d, done, 0, 0).unsure, "which is left open");
    warns(dates(20, 20, 0), done, Kind::gone, 20, "and told once its days are over");
    d = dates(20, 5, 3);
    silent(d, weekend(5, 10, hc::WEEKEND_IN_PROGRESS), "a round in progress in this season with no date of its own");
    expect(!rw::judge(dates(24, 4, 20), weekend(4, 24, hc::WEEKEND_COMPLETE), 0, 0).unsure, "a normal career is not open");
}

static void leftover_dates()
{
    warns(dates(18, 11, 7), weekend(1, 10, hc::WEEKEND_COMPLETE), Kind::ask, 8, "racing on last season's leftover dates", 0, 1);
    warns(dates(18, 18, 0), weekend(7, 10, hc::WEEKEND_COMPLETE), Kind::gone, 7, "they run out", 0, 1);
}

static void a_year_late()
{
    warns(dates(19, 0, 0, 19), weekend(1, 14, hc::WEEKEND_NOT_STARTED), Kind::no_dates, 0, "every date after the season", 2, 2);
    warns(dates(32, 0, 0, 32), weekend(1, 26, hc::WEEKEND_IN_PROGRESS), Kind::no_dates, 0, "round 1 opened without one", 3, 2);
}

static void all_lost()
{
    warns(dates(0, 0, 0), weekend(1, 24, hc::WEEKEND_IN_PROGRESS), Kind::lost, 0,
          "every race weekend gone and no round to go back to", 1, 0);
    warns(dates(0, 0, 0), weekend(2, 17, hc::WEEKEND_NOT_STARTED), Kind::lost, 1, "every race weekend gone mid season");
    expect(rw::judge(dates(0, 0, 0), weekend(2, 17, hc::WEEKEND_NOT_STARTED), 0, 0).wiped &&
               rw::judge(dates(0, 0, 0), weekend(21, 22, hc::WEEKEND_IN_PROGRESS), 5, 4).wiped,
           "an empty calendar is told at once, with either text");
    expect(!rw::judge(dates(20, 20, 0), weekend(20, 22, hc::WEEKEND_COMPLETE), 4, 4).wiped, "dates run out are not");
    silent(dates(0, 0, 0), weekend(24, 24, hc::WEEKEND_COMPLETE), "the end of a season");
    silent(dates(0, 0, 0), weekend(1, 24, hc::WEEKEND_NOT_STARTED), "a new season not written yet");
    hc::RaceDates unread = dates(0, 0, 0);
    unread.unknown = 1;
    silent(unread, weekend(2, 17, hc::WEEKEND_NOT_STARTED), "a calendar that does not read");
}

static void two_players()
{
    rw::Warning w = rw::judge(dates(20, 5, 15), weekend(5, 22, hc::WEEKEND_COMPLETE), 4, 4, false);
    expect(w.kind == Kind::ask && w.last == 20, "two players are never sent to the repair: " + show(w));
    w = rw::judge(dates(20, 20, 0), weekend(20, 22, hc::WEEKEND_COMPLETE), 4, 4, false);
    expect(w.kind == Kind::gone, "with no date left they get the same advice: " + show(w));
    expect(rw::judge(dates(24, 4, 20), weekend(4, 24, hc::WEEKEND_COMPLETE), 0, 0, false).kind == Kind::none,
           "a normal career of two says nothing");
}

static void my_team()
{
    hc::RaceDates d = dates(13, 11, 1, 1);
    rw::Warning w = rw::judge(d, weekend(10, 13, hc::WEEKEND_COMPLETE), 3, 3, false);
    expect(w.kind == Kind::ask && w.last == 11, "the editor can't cut a My Team season, so it isn't advised: " + show(w));
    expect(rw::judge(dates(24, 4, 20), weekend(4, 24, hc::WEEKEND_COMPLETE), 0, 0, false).kind == Kind::none,
           "a normal My Team career says nothing");
}

static void popup()
{
    expect(rw::popup_on("", true), "the clear case is told without the variable");
    expect(!rw::popup_on("", false), "nothing else is");
    expect(!rw::popup_on("0", true), "0 turns it off");
    expect(rw::popup_on("1", false) && rw::popup_on("1", true), "1 turns it on everywhere");
}

static void told_at_once()
{
    const rw::Warning wiped = rw::judge(dates(0, 0, 0), weekend(1, 24, hc::WEEKEND_IN_PROGRESS), 1, 0, false);
    const rw::Warning short_of = rw::judge(dates(13, 11, 1, 1), weekend(10, 13, hc::WEEKEND_COMPLETE), 3, 3, false);
    expect(wiped.wiped && rw::told_here(true, false, wiped) && rw::shows("", false, wiped),
           "a My Team career with an empty calendar is told on the first visit");
    expect(!rw::told_here(true, false, short_of) && rw::told_here(true, true, short_of) && rw::told_here(false, false, short_of),
           "My Team is told of a shortage only with its team calendar on");
    expect(!rw::shows("", false, short_of) && rw::shows("", true, short_of), "a shortage waits for a second visit");
    expect(!rw::shows("0", false, wiped), "0 turns it off");
}

static void clear_cases()
{
    hc::RaceDates d = dates(17, 15, 1);
    expect(rw::clear_case(d, 0, 0, true), "one season, one player, a weekend a day");
    expect(!rw::clear_case(d, 0, 0, false), "not two players or My Team");
    expect(!rw::clear_case(d, 0, 1, true) && !rw::clear_case(d, 0, -1, true), "not across two seasons");
    d.same_day = 3;
    expect(!rw::clear_case(d, 0, 0, true), "not with two race weekends on one day");
}

static void sightings()
{
    auto at = [](uint32_t day, const char *session, size_t weekends = 17, size_t without = 1) {
        return rw::Sighting{0, 18, weekends, without, day, session};
    };
    rw::Sightings seen;
    expect(!seen.confirms("a", at(243, "1-10")) && seen.changed(), "the first visit is kept, not told");
    expect(!seen.confirms("a", at(243, "1-10")) && !seen.changed(), "nor the same one again");
    expect(seen.confirms("a", at(257, "1-10")), "the same figures on another day confirm it");
    expect(seen.confirms("a", at(243, "2-20")), "as does another game start");
    expect(!seen.confirms("b", at(257, "2-20")), "another career starts anew");
    expect(!seen.confirms("a", at(257, "2-20", 18)), "other figures start anew");

    rw::Sightings again;
    again.read(seen.text() + "broken line\n");
    expect(again.text() == seen.text(), "it reads back what it wrote");
    expect(again.confirms("a", at(271, "3-30", 18)), "and confirms across game starts");
    again.forget("a");
    expect(again.changed() && !again.confirms("a", at(271, "3-30", 18)), "a season put right is forgotten");
}

static void second_look()
{
    const uint64_t wait = rw::SECOND_LOOK_MS;
    auto at = [](size_t weekends) {
        return rw::Seen{"a", 0, rw::judge(dates(weekends, 4, weekends - 4), weekend(4, 20, hc::WEEKEND_COMPLETE), 0, 0)};
    };
    rw::SecondLook look;
    look.look(1000, at(16));
    expect(!look.due(1000) && !look.due(1000 + wait - 1) && look.due(1000 + wait), "a warning waits for the second look");
    expect(look.agrees(1000 + wait, at(16)) && !look.due(1000 + 9 * wait), "one that says the same is given, once");

    look.look(1000, at(16));
    expect(!look.agrees(1000 + wait, at(20)) && !look.due(1000 + 9 * wait),
           "rounds the player added, their dates back by the second look, say nothing");

    look.look(1000, at(16));
    expect(!look.agrees(1000 + wait, at(18)) && !look.due(1000 + wait + 1) && look.due(1000 + 2 * wait),
           "a second look with other figures waits for a third");
    expect(look.agrees(1000 + 2 * wait, at(18)), "which gives what stays");

    look.look(1000, rw::Seen{"a", 1, rw::judge(dates(0, 0, 0), weekend(2, 20, hc::WEEKEND_NOT_STARTED), 1, 1)});
    expect(look.due(1000 + wait) && !look.agrees(1000 + wait, at(20)), "a calendar still empty at the first look says nothing");

    look.look(1000, at(20));
    expect(!look.due(1000 + 9 * wait), "a normal career has no second look");
    look.look(1000, at(16));
    look.cancel();
    expect(!look.due(1000 + 9 * wait), "leaving Team HQ ends it");
    look.look(1000, at(16));
    rw::Seen other = at(16);
    other.career = "b";
    expect(!look.agrees(1000 + wait, other), "another career does not confirm it");
}

static void once_per_state()
{
    rw::Told told;
    rw::Warning repair{Kind::repair, 20, 22, 2}, gone{Kind::gone, 20, 22, 2};
    expect(told.due("a", 4, repair), "the first visit is told");
    expect(!told.due("a", 4, repair) && !told.due("a", 4, repair), "the next visits are not");
    expect(told.due("b", 4, repair), "another career is");
    expect(!told.due("a", 4, repair), "and coming back is not a new state");
    expect(told.due("a", 4, gone) && !told.due("a", 4, gone), "no date left is a new state, told once");
    expect(told.due("a", 4, repair), "an earlier save is told what to do there");
    expect(told.due("a", 5, repair), "another season is a new state");
    expect(!told.due("a", 5, {}), "a season put right says nothing");
    expect(told.due("a", 5, repair), "and is told again when it goes wrong again");
    told.forget("a");
    expect(told.due("a", 5, repair), "a popup that could not open is tried at the next visit");

    rw::Warning first = rw::judge(dates(20, 5, 15), weekend(5, 22, hc::WEEKEND_COMPLETE), 4, 4);
    rw::Warning later = rw::judge(dates(20, 12, 8), weekend(12, 22, hc::WEEKEND_COMPLETE), 4, 4);
    expect(first == later, "racing on does not change the state");
}

static void texts()
{
    rw::Warning w{Kind::repair, 11, 13, 2};
    const std::string english = rw::text(w, "eng").body;
    expect(
        english ==
            "Rounds of this season without a race date: 2 of 13. By the calendar the season would stop after about round 11. "
            "Check "
            "this before round 11 is over: stay at Team HQ and open Career Editor > Season in the launcher. Its Round count card "
            "decides. If the card says the calendar doesn't match the race weekends, keep a copy of your save and use \"Repair "
            "the "
            "round count\". If the card isn't there, don't advance past round 11 and press \"Send logs\" in the launcher. This "
            "needs the Career Mode Editor add-on (0.4.25 or newer): if it isn't installed, close the game and install it in the "
            "launcher first. Don't change your calendar add-on in the middle of a career.",
        english);
    for (const char *code : {"ger", "spa", "mex", "bra", "kor", "rus", "zhs", "eng", "fre", ""}) {
        bool own = std::string(code) != "eng" && std::string(code) != "fre" && *code;
        for (Kind k : {Kind::repair, Kind::ask, Kind::gone, Kind::no_dates}) {
            w.kind = k;
            rw::Text t = rw::text(w, code);
            std::string what = std::string(code) + ", " + rw::kind_name(k) + ": " + t.body;
            expect(!t.title.empty() && !t.body.empty() && t.body.size() < 4000 && t.body.find('{') == std::string::npos, what);
            expect(t.body.find("13") != std::string::npos && (k == Kind::no_dates || t.body.find("11") != std::string::npos),
                   "it names the rounds");
            expect(k == Kind::no_dates || t.body.find('2') != std::string::npos, "and how many have no date");
            expect((t.body.find("Repair the round count") != std::string::npos) == (k == Kind::repair),
                   "and the repair only where it helps");
            expect((t.body.find("0.4.25") != std::string::npos) == (k == Kind::repair), "with the version that can do it");
            expect((t.body != rw::text(w, "eng").body) == own, "its language is " + std::string(own ? "its own" : "English"));
        }
    }
    w.kind = Kind::lost;
    for (const char *code : {"ger", "spa", "bra", "kor", "rus", "zhs", "eng"}) {
        rw::Text t = rw::text(w, code);
        expect(t.body.find("13") != std::string::npos && t.body.find('{') == std::string::npos &&
                   t.body.find("Career Saves") != std::string::npos && t.body.size() < 4000,
               "lost race dates send the player to the saves: " + t.body);
    }
    expect(rw::text(rw::Warning{}, "eng").body.empty(), "nothing to say has no text");
    expect(&rw::words("a m") == &rw::words("eng") && &rw::words("pa ") == &rw::words("eng"), "a code is matched whole");
}

int main()
{
    normal_careers();
    season_end();
    doubt();
    lost_dates();
    date_past_the_season();
    race_day();
    leftover_dates();
    a_year_late();
    all_lost();
    two_players();
    my_team();
    popup();
    clear_cases();
    told_at_once();
    sightings();
    second_look();
    once_per_state();
    texts();
    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
