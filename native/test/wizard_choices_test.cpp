// Host-native unit test for the wizard choices' rules (native/src/core/career/wizard_choice_logic.hpp): the tile id
// hash the team icons step raises, the step a choice leads to, which wizard shows a choice and when a My Team wizard
// goes through the team icons step the game would skip (only when it leaves the settings steps), and that what an
// addon sets for a pick holds only while the same wizard holds the choice's option (reset, Back past step 16, Create a
// Team or an icon drop it). Also the check for the team picker's routes: only the first step that needs the answer waits, and not for long.
// Built and run by native/test/run_tests.sh wizard_choices.

#include "core/career/picker_check.hpp"
#include "core/career/wizard_choice_logic.hpp"

#include <chrono>
#include <cstdio>
#include <future>
#include <string>
#include <thread>
#include <vector>

namespace cl = career::wizard::choice_logic;
namespace pc = career::wizard::picker_check;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

static cl::Routes answer(const pc::Check &check)
{
    for (int i = 0; i < 2000 && check.routes() == cl::Routes::unknown; i++)
        std::this_thread::sleep_for(std::chrono::milliseconds(5));
    return check.routes();
}

// The team icons step is built while the check still reads: the step does not wait for it, and the choice is ready for the
// next build once the answer is there.
static void opened_before_the_answer(bool there)
{
    cl::Choice icons{"f1_career_2026", "existing_team", cl::STEP_TEAM_ICONS, 0x20, 0, 0};
    cl::Choice other{"f1_career_2026", "x", cl::STEP_CONFIRM, 0x21, 0, 0};
    std::promise<void> disk;
    std::shared_future<void> slow = disk.get_future().share();
    std::atomic<int> reads{0};
    pc::Check check;
    auto read = [&reads, slow, there] {
        reads++;
        slow.wait();
        return there;
    };
    for (int i = 0; i < 3; i++)
        check.start(read);

    // The read ends only below, so everything up to there would hang if a game thread waited for it.
    CHECK(check.routes() == cl::Routes::unknown);
    CHECK(!cl::ready(icons, check.routes()));
    CHECK(cl::ready(other, check.routes()));

    disk.set_value();
    CHECK(answer(check) == (there ? cl::Routes::present : cl::Routes::missing));
    CHECK(reads == 1);
    CHECK(cl::ready(icons, check.routes()) == there);
    CHECK(cl::ready(other, check.routes()));
}

// The check, with a read that ends when the test says so.
struct Slow {
    std::promise<void> disk;
    pc::Check check;
    Slow()
    {
        check.start([slow = disk.get_future().share()] {
            slow.wait();
            return true;
        });
    }
};

static void waits_for_the_answer()
{
    using namespace std::chrono_literals;
    cl::Choice icons{"f1_career_2026", "existing_team", cl::STEP_TEAM_ICONS, 0x20, 0, 0};
    {
        // Already there: no wait.
        Slow s;
        s.disk.set_value();
        CHECK(answer(s.check) == cl::Routes::present);
        auto need = s.check.first_need(10s);
        CHECK(need && !need->waited && need->in_time && need->ms == 0);
        CHECK(!s.check.first_need(10s));
    }
    {
        // It comes during the wait: the wait ends with it, long before the limit.
        Slow s;
        std::thread later([&s] {
            std::this_thread::sleep_for(50ms);
            s.disk.set_value();
        });
        auto need = s.check.first_need(60s);
        later.join();
        CHECK(need && need->waited && need->in_time && need->ms < 60000);
        CHECK(cl::ready(icons, s.check.routes()));
        CHECK(!s.check.first_need(60s));
    }
    {
        // Time runs out: the choice is missing now, no later step waits, and the choice is there at the next build.
        Slow s;
        auto need = s.check.first_need(30ms);
        CHECK(need && need->waited && !need->in_time && need->ms >= 30);
        CHECK(!cl::ready(icons, s.check.routes()));
        // Would not come back for an hour if it waited: the read has not ended.
        CHECK(!s.check.first_need(1h));
        CHECK(!cl::ready(icons, s.check.routes()));
        s.disk.set_value();
        CHECK(answer(s.check) == cl::Routes::present);
        CHECK(cl::ready(icons, s.check.routes()));
        CHECK(!s.check.first_need(1h));
    }
}

