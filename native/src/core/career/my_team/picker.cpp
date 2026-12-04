#include "core/career/my_team/my_team.hpp"
#include "core/career/my_team/overview_logic.hpp"
#include "core/career/my_team/picker_logic.hpp"

#include "core/career/ops/tables.hpp"
#include "core/career/wizard_state.hpp"
#include "core/hooks/core_events.hpp"
#include "core/runtime/runtime.hpp"

#include <swofty/game.hpp>
#include <swofty/mem.hpp>

#include <atomic>
#include <map>
#include <mutex>
#include <cstdio>
#include <cstring>
#include <string>

// The My Team team picker (pick_team): the Driver Career team select and teammate screens, opened from the My Team
// wizard's team icons step while one of its wizard choices is pressed (career_wizard.cpp, wizard_choices.cpp).
// - Open: the routes patch (packages/core .../ui/patch/team_picker.rs) gives career_wizard_team_icons_select a link
//   driver_career_team_select; pick_team fires it from the team icons view model, so the choice's own route is not
//   opened. The team select lists the career world's teams (Game_TeamSelect_RebuildTeamList).
// - Pick: on team_selected the team select's handler (Game_DriverCareerTeamSelect_OnMessage) writes the team key to
//   g_Game_DriverCareerUi_State +0x14 and routes open_team_mate_select (teammate screen) or open_confirm_selections.
//   Keys are (stat << 16) | series. A My Team owner keeps both of the team's drivers and picks who to drive as before
//   each session, so the teammate screen is not shown: while the picker runs, either route runs as the route of the
//   wizard's last step (career_wizard_classic_drivers or career_wizard_confirm), a link the routes patch adds to the
//   team select's group, and my_team.team_picked fires with the picked team first. The picker sets +0x0c (teammate)
//   to the game's empty key when it opens, so the pick reports no teammate and the player takes the team's first
//   race seat (adopt.cpp).
// - Back: the team select's added back_N link returns to the team icons step, which takes the choice's option off
//   (wizard_choices.cpp team_icons_build) and ends the picker.
// - Overview (hide_setup_tile): Game_CustomisationMyTeamOverviewVM_Init builds one tile per call of
//   Career_Build_MyTeamSetupSummaryPage(page, id, index, enabled), index 0 owner, 1 background, 2 team identity,
//   3 corporate, 4 race gear, 5 advance; a press reads the index the tile stores, so a tile left out moves no other.
//   A tile is enabled when every tile before it is done: setup record +0x3c owner, the background answers at
//   +0x240 (count +0x260, none -1), +0x3d team, +0x3e corporate (and the budget check page +0x2ec), +0x3f race gear;
//   page +0x2e8 set (the Team HQ edit) enables all. With tiles hidden the enabled flag skips the hidden ones.
// - Seeding: Career_MyTeamSetupRecord_InitDefault (the wizard confirm's continue, before the overview) inits the
//   setup record g_Game_MyTeamSetupData; after it, with a team picked in this wizard run, the picked teammate's key
//   goes to +0xe0 and each hidden tile's done flag is set, so the overview opens on the tiles that are left.
// - Background (skip_setup_question): Career_MyTeamOwnerBackgroundVM_OnAction asks the Background tile's questions
//   (overview_logic.hpp). After a select has stored its answer and moved the question (vm +0x2b8) on, while the moved-to
//   question is skipped its answer is set to the first card and the question moves on again; the next screen is bound
//   later from the question then held, so it opens on the first question that is not skipped.
// - Texts (setup_text): lng_* keys the setup shows another way while the choice is held, as core lang overrides that
//   the sweep clears with the hold.

