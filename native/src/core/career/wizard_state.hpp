#pragma once

#include <windows.h>

#include <atomic>
#include <cstdint>
#include <mutex>
#include <string>
#include <vector>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include "core/career/wizard_choice_logic.hpp"

// What the career wizard's entries, API and core mixin sets (career_wizard.cpp) and its game hooks (wizard_hooks.cpp)
// share: the entry kinds, the wizard and header layout, the wrapped functions' originals, the entries and their
// effective list, the last tile's group, the hidden driver tabs, and the capped note line.
namespace career::wizard {

namespace mem = swofty::mem;
constexpr uintptr_t NESTR_CHARS = 0x09;
constexpr uintptr_t WIZARD_GROUP = 0x128, STEPS = 0xe0, OPTIONS = 0x100, VM_WIZARD = 0x270, HEADER_BUILD = 0x270,
                    HEADER_TABS = 0x2b8;
constexpr size_t TAB_ITEM = 0x70, CONTENT_TAB = 0x30, MAX_TABS = 64;

using StartsInF1 = bool(void *entrants, void *wizard_data, const char *group);
using PushStep = void(void *wizard);
using BuildTabs = int64_t(void *tabs, void *alloc, void *node, const void *group);
using SetTabState = void(void *header, uint64_t tab, uint8_t content_visible, uint8_t enabled);

enum Kind { START, TILE_ROUTE, STEP, OPTION, CONFIRM_ROUTE, TAB };

struct Entry {
    Kind kind;
    std::string group, from, to;
    uint32_t a, b;
    HMODULE owner;
    std::string addon;
};

struct ChoiceEntry {
    choice_logic::Choice c;
    std::string title, description, chosen, route;
    HMODULE owner;
    std::string addon;
};

extern StartsInF1 *orig_starts;
extern PushStep *orig_push;
extern PushStep *orig_push_after_settings;
extern BuildTabs *orig_tabs;
extern SetTabState *orig_tab_state;

extern std::mutex lock;
extern std::vector<Entry> entries, effective;
extern std::vector<ChoiceEntry> choice_entries, effective_choices;
extern std::string last_tile;
extern std::atomic<uintptr_t> hidden_header;
extern std::atomic<uint64_t> hidden_tabs;
extern std::atomic<bool> any;

// Rebuilds the effective lists (entries and choices) from the registry's wizard records, in load order; the caller
// holds lock.
void rebuild_effective();
// Whether any effective entry or choice exists; the caller holds lock.
bool any_effective();
// A copy of s that lives as long as the core, for a route name the game keeps a pointer to.
const char *intern(const std::string &s);
// Logs fmt with up to three strings while note line `which` has logged fewer than 6 times.
void note(int which, const char *fmt, const char *a = "", const char *b = "", const char *c = "");
std::string read_cstr(uintptr_t p);
std::string nestr(uintptr_t p);
// The data group the wizard state carries at +0x128.
std::string wizard_group(const void *wizard);

// Whether an effective entry of `kind` for `group` matches, newest first.
template <class F> bool find(Kind kind, const std::string &group, F &&match)
{
    if (!any.load() || group.empty())
        return false;
    std::lock_guard<std::mutex> g(lock);
    rebuild_effective();
    for (auto it = effective.rbegin(); it != effective.rend(); ++it)
        if (it->kind == kind && it->group == group && match(*it))
            return true;
    return false;
}

// The wraps and the site the wizard's mixin sets install (wizard_hooks.cpp).
bool starts_in_f1(void *entrants, void *wizard_data, const char *group);
void push_step(void *wizard);
void push_after_settings(void *wizard);
void confirm_route(SwoftyContext *c);
int64_t build_tabs(void *tabs, void *alloc, void *node, const void *group);
void tab_state(void *header, uint64_t tab, uint8_t content_visible, uint8_t enabled);

// Wizard choices (wizard_choices.cpp): the team icons build wrap, the team icons command site, the breadcrumb text
// wrap and the parts of push_step that belong to choices.
using TeamIconsBuild = void(void *vm);
using ChosenText = void(void *wizard, uint8_t option, void **label, void **value);
extern TeamIconsBuild *orig_team_icons;
extern ChosenText *orig_chosen;
void team_icons_build(void *vm);
void team_icons_command(SwoftyContext *c);
void chosen_text(void *wizard, uint8_t option, void **label, void **value);
// Before the game's push: true when the last option is a choice's, which push_step then pushes itself.
bool choice_push(void *wizard, const std::string &group);
// After the game pushed `pushed` (the last step byte at `at`): sends a My Team wizard through the team icons step.
void choice_after_push(void *wizard, const std::string &group, uint8_t *at, const std::vector<uint8_t> &steps_before);
std::vector<uint8_t> bytes(const void *wizard, uintptr_t vec);
void note_wizard(void *wizard);
// SwoftyCareerWizardChoices' calls on the running wizard.
int choice_picked(uint32_t option);
int choice_chosen_text(uint32_t option, const char *text);
// Drops what addons set for a choice's pick (chosen texts, the My Team overview's hidden tiles and seed) once the
// wizard no longer holds the choice's option; push_step and the team icons build call it.
void choice_sweep(void *wizard);
int choice_step_route(void *vm);

// For the My Team team picker (my_team/picker.cpp): the running wizard, the team icons step's view model (the one whose
// press is being handled, else the last one built), whether a choice's press is being handled, a route fired from a
// view model (it counts as the press's route; refuse_press takes that back when the route found no screen to open,
// so the option and step the press pushed come off and the player stays on the team icons step), and the route of
// the wizard's last step. prefetch_picker_routes reads, off the game's threads, whether the game's UI files have the
// team picker's routes; without them, and until that is known, the team icons step's choices are hidden. The first
// step that needs the answer waits for it shortly, once in a game start; one built without it gets the choices when the
// game builds it again.
void *running_wizard();
void *team_icons_vm();
bool in_choice_press();
bool fire_route(void *vm, const char *route);
void refuse_press();
void prefetch_picker_routes();
std::string last_step_route(void *wizard);
// Whether the choices part (its hooks and the My Team overview hooks) is installed.
bool choices_live();

}