int main()
{
    waits_for_the_answer();
    opened_before_the_answer(true);
    opened_before_the_answer(false);

    CHECK(cl::djb2("team_icon_none") == 0x972709e3u);
    CHECK(cl::djb2("team_icon_konnersport") == 0x23636c38u);
    CHECK(cl::djb2("team_icon_zenith") == 0x185a2185u);

    cl::Choice existing{"f1_career_2025", "existing_team", cl::STEP_TEAM_ICONS, 0x20, 0, cl::OPT_MY_TEAM};
    cl::Choice other{"f1_career_2026", "existing_team", cl::STEP_TEAM_ICONS, 0x20, 0, cl::OPT_MY_TEAM};
    std::vector<cl::Choice> choices{existing, other};

    std::vector<uint8_t> my_team{0, cl::OPT_MY_TEAM, 0x05}, driver{0, 0x02, 0x05}, two_player{0, cl::OPT_TWO_PLAYER};
    CHECK(cl::shows(existing, my_team));
    CHECK(!cl::shows(existing, driver));
    cl::Choice everyone = existing;
    everyone.needs_option = 0;
    CHECK(cl::shows(everyone, driver));

    CHECK(cl::next_step(existing, my_team) == cl::STEP_CLASSIC_DRIVERS);
    CHECK(cl::next_step(existing, driver) == cl::STEP_CONFIRM);
    CHECK(cl::next_step(existing, two_player) == cl::STEP_CLASSIC_DRIVERS);
    cl::Choice to_confirm = existing;
    to_confirm.next_step = cl::STEP_CONFIRM;
    CHECK(cl::next_step(to_confirm, my_team) == cl::STEP_CONFIRM);

    uint32_t hash = cl::djb2("existing_team");
    CHECK(cl::by_hash(choices, "f1_career_2025", cl::STEP_TEAM_ICONS, hash, my_team) == &choices[0]);
    CHECK(cl::by_hash(choices, "f1_career_2026", cl::STEP_TEAM_ICONS, hash, my_team) == &choices[1]);
    CHECK(!cl::by_hash(choices, "f1_career_2025", cl::STEP_TEAM_ICONS, hash, driver));
    CHECK(!cl::by_hash(choices, "f1_career_2025", cl::STEP_TEAM_ICONS, cl::djb2("team_icon_none"), my_team));
    CHECK(!cl::by_hash(choices, "f1_career_2025", 6, hash, my_team));
    CHECK(cl::by_option(choices, "f1_career_2025", 0x20) == &choices[0]);
    CHECK(!cl::by_option(choices, "f1_career_2025", 0x21));

    CHECK(cl::force_team_icons(choices, "f1_career_2025", cl::STEP_CLASSIC_DRIVERS, {1, 4, 5}, my_team));
    CHECK(cl::force_team_icons(choices, "f1_career_2025", cl::STEP_CONFIRM, {1, 4, 5}, my_team));
    CHECK(!cl::force_team_icons(choices, "f1_career_2025", cl::STEP_TEAM_ICONS, {1, 4, 5}, my_team));
    CHECK(!cl::force_team_icons(choices, "f1_career_2025", cl::STEP_CLASSIC_DRIVERS, {1, 4, 5, 16}, my_team));
    CHECK(!cl::force_team_icons(choices, "f1_career_2025", cl::STEP_CONFIRM, {1, 4, 5}, driver));
    CHECK(!cl::force_team_icons(choices, "f1_career_unknown", cl::STEP_CONFIRM, {1, 4, 5}, my_team));
    CHECK(!cl::force_team_icons({}, "f1_career_2025", cl::STEP_CONFIRM, {1, 4, 5}, my_team));
    CHECK(cl::force_team_icons(choices, "f1_career_2025", cl::STEP_CONFIRM, {1, 4, 5, 7}, my_team));
    CHECK(cl::force_team_icons(choices, "f1_career_2025", cl::STEP_CLASSIC_DRIVERS, {1, 4, 5, 7}, my_team));
    CHECK(cl::force_team_icons(choices, "f1_career_2025", cl::STEP_CLASSIC_DRIVERS, {1, 4, 5, cl::STEP_SETTINGS_B}, my_team));
    CHECK(cl::force_team_icons(choices, "f1_career_2025", cl::STEP_CONFIRM, {1, 4, 5, cl::STEP_SETTINGS_B}, my_team));
    CHECK(!cl::force_team_icons(choices, "f1_career_2025", cl::STEP_CONFIRM, {1, 4, 5, 17}, my_team));
    CHECK(!cl::force_team_icons(choices, "f1_career_2025", cl::STEP_CLASSIC_DRIVERS, {1, 4, 5, 17}, my_team));
    CHECK(!cl::force_team_icons(choices, "f1_career_2025", cl::STEP_CONFIRM, {1, 15}, my_team));
    CHECK(!cl::force_team_icons(choices, "f1_career_2025", cl::STEP_CONFIRM, {}, my_team));
    std::vector<uint8_t> created{0, cl::OPT_MY_TEAM, 0x05, cl::OPT_CREATE_TEAM};
    CHECK(!cl::force_team_icons(choices, "f1_career_2025", cl::STEP_CLASSIC_DRIVERS, {1, 4, 5}, created));
    std::vector<uint8_t> chose{0, cl::OPT_MY_TEAM, 0x05, 0x20};
    CHECK(!cl::force_team_icons(choices, "f1_career_2025", cl::STEP_CLASSIC_DRIVERS, {1, 4, 5}, chose));

    {
        const uintptr_t w = 0x1000, other = 0x2000;
        std::vector<uint8_t> picked = {0, 3, 9, 0xb, 0x20};
        cl::Hold h{w, cl::held_choice(picked)};
        CHECK(h.option == 0x20);
        CHECK(cl::holds(h, w, picked));
        CHECK(!cl::holds(h, other, picked));
        CHECK(!cl::holds(h, w, {0, 3}));
        CHECK(!cl::holds(h, w, {0, 3, 9, 0xb}));
        CHECK(!cl::holds(h, w, {0, 3, 9, 0xb, cl::OPT_CREATE_TEAM}));
        CHECK(!cl::holds(h, w, {0, 3, 9, 0xb, cl::OPT_KONNERSPORT}));
        CHECK(!cl::holds(h, w, {0, 3, 9, 0xc, cl::OPT_ZENITH}));
        CHECK(!cl::holds(cl::Hold{}, w, picked));
        CHECK(cl::held_choice({0, 3, 9, 0xb}) == 0);
        CHECK(cl::held_choice({0, 3, 0x21, 0xb}) == 0x21);
    }

    {
        CHECK(cl::picker_routes_in(std::string("..back_6\0career_wizard_team_icons_select\0..", 43)));
        CHECK(!cl::picker_routes_in("driver_career_team_select driver_career_team_mate_select"));
        CHECK(!cl::picker_routes_in(""));
        cl::Choice icons{"f1_career_2026", "existing_team", cl::STEP_TEAM_ICONS, 0x20, 0, 0};
        cl::Choice other{"f1_career_2026", "x", cl::STEP_CONFIRM, 0x21, 0, 0};
        CHECK(cl::needs_picker(icons));
        CHECK(!cl::needs_picker(other));
        CHECK(!cl::route_found(10, 11));
        CHECK(cl::route_found(10, 12));
        CHECK(cl::route_found(10, 14));
        CHECK(cl::route_found(0, 0));
        CHECK(cl::after_press(true, false) == cl::Press::routed);
        CHECK(cl::after_press(false, true) == cl::Press::stay);
        CHECK(cl::after_press(false, false) == cl::Press::own_route);
        CHECK(cl::after_press(true, true) == cl::Press::routed);
    }

    if (g_fail) {
        std::printf("wizard_choices: %d failure(s)\n", g_fail);
        return 1;
    }
    std::printf("wizard_choices: ok\n");
    return 0;
}
