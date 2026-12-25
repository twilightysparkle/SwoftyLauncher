#include "core/assets/game_assets.hpp"
#include "core/career/career_ui.hpp"
#include "core/career/my_team/my_team.hpp"
#include "core/career/picker_check.hpp"
#include "core/career/wizard_state.hpp"
#include "core/hooks/core_events.hpp"
#include "core/runtime/runtime.hpp"

#include <swofty/game.hpp>

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <map>
#include <set>

// Wizard choices: tiles the core adds to a stock wizard step for an addon (SwoftyCoreCareerWizardChoices). Version 1
// adds them to the team icons step (16), whose view model CareerWizardTeamIconsSelectViewModel keeps the wizard state
// at +0x270 and its route owner at +0x28.
// - Ui_MyTeamTeamIcons_Select(vm) builds the step's tiles; after it, each choice of the wizard's data group that shows
//   in this wizard is added with Vm_Unk_141a22240(vm, {id, "fe_tile_button_default", title, description, empty
//   instance}), the call the step makes for Create a Team, Konnersport and Zenith.
// - site_Game_CareerWizardTeamIcons_Command, the first compare of the step's command handler: edx is the pressed tile
//   id's djb2. For a choice's tile the core pushes the choice's option with Game_CareerWizard_AddOption (as the stock
//   tiles do), fires career.wizard.choice, opens the choice's route (or the route of the step the wizard pushed, from
//   g_Game_CareerWizard_StepRoutes) with Vm_Fire_Route, and clears edx so the handler returns.
// - Game_CareerWizard_PushNextStep (push_step, wizard_hooks.cpp) pushes nothing for an option above 0x1f. For a
//   choice's option the core lets the game push step 6 for option 0xf in its place and then puts the choice's next
//   step there. After a settings option, where the game pushes the confirm or classic drivers step and leaves out
//   step 16 (its team icons feature flag off), the core pushes step 16 instead while a choice shows there.
// - Career_MyTeamEntryPoint_ChosenText(wizard, option, &label, &value) gives each option's breadcrumb row on the
//   confirm step; for a choice's option the label is the choice's chosen key, or the key chosen_text overrode.