namespace career::my_team {

namespace {

namespace wz = career::wizard;

constexpr const char *TEAM_SELECT = "driver_career_team_select";
constexpr const char *CONFIRM_SELECTIONS = "open_confirm_selections";
constexpr const char *TEAM_MATE_SELECT = "open_team_mate_select";
constexpr const char *FALLBACK_NEXT = "career_wizard_confirm";
constexpr uintptr_t STATE_TEAMMATE = 0x0c, STATE_TEAM = 0x14, STATE_SIZE = 0x1d;
constexpr uint32_t NO_STAT = 0x3fff, NO_KEY = NO_STAT << 16;

namespace ol = career::my_team::overview_logic;

constexpr uintptr_t PAGE_EDIT = 0x2e8, PAGE_BUDGET = 0x2ec, REC_TEAMMATE = 0xe0, REC_ANSWERS = 0x240, REC_ANSWER_COUNT = 0x260;
constexpr uint32_t MAX_ANSWERS = (REC_ANSWER_COUNT - REC_ANSWERS) / 8;

namespace cl = career::wizard::choice_logic;

std::atomic<bool> armed{false};
std::mutex hold_lock;
uint32_t hidden = 0, skipped = 0;
cl::Hold hidden_hold, seed_hold;
uint32_t seed_teammate = 0;
bool seed = false;
std::atomic<uintptr_t> setup_record{0};
std::atomic<uintptr_t> armed_wizard{0};
std::atomic<uint32_t> armed_option{0};

uintptr_t state_block()
{
    static uintptr_t at = swofty::api->resolve("g_Game_DriverCareerUi_State");
    return at;
}

std::string hex_block(const uint8_t *b, size_t n)
{
    std::string out;
    char t[4];
    for (size_t i = 0; i < n; i++) {
        snprintf(t, sizeof t, "%02x", b[i]);
        out += t;
        if (i % 4 == 3 && i + 1 < n)
            out += ' ';
    }
    return out;
}

template <class T> T at(uintptr_t base, uintptr_t off)
{
    T v{};
    swofty::mem::read(base + off, v);
    return v;
}

bool tile_done(uintptr_t rec, uintptr_t page, int i)
{
    if (i == ol::BACKGROUND) {
        uint64_t n = at<uint64_t>(rec, REC_ANSWER_COUNT);
        for (uint64_t k = 0; k < n && k < MAX_ANSWERS; k++)
            if (at<int64_t>(rec, REC_ANSWERS + 8 * k) == -1)
                return false;
        return true;
    }
    uint8_t flag = at<uint8_t>(rec, ol::done_flag(i));
    return i == ol::CORPORATE ? flag && at<uint8_t>(page, PAGE_BUDGET) : flag != 0;
}

bool text_ok(SwoftyText r)
{
    if (!r.data || !r.size)
        return true;
    size_t i = 0;
    while (i < r.size && (r.data[i] == ' ' || r.data[i] == '\n' || r.data[i] == '\t' || r.data[i] == '\r'))
        i++;
    return i == r.size || r.data[i] == '{';
}

}

OverviewTile *orig_overview_tile = nullptr;
SetupInit *orig_setup_init = nullptr;
BackgroundAction *orig_background_action = nullptr;

int pick_team(SwoftyText request)
{
    if (!text_ok(request))
        return SWOFTY_ASSET_INVALID;
    void *wizard = wz::running_wizard(), *vm = wz::team_icons_vm();
    if (!wz::in_choice_press() || !wizard || !vm)
        return SWOFTY_ASSET_LATE;
    auto options = wz::bytes(wizard, wz::OPTIONS);
    if (options.empty() || options.back() < wz::choice_logic::FIRST_CHOICE_OPTION)
        return SWOFTY_ASSET_LATE;
    if (!state_block()) {
        swofty::log("[my-team] picker: g_Game_DriverCareerUi_State does not resolve on this build; pick_team is off");
        return SWOFTY_ASSET_UNAVAILABLE;
    }
    if (swofty::mem::readable(state_block() + STATE_TEAMMATE, sizeof(uint32_t)))
        *reinterpret_cast<volatile uint32_t *>(state_block() + STATE_TEAMMATE) = NO_KEY;
    {
        std::lock_guard<std::mutex> g(hold_lock);
        seed = false;
    }
    armed_wizard = reinterpret_cast<uintptr_t>(wizard);
    armed_option = options.back();
    armed = true;
    uint64_t before = runtime::route_runs();
    if (!wz::fire_route(vm, TEAM_SELECT)) {
        armed = false;
        swofty::log("[my-team] picker: route %s did not fire from the team icons step", TEAM_SELECT);
        return SWOFTY_ASSET_UNAVAILABLE;
    }
    if (!wz::choice_logic::route_found(before, runtime::route_runs())) {
        armed = false;
        wz::refuse_press();
        swofty::log("[my-team] picker: the team icons step has no route %s (game files built by a launcher without "
                    "the picker's routes); pick_team answers unavailable and the player stays on the step",
                    TEAM_SELECT);
        return SWOFTY_ASSET_UNAVAILABLE;
    }
    swofty::log("[my-team] picker: opens %s for wizard option 0x%x (%s)", TEAM_SELECT, unsigned(options.back()),
                wz::wizard_group(wizard).c_str());
    return SWOFTY_ASSET_OK;
}

bool picker_route(const std::string &route, void *name)
{
    if (!armed.load() || (route != CONFIRM_SELECTIONS && route != TEAM_MATE_SELECT) || !name)
        return false;
    void *wizard = reinterpret_cast<void *>(armed_wizard.load());
    if (wz::running_wizard() != wizard || !wz::choice_logic::has(wz::bytes(wizard, wz::OPTIONS), armed_option.load())) {
        armed = false;
        swofty::log("[my-team] picker: %s runs for another wizard; the picker ends", route.c_str());
        return false;
    }
    armed = false;
    uint8_t block[STATE_SIZE] = {};
    for (size_t i = 0; i < STATE_SIZE; i++)
        swofty::mem::read(state_block() + i, block[i]);
    uint32_t key = 0, mate = 0;
    memcpy(&key, block + STATE_TEAM, sizeof key);
    memcpy(&mate, block + STATE_TEAMMATE, sizeof mate);
    uint32_t team = (key >> 16) & NO_STAT, teammate = (mate >> 16) & NO_STAT;
    namespace pl = picker_logic;
    career::ops::live::labels();
    pl::Named live, grid;
    if (team < NO_STAT) {
        live.label = career::ops::live::team_label(team);
        live.name = live.label.empty() ? std::string() : team_display_name(live.label);
        if (pl::placeholder(live.label) || pl::placeholder(live.name) || live.name == live.label) {
            std::string group = wz::wizard_group(wizard), json(16384, '\0');
            size_t len = 0;
            if (grid_teams(group.c_str(), json.data(), json.size(), &len) == SWOFTY_ASSET_OK)
                grid = pl::grid_entry(json.substr(0, len), team);
        }
    }
    pl::Named named = pl::picked(live, grid);
    const std::string &label = named.label, &tname = named.name;
    std::string to = wz::last_step_route(wizard);
    if (to.empty())
        to = FALLBACK_NEXT;
    swofty::log("[my-team] picker: picked team %u (%s, %s), teammate %u; driver career ui state %s; %s runs as %s", team,
                label.c_str(), tname.c_str(), teammate, hex_block(block, STATE_SIZE).c_str(), route.c_str(), to.c_str());
    {
        std::lock_guard<std::mutex> g(hold_lock);
        seed_teammate = mate;
        seed = true;
        seed_hold = {reinterpret_cast<uintptr_t>(wizard), armed_option.load()};
    }
    swofty_core::hooks::events::my_team_team_picked(team, teammate, label.c_str(), tname.c_str());
    swofty::game::Ne_Make_StrFromCStr(static_cast<swofty::game::NeStr **>(name), to.c_str(), 0, 0);
    return true;
}

void picker_back()
{
    if (armed.exchange(false))
        swofty::log("[my-team] picker: Back to the team icons step; the picker ends");
}

namespace {

std::map<std::string, std::string> &texts()
{
    static std::map<std::string, std::string> held;
    return held;
}

void drop_texts()
{
    const SwoftyLang *lang = runtime::lang_table();
    for (auto &[key, text] : texts())
        if (lang)
            lang->override_clear("*", key.c_str());
    texts().clear();
}

int hold_now(cl::Hold &now)
{
    if (!wz::choices_live())
        return SWOFTY_ASSET_UNAVAILABLE;
    void *w = wz::running_wizard();
    auto options = w ? wz::bytes(w, wz::OPTIONS) : std::vector<uint8_t>();
    uint32_t option = cl::held_choice(options);
    if (!option)
        return SWOFTY_ASSET_LATE;
    now = {reinterpret_cast<uintptr_t>(w), option};
    return SWOFTY_ASSET_OK;
}

void take_hold(const cl::Hold &now)
{
    if (hidden_hold.wizard != now.wizard || hidden_hold.option != now.option) {
        hidden = 0;
        skipped = 0;
        drop_texts();
    }
    hidden_hold = now;
}

}

void overview_sweep(uintptr_t wizard, const std::vector<uint8_t> &options)
{
    bool withdrawn = false;
    {
        std::lock_guard<std::mutex> g(hold_lock);
        if ((hidden || skipped || !texts().empty()) && !cl::holds(hidden_hold, wizard, options)) {
            hidden = 0;
            skipped = 0;
            drop_texts();
            swofty::log("[my-team] overview: hidden tiles, skipped questions and setup texts dropped: the wizard no "
                        "longer holds option 0x%x",
                        unsigned(hidden_hold.option));
        }
        if (seed && !cl::holds(seed_hold, wizard, options)) {
            seed = false;
            withdrawn = true;
        }
    }
    if (withdrawn) {
        clear_adoption();
        swofty::log("[my-team] picker: the pick is withdrawn (the wizard no longer holds its option); the adoption is "
                    "cleared and my_team.team_picked fires with no team");
        swofty_core::hooks::events::my_team_team_picked(NO_STAT, NO_STAT, "", "");
    }
}

uint32_t live_hidden(uintptr_t &wizard)
{
    void *w = wz::running_wizard();
    wizard = reinterpret_cast<uintptr_t>(w);
    if (w)
        overview_sweep(wizard, wz::bytes(w, wz::OPTIONS));
    std::lock_guard<std::mutex> g(hold_lock);
    return w ? hidden : 0;
}

void background_action(void *vm, void *message, void *args)
{
    auto v = reinterpret_cast<uintptr_t>(vm);
    uint32_t before = 0;
    bool readable = v && swofty::mem::read(v + ol::VM_QUESTION, before);
    orig_background_action(vm, message, args);
    uint32_t after = 0;
    if (!readable || !swofty::mem::read(v + ol::VM_QUESTION, after) || after == before || !ol::skippable(int(after)))
        return;
    uintptr_t wizard = 0;
    live_hidden(wizard);
    uint32_t mask = 0;
    {
        std::lock_guard<std::mutex> g(hold_lock);
        mask = wizard ? skipped : 0;
    }
    uintptr_t rec = setup_record.load();
    int to = ol::shown_question(mask, int(after));
    if (to == int(after) || !rec || !swofty::mem::readable(rec + ol::REC_ANSWERS, 8 * ol::QUESTION_COUNT))
        return;
    std::string passed;
    for (int q = int(after); q < to; q++) {
        *reinterpret_cast<volatile int64_t *>(rec + ol::REC_ANSWERS + 8 * q) = ol::SKIPPED_ANSWER;
        passed += std::string(passed.empty() ? "" : ", ") + ol::QUESTIONS[q];
    }
    *reinterpret_cast<volatile uint32_t *>(v + ol::VM_QUESTION) = uint32_t(to);
    swofty::log("[my-team] background: %s skipped (first card as the answer); the screen goes on to %s", passed.c_str(),
                ol::QUESTIONS[to]);
}

void setup_init(void *record)
{
    orig_setup_init(record);
    auto rec = reinterpret_cast<uintptr_t>(record);
    if (!rec || !swofty::mem::in_image(rec))
        return;
    setup_record = rec;
    seed_identity(rec);
    uintptr_t wizard = 0;
    uint32_t mask = live_hidden(wizard), mate = 0;
    {
        std::lock_guard<std::mutex> g(hold_lock);
        if (!seed)
            return;
        mate = seed_teammate;
    }
    char json[512] = {};
    size_t len = 0;
    bool adopting = adoption(json, sizeof json, &len) == SWOFTY_ASSET_OK &&
                    std::string(json, len).find("\"state\":\"pending\"") != std::string::npos;
    if (adopting)
        mate = NO_STAT << 16;
    if ((mate >> 16 & NO_STAT) != NO_STAT && swofty::mem::readable(rec + REC_TEAMMATE, sizeof mate))
        *reinterpret_cast<volatile uint32_t *>(rec + REC_TEAMMATE) = mate;
    std::string done;
    for (int i = 0; i < ol::TILE_COUNT; i++)
        if (ol::hidden(mask, i) && ol::has_flag(i)) {
            *reinterpret_cast<volatile uint8_t *>(rec + ol::done_flag(i)) = 1;
            done += std::string(done.empty() ? "" : ", ") + ol::TILES[i];
        }
    uint8_t head[0x100];
    for (size_t i = 0; i < sizeof head; i++)
        swofty::mem::read(rec + i, head[i]);
    auto opts = wizard ? wz::bytes(reinterpret_cast<void *>(wizard), wz::OPTIONS) : std::vector<uint8_t>();
    swofty::log("[my-team] overview: setup record seeded: teammate key %08x at +0xe0%s, done %s; wizard options %s; record "
                "+0x00..+0xff %s",
                mate, adopting ? " (left to the adoption, which lines up the teammate)" : "",
                done.empty() ? "none" : done.c_str(), hex_block(opts.data(), opts.size()).c_str(),
                hex_block(head, sizeof head).c_str());
}

void overview_tile(void *page, const void *id, uint8_t index, uint8_t enabled)
{
    uintptr_t wizard = 0;
    uint32_t mask = live_hidden(wizard);
    auto pg = reinterpret_cast<uintptr_t>(page);
    uintptr_t rec = setup_record.load();
    if (!mask || !pg || at<uint8_t>(pg, PAGE_EDIT)) {
        orig_overview_tile(page, id, index, enabled);
        return;
    }
    if (ol::hidden(mask, index)) {
        swofty::log("[my-team] overview: tile %s left out", ol::TILES[index]);
        return;
    }
    if (rec && index <= ol::TILE_ADVANCE) {
        bool done[ol::TILE_COUNT];
        for (int i = 0; i < ol::TILE_COUNT; i++)
            done[i] = i < index && !ol::hidden(mask, i) && tile_done(rec, pg, i);
        bool on = ol::enabled(mask, done, index);
        if (uint8_t(on) != enabled)
            swofty::log("[my-team] overview: tile %u %s (the hidden tiles count as done)", unsigned(index),
                        on ? "enabled" : "disabled");
        enabled = on;
    }
    orig_overview_tile(page, id, index, enabled);
}

int hide_setup_tile(const char *tile, int on)
{
    int i = ol::tile_index(tile);
    if (i < 0)
        return SWOFTY_ASSET_INVALID;
    cl::Hold now;
    if (int r = hold_now(now); r != SWOFTY_ASSET_OK)
        return r;
    uint32_t bit = 1u << i, was;
    {
        std::lock_guard<std::mutex> g(hold_lock);
        take_hold(now);
        was = hidden;
        hidden = on ? hidden | bit : hidden & ~bit;
    }
    if (bool(was & bit) != bool(on))
        swofty::log("[my-team] overview: tile %s %s while the wizard holds option 0x%x", tile, on ? "hidden" : "shown",
                    unsigned(now.option));
    return SWOFTY_ASSET_OK;
}

int skip_setup_question(const char *question, int on)
{
    int i = ol::question_index(question);
    if (!ol::skippable(i))
        return SWOFTY_ASSET_INVALID;
    cl::Hold now;
    if (int r = hold_now(now); r != SWOFTY_ASSET_OK)
        return r;
    uint32_t bit = 1u << i, was;
    {
        std::lock_guard<std::mutex> g(hold_lock);
        take_hold(now);
        was = skipped;
        skipped = on ? skipped | bit : skipped & ~bit;
    }
    if (bool(was & bit) != bool(on))
        swofty::log("[my-team] background: question %s %s while the wizard holds option 0x%x", question, on ? "skipped" : "asked",
                    unsigned(now.option));
    return SWOFTY_ASSET_OK;
}

int setup_text(const char *key, const char *text)
{
    if (!key || std::strncmp(key, "lng_", 4) || std::strlen(key) > 256 || (text && std::strlen(text) > 4096))
        return SWOFTY_ASSET_INVALID;
    cl::Hold now;
    if (int r = hold_now(now); r != SWOFTY_ASSET_OK)
        return r;
    const SwoftyLang *lang = runtime::lang_table();
    if (!lang || !lang->available || !lang->available())
        return SWOFTY_ASSET_UNAVAILABLE;
    std::lock_guard<std::mutex> g(hold_lock);
    take_hold(now);
    if (!text || !*text) {
        if (texts().erase(key))
            lang->override_clear("*", key);
        return SWOFTY_ASSET_OK;
    }
    if (lang->override_set("*", key, text) != SWOFTY_ASSET_OK)
        return SWOFTY_ASSET_UNAVAILABLE;
    bool fresh = texts().find(key) == texts().end();
    texts()[key] = text;
    if (fresh)
        swofty::log("[my-team] setup text %s set while the wizard holds option 0x%x", key, unsigned(now.option));
    return SWOFTY_ASSET_OK;
}

}
