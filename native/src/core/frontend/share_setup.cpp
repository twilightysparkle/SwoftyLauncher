#include "core/frontend/share_setup.hpp"

#include "core/apply/moments.hpp"
#include "core/frontend/share_setup_logic.hpp"
#include "core/frontend/ui_vm.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/files.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <mutex>

// The Share Car Setup row under Equal Performance on the Time Trial team select (share_setup_logic.hpp).
//
// Game_SoloTeamSelectVm_HandleCommand 0x141c001f0 gets every command of the screen and returns without writing anything
// for one it doesn't know. The wrap takes the row's two commands and leaves the rest to the game. The Grand Prix uses
// the same screen, so the row shows only while the game mode is Time Trial. The choice is kept in share_setup.txt in
// the folder of files_root(), and counts only once the row has been on screen in this run: without the row the driver
// couldn't see or change it.
//
// SWOFTY_SHARE_SETUP=0 turns the row off; nothing is shared then.

namespace frontend::share_setup {

namespace {

namespace guards = swofty_core::guards;
namespace moments = swofty_core::apply::moments;

using Handle = uint64_t(void *vm, uint32_t **cmd);

constexpr const char *MIXIN = "swofty_core.dll (share car setup)";
constexpr const char *HANDLE = "Game_SoloTeamSelectVm_HandleCommand";
constexpr const wchar_t *FILE_NAME = L"share_setup.txt";
constexpr size_t FILE_LIMIT = 64;
constexpr int LOG_FIRST = 12;

Handle *orig = nullptr;
constinit std::atomic<bool> share{false}, seen{false};
constinit std::once_flag loaded;
constinit guards::LogFirst<LOG_FIRST> logged{"changes"};

bool chosen()
{
    std::call_once(loaded, [] { share = from_text(runtime::read_file(runtime::files_root() + FILE_NAME, FILE_LIMIT)); });
    return share;
}

bool time_trial() { return moments::mode_kind() == swofty_core::apply::facts::ModeKind::time_trial; }

void publish(bool shown)
{
    int32_t on = shown ? 1 : 0;
    bool choice = chosen();
    Lines text = lines_of(choice);
    bool ok = ui_vm_set_path(TITLE, 0, text.title);
    ok = ui_vm_set_path(TEXT, 0, text.text) && ok;
    ok = ui_vm_set_path(SHOWN, 1, &on) && ok;
    if (auto line = logged.note())
        swofty::log("[laps] share car setup: %s, row %s%s%s", choice ? "yes" : "no", shown ? "shown" : "hidden",
                    ok ? "" : " (the menu data could not be written)", line.tail);
}

void toggle()
{
    if (!time_trial())
        return;
    bool to = !chosen();
    if (!runtime::write_file(runtime::files_root() + FILE_NAME, to_text(to)))
        swofty::log("[laps] share car setup: the choice could not be saved; it holds until the game closes");
    share = to;
    publish(true);
}

uint64_t handle(void *vm, uint32_t **cmd)
{
    uintptr_t at = 0;
    uint32_t hash = 0;
    if (cmd && swofty::mem::read(reinterpret_cast<uintptr_t>(cmd), at) && at && swofty::mem::read(at, hash)) {
        switch (command(hash)) {
        case Command::refresh:
            seen = seen || time_trial();
            publish(time_trial());
            return 0;
        case Command::toggle:
            toggle();
            return 0;
        case Command::other:
            break;
        }
    }
    return orig(vm, cmd);
}

guards::SiteGuard guard{guards::CoreSetId::share_setup,
                        {
                            .set = MIXIN,
                            .name = "[laps] share car setup",
                            .env = "SWOFTY_SHARE_SETUP",
                            .needs = {HANDLE},
                            .mixins = {{HANDLE, SWOFTY_MIXIN_WRAP, 100, (void *)&handle, (void **)&orig}},
                            .armed = "the Time Trial team select has a Share Car Setup choice under Equal Performance",
                            .on_armed = moments::mode_watch,
                        }};

}

bool shares() { return seen && chosen(); }

}