namespace career::wizard {

namespace {

namespace cl = choice_logic;
namespace g = swofty::game;

constexpr uintptr_t VM_ROUTER = 0x28;
constexpr size_t STEP_ROUTES = 17;

struct TileItem {
    const char *id, *style, *title, *description;
    void *instance, *next, *prev;
};

using AddTile = void(void *vm, const TileItem *item);
using AddOption = void(void *wizard, uint8_t option);
using FireRoute = void(void *router, void *vm, g::NeStr **name, uint64_t flag);

std::atomic<uintptr_t> running{0}, icons_vm{0};
std::atomic<bool> pressing{false}, press_routed{false}, press_refused{false};
constexpr const char *PICKER_ROUTES_URI = "eaid://ui_package/routes/routes_career_customisation.uir";
// Where the game keeps that file. That no other stock archive of the package has it too is not checked here.
constexpr const char *PICKER_ROUTES_ERP = "2025_asset_groups/ui_package/persistent.erp";
constinit picker_check::Check picker;
// With the last sleep's timer tick (up to 16 ms) the wait should end within 300 ms.
constexpr std::chrono::milliseconds PICKER_WAIT{280};
std::mutex hidden_lock;
std::set<std::string> hidden_logged;
std::mutex text_lock;
std::map<uint32_t, cl::Hold> texts;

template <class T> T *resolved(const char *name)
{
    static std::map<std::string, uintptr_t> cache;
    static std::mutex m;
    std::lock_guard<std::mutex> lk(m);
    auto it = cache.find(name);
    if (it == cache.end())
        it = cache.emplace(name, swofty::api->resolve(name)).first;
    return reinterpret_cast<T *>(it->second);
}

bool read_picker_routes()
{
    std::string data;
    int r = swofty_core::assets::read_known(PICKER_ROUTES_ERP, PICKER_ROUTES_URI, data);
    if (r != SWOFTY_ASSET_OK) {
        swofty::log("[wizard] team picker routes: %s did not read (%d); the team icons step's choices show", PICKER_ROUTES_URI,
                    r);
        return true;
    }
    bool in = cl::picker_routes_in(data);
    swofty::log("[wizard] team picker routes: %s", in ? "in the game's UI files"
                                                      : "not in the game's UI files (a launcher older than the team picker "
                                                        "built them)");
    return in;
}

// Whether a choice stays out for now: the picker's routes are missing, or it is not known yet. Never waits for the answer
// (await_picker does).
bool hidden_for_picker(const cl::Choice &c, cl::Routes routes)
{
    if (cl::ready(c, routes))
        return false;
    if (routes == cl::Routes::unknown) {
        prefetch_picker_routes();
        note(10, "[wizard] choice %s waits for the check of the team picker's routes", c.id.c_str());
        return true;
    }
    std::lock_guard<std::mutex> lk(hidden_lock);
    if (hidden_logged.insert(c.group + "/" + c.id).second)
        swofty::log("[career-wizard] choice %s hidden: the team picker route is not in this build; update the launcher",
                    c.id.c_str());
    return true;
}

std::vector<cl::Choice> choices_of(const std::string &group)
{
    std::vector<cl::Choice> out;
    if (!any.load() || group.empty())
        return out;
    const cl::Routes routes = picker.routes();
    std::lock_guard<std::mutex> lk(lock);
    rebuild_effective();
    for (auto &e : effective_choices)
        if (e.c.group == group && !hidden_for_picker(e.c, routes))
            out.push_back(e.c);
    return out;
}

// The group's choices, those that wait for the picker's routes or are hidden without them too.
std::vector<cl::Choice> all_choices(const std::string &group)
{
    std::vector<cl::Choice> out;
    if (!any.load() || group.empty())
        return out;
    std::lock_guard<std::mutex> lk(lock);
    rebuild_effective();
    for (auto &e : effective_choices)
        if (e.c.group == group)
            out.push_back(e.c);
    return out;
}

// For a step about to show a choice that needs the picker's routes: the first one in a game start waits shortly when the
// answer is not there. Called without a lock held.
void await_picker(const std::string &group)
{
    prefetch_picker_routes();
    auto need = picker.first_need(PICKER_WAIT);
    if (!need)
        return;
    if (!need->waited)
        swofty::log("[wizard] %s: the team picker's routes were checked before the team icons step needed them; no wait",
                    group.c_str());
    else
        swofty::log("[wizard] %s: waited %d ms for the check of the team picker's routes; the answer %s", group.c_str(), need->ms,
                    need->in_time ? "came in time" : "did not come in time, the choices show when the step is built again");
}

bool entry_of(const std::string &group, uint32_t option, ChoiceEntry &out)
{
    std::lock_guard<std::mutex> lk(lock);
    for (auto it = effective_choices.rbegin(); it != effective_choices.rend(); ++it)
        if (it->c.group == group && it->c.option == option)
            return out = *it, true;
    return false;
}

std::string hex(uint32_t v)
{
    char b[16];
    snprintf(b, sizeof b, "0x%x", v);
    return b;
}

std::string text_key(uint32_t option) { return "lng_swofty_wizard_choice_" + hex(option).substr(2); }

void drop_text(uint32_t option, const char *why)
{
    texts.erase(option);
    if (const SwoftyLang *lang = runtime::lang_table())
        lang->override_clear("*", text_key(option).c_str());
    swofty::log("[wizard] chosen text of option %s dropped: %s", hex(option).c_str(), why);
}

bool fire_raw(void *vm, const char *route)
{
    auto *fire_route = resolved<FireRoute>("Vm_Fire_Route");
    void *router = nullptr;
    if (!fire_route || !g::Ne_Make_StrFromCStr.address() || !vm || !route || !*route ||
        !mem::read(reinterpret_cast<uintptr_t>(vm) + VM_ROUTER, router) || !router)
        return false;
    g::NeStr *name = nullptr;
    g::Ne_Make_StrFromCStr(&name, route, 0, 0);
    fire_route(router, vm, &name, 0);
    g::Ne_Make_StrFromCStr(&name, "", 0, 0);
    return true;
}

bool pop_last(void *wizard, uintptr_t vec)
{
    uintptr_t b = 0, e = 0;
    if (!mem::read(reinterpret_cast<uintptr_t>(wizard) + vec, b) ||
        !mem::read(reinterpret_cast<uintptr_t>(wizard) + vec + 8, e) || !b || e <= b)
        return false;
    *reinterpret_cast<uintptr_t *>(reinterpret_cast<uintptr_t>(wizard) + vec + 8) = e - 1;
    return true;
}

bool is_icons_choice(const std::string &group, uint32_t option)
{
    ChoiceEntry e;
    return option >= cl::FIRST_CHOICE_OPTION && entry_of(group, option, e) && e.c.step == cl::STEP_TEAM_ICONS;
}

std::string step_route_of(uint8_t step)
{
    auto *table = resolved<const char *>("g_Game_CareerWizard_StepRoutes");
    const char *p = nullptr;
    if (!table || step < 1 || step > STEP_ROUTES || !mem::read(reinterpret_cast<uintptr_t>(table + step - 1), p) || !p)
        return {};
    return read_cstr(reinterpret_cast<uintptr_t>(p));
}

}

std::vector<uint8_t> bytes(const void *wizard, uintptr_t vec)
{
    std::vector<uint8_t> out;
    uintptr_t b = 0, e = 0;
    if (!wizard || !mem::read(reinterpret_cast<uintptr_t>(wizard) + vec, b) ||
        !mem::read(reinterpret_cast<uintptr_t>(wizard) + vec + 8, e) || !b || e < b || e - b > 256)
        return out;
    out.resize(e - b);
    for (size_t i = 0; i < out.size(); i++)
        out[i] = *reinterpret_cast<const uint8_t *>(b + i);
    return out;
}

void note_wizard(void *wizard)
{
    if (wizard)
        running = reinterpret_cast<uintptr_t>(wizard);
}

void team_icons_build(void *vm)
{
    orig_team_icons(vm);
    void *wizard = nullptr;
    if (!any.load() || !vm || !mem::read(reinterpret_cast<uintptr_t>(vm) + VM_WIZARD, wizard) || !wizard)
        return;
    note_wizard(wizard);
    icons_vm = reinterpret_cast<uintptr_t>(vm);
    std::string group = wizard_group(wizard);
    auto options = bytes(wizard, OPTIONS);
    auto steps = bytes(wizard, STEPS);
    if (!options.empty() && !steps.empty() && steps.back() != cl::STEP_TEAM_ICONS && is_icons_choice(group, options.back()) &&
        pop_last(wizard, OPTIONS) && pop_last(wizard, STEPS)) {
        career::my_team::picker_back();
        swofty::log("[wizard] %s: back on the team icons step from the screens of choice option %s; the option and step "
                    "%u are taken off",
                    group.c_str(), hex(options.back()).c_str(), unsigned(steps.back()));
        options.pop_back();
    }
    choice_sweep(wizard);
    if (std::ranges::any_of(all_choices(group), [&](auto &c) { return cl::needs_picker(c) && cl::shows(c, options); }))
        await_picker(group);
    const cl::Routes routes = picker.routes();
    std::vector<ChoiceEntry> shown;
    {
        std::lock_guard<std::mutex> lk(lock);
        rebuild_effective();
        for (auto &e : effective_choices)
            if (e.c.group == group && e.c.step == cl::STEP_TEAM_ICONS && cl::shows(e.c, options) &&
                !hidden_for_picker(e.c, routes))
                shown.push_back(e);
    }
    if (shown.empty())
        return;
    auto *add = resolved<AddTile>("Vm_Unk_141a22240");
    if (!add) {
        note(8, "[wizard] %s: Vm_Unk_141a22240 does not resolve; the team icons step has no added tiles", group.c_str());
        return;
    }
    for (auto &e : shown) {
        TileItem item{e.c.id.c_str(),  "fe_tile_button_default",
                      e.title.c_str(), e.description.empty() ? "" : e.description.c_str(),
                      nullptr,         nullptr,
                      nullptr};
        add(vm, &item);
        swofty::log("[wizard] %s: team icons step shows choice %s (option %s, from %s)", group.c_str(), e.c.id.c_str(),
                    hex(e.c.option).c_str(), e.addon.c_str());
    }
}

void team_icons_command(SwoftyContext *c)
{
    void *vm = reinterpret_cast<void *>(c->rsi), *wizard = nullptr;
    if (!any.load() || !vm || !mem::read(c->rsi + VM_WIZARD, wizard) || !wizard)
        return;
    std::string group = wizard_group(wizard);
    auto options = bytes(wizard, OPTIONS);
    auto choices = choices_of(group);
    const cl::Choice *hit = cl::by_hash(choices, group, cl::STEP_TEAM_ICONS, uint32_t(c->rdx), options);
    if (!hit)
        return;
    ChoiceEntry e;
    if (!entry_of(group, hit->option, e))
        return;
    auto *add_option = resolved<AddOption>("Game_CareerWizard_AddOption");
    if (!add_option) {
        note(8, "[wizard] %s: Game_CareerWizard_AddOption does not resolve; choice %s does nothing", group.c_str(),
             e.c.id.c_str());
        return;
    }
    c->rdx = 0;
    note_wizard(wizard);
    icons_vm = reinterpret_cast<uintptr_t>(vm);
    add_option(wizard, uint8_t(e.c.option));
    auto steps = bytes(wizard, STEPS);
    std::string route = e.route.empty() && !steps.empty() ? step_route_of(steps.back()) : e.route;
    swofty::log("[wizard] %s: choice %s pressed: option %s, step %u, opens %s", group.c_str(), e.c.id.c_str(),
                hex(e.c.option).c_str(), steps.empty() ? 0u : unsigned(steps.back()), route.c_str());
    press_routed = false;
    press_refused = false;
    pressing = true;
    swofty_core::hooks::events::career_wizard_choice(group.c_str(), e.c.id.c_str(), e.c.option);
    pressing = false;
    switch (cl::after_press(press_routed.load(), press_refused.load())) {
    case cl::Press::routed:
        swofty::log("[wizard] %s: choice %s: a handler opened its own screen; %s is not opened", group.c_str(), e.c.id.c_str(),
                    route.c_str());
        return;
    case cl::Press::stay: {
        auto now = bytes(wizard, STEPS);
        bool step_off = !now.empty() && now.back() != cl::STEP_TEAM_ICONS && pop_last(wizard, STEPS);
        pop_last(wizard, OPTIONS);
        choice_sweep(wizard);
        swofty::log("[wizard] %s: choice %s: its handler's screen did not open; option %s%s come off and the team icons "
                    "step stays",
                    group.c_str(), e.c.id.c_str(), hex(e.c.option).c_str(),
                    step_off ? (" and step " + std::to_string(now.back())).c_str() : "");
        return;
    }
    case cl::Press::own_route:
        break;
    }
    if (!fire_raw(vm, route.c_str()))
        swofty::log("[wizard] %s: choice %s: route %s did not fire", group.c_str(), e.c.id.c_str(), route.c_str());
}

void chosen_text(void *wizard, uint8_t option, void **label, void **value)
{
    orig_chosen(wizard, option, label, value);
    if (!any.load() || option < cl::FIRST_CHOICE_OPTION || !label || !g::Ne_Make_StrFromCStr.address())
        return;
    note_wizard(wizard);
    ChoiceEntry e;
    if (!entry_of(wizard_group(wizard), option, e))
        return;
    std::string key = e.chosen;
    {
        std::lock_guard<std::mutex> lk(text_lock);
        auto it = texts.find(option);
        if (it != texts.end() && cl::holds(it->second, reinterpret_cast<uintptr_t>(wizard), bytes(wizard, OPTIONS)))
            key = text_key(option);
        else if (it != texts.end())
            drop_text(option, "another wizard run");
    }
    if (!key.empty())
        g::Ne_Make_StrFromCStr(reinterpret_cast<g::NeStr **>(label), key.c_str(), 0, 0);
}

bool choice_push(void *wizard, const std::string &group)
{
    auto options = bytes(wizard, OPTIONS);
    if (options.empty() || options.back() < cl::FIRST_CHOICE_OPTION)
        return false;
    ChoiceEntry e;
    if (!entry_of(group, options.back(), e))
        return false;
    uintptr_t b = 0, end = 0;
    if (!mem::read(reinterpret_cast<uintptr_t>(wizard) + OPTIONS + 8, end) || !end)
        return false;
    auto *last = reinterpret_cast<uint8_t *>(end - 1);
    size_t before = bytes(wizard, STEPS).size();
    *last = cl::OPT_TO_CONFIRM;
    orig_push(wizard);
    *last = uint8_t(e.c.option);
    uint8_t next = cl::next_step(e.c, options);
    if (bytes(wizard, STEPS).size() == before + 1 && mem::read(reinterpret_cast<uintptr_t>(wizard) + STEPS + 8, b) && b)
        *reinterpret_cast<uint8_t *>(b - 1) = next;
    note(9, "[wizard] %s: choice %s pushes step %s", group.c_str(), e.c.id.c_str(), std::to_string(next).c_str());
    return true;
}

void choice_after_push(void *wizard, const std::string &group, uint8_t *at, const std::vector<uint8_t> &steps_before)
{
    if (!at || !cl::force_team_icons(all_choices(group), group, *at, steps_before, bytes(wizard, OPTIONS)))
        return;
    await_picker(group);
    auto choices = choices_of(group);
    if (!cl::force_team_icons(choices, group, *at, steps_before, bytes(wizard, OPTIONS)))
        return;
    std::string was = std::to_string(*at);
    *at = cl::STEP_TEAM_ICONS;
    swofty::log("[wizard] %s: the game left out the team icons step (its feature flag is off); step %s replaced by "
                "step 16 for the wizard's choices",
                group.c_str(), was.c_str());
}

int choice_picked(uint32_t option)
{
    void *wizard = reinterpret_cast<void *>(running.load());
    if (!wizard)
        return SWOFTY_ASSET_LATE;
    return cl::has(bytes(wizard, OPTIONS), option) ? 1 : 0;
}

int choice_chosen_text(uint32_t option, const char *text)
{
    if (option < cl::FIRST_CHOICE_OPTION || option > 0xff)
        return SWOFTY_ASSET_INVALID;
    const SwoftyLang *lang = runtime::lang_table();
    std::string key = text_key(option);
    std::lock_guard<std::mutex> lk(text_lock);
    if (!text || !*text) {
        texts.erase(option);
        if (lang)
            lang->override_clear("*", key.c_str());
        return SWOFTY_ASSET_OK;
    }
    void *wizard = reinterpret_cast<void *>(running.load());
    if (!wizard || !cl::has(bytes(wizard, OPTIONS), option))
        return SWOFTY_ASSET_LATE;
    if (!lang || lang->override_set("*", key.c_str(), text) != SWOFTY_ASSET_OK)
        return SWOFTY_ASSET_UNAVAILABLE;
    texts[option] = {reinterpret_cast<uintptr_t>(wizard), option};
    return SWOFTY_ASSET_OK;
}

void choice_sweep(void *wizard)
{
    if (!wizard)
        return;
    auto options = bytes(wizard, OPTIONS);
    {
        std::lock_guard<std::mutex> lk(text_lock);
        std::vector<uint32_t> gone;
        for (auto &[option, hold] : texts)
            if (!cl::holds(hold, reinterpret_cast<uintptr_t>(wizard), options))
                gone.push_back(option);
        for (uint32_t option : gone)
            drop_text(option, "the wizard no longer holds the option");
    }
    career::my_team::overview_sweep(reinterpret_cast<uintptr_t>(wizard), options);
}

int choice_step_route(void *vm)
{
    void *wizard = reinterpret_cast<void *>(running.load());
    if (!wizard)
        return SWOFTY_ASSET_LATE;
    auto steps = bytes(wizard, STEPS);
    std::string route = steps.empty() ? std::string() : step_route_of(steps.back());
    if (route.empty())
        return SWOFTY_ASSET_UNAVAILABLE;
    if (!fire_route(vm, route.c_str()))
        return SWOFTY_ASSET_UNAVAILABLE;
    swofty::log("[wizard] %s: opens step %u (%s)", wizard_group(wizard).c_str(), unsigned(steps.back()), route.c_str());
    return SWOFTY_ASSET_OK;
}

void *running_wizard() { return reinterpret_cast<void *>(running.load()); }

void *team_icons_vm() { return reinterpret_cast<void *>(icons_vm.load()); }

bool in_choice_press() { return pressing.load(); }

void refuse_press()
{
    press_routed = false;
    press_refused = true;
}

void prefetch_picker_routes() { picker.start(read_picker_routes); }

bool fire_route(void *vm, const char *route)
{
    if (!fire_raw(vm, route))
        return false;
    if (pressing.load())
        press_routed = true;
    return true;
}

std::string last_step_route(void *wizard)
{
    auto steps = bytes(wizard, STEPS);
    return steps.empty() ? std::string() : step_route_of(steps.back());
}

}
