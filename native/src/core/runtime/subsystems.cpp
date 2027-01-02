#include "core/runtime/subsystems.hpp"

#include "core/apply/content/logos.hpp"
#include "core/diagnostics/crash/crash.hpp"
#include "core/diagnostics/graphics_heap.hpp"
#include "core/diagnostics/perf.hpp"
#include "core/diagnostics/race_watch.hpp"
#include "core/frontend/view_state.hpp"
#include "core/render/d3d12_hooks.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/lifecycle.hpp"
#include "core/runtime/runtime.hpp"
#include "core/runtime/settings.hpp"

namespace runtime {

namespace {

void attach_crash() { crash_attach(Runtime::instance().api(), Runtime::instance().dir()); }
void attach_settings() { settings_attach(Runtime::instance().api(), Runtime::instance().dir()); }

// postfx only observes barriers, and grade replaces some batches, so postfx subscribes first.
constexpr Subsystem SUBSYSTEMS[] = {
    {"crash", Start::attach, attach_crash},
    {"settings", Start::attach, attach_settings},
    {"perf", Start::attach, perf::attach},
    {"team logo slices ahead of the database load", Start::attach, swofty_core::apply::content::encode_logos_ahead},
    {"shared functions", Start::code_first, find_shared_functions},
    {"capacity: pit lane hooks", Start::code_first, pit_lane_capacity_setup},
    {"capacity relocations", Start::code_first, capacity_setup},
    {"crash: Ne_ReportMemoryError hook", Start::attach_code, crash_game_hooks},
    {"capacity: pit stream trace", Start::commit_code, pit_stream_trace_setup},
    {"popup: message system hook", Start::commit_code, popup_setup},
    {"mfd: development switch", Start::commit_code, mfd_setup},
    {"mfd: addon rows", Start::commit_code, mfd_rows_setup},
    {"mfd: page pip guard", Start::commit_code, mfd_pip_guard_setup},
    {"ui: tree size guard", Start::commit_code, ui_slots_guard_setup},
    {"osd editor: view model hooks", Start::commit_code, osd_editor_setup},
    {"view state hooks", Start::commit_code, frontend::view::setup},
    {"assets", Start::ready, assets_setup},
    {"resources", Start::ready, resources_setup},
    {"gamedb", Start::ready, gamedb_setup},
    {"dbread", Start::ready, dbread_setup},
    {"overlay", Start::ready, overlay_setup},
    {"lang", Start::ready, lang_override_setup},
    {"events", Start::ready, events_setup},
    {"hud", Start::ready, hud_setup},
    {"focus", Start::ready, focus_setup},
    {"osd editor", Start::ready, osd_editor_start},
    {"hud arm", Start::ready, hud_arm, Probe::open},
    {"D3D12 list observer", Start::ready, render::d3d12::list_observer_setup},
    {"postfx", Start::ready, postfx_setup},
    {"grade", Start::ready, grade_setup},
    {"srv clamp", Start::ready, srv_clamp_setup},
    {"gpu call trace", Start::ready, removal_trace_setup},
    {"rtas guard", Start::ready, rtas_guard_setup, Probe::close},
    {"live", Start::ready, live_setup},
    {"telemetry", Start::ready, telemetry_setup},
    {"placed record", Start::ready, placed_record_setup},
    {"standings rules", Start::ready, standings_rules_setup},
    {"season names", Start::ready, season_names_setup},
    {"net trace", Start::ready, net_trace_setup},
    {"udp ids", Start::ready, udp_ids_setup},
    {"local tiles", Start::ready, local_tiles_setup},
    {"session host", Start::ready, session_host_ready},
    {"test agent", Start::ready, testagent_setup},
    {"direct start", Start::ready, direct_start_setup},
    {"session loader probe", Start::ready, session_loader_setup},
    {"part pool log", Start::ready, part_pool_setup},
    {"lobby loop log", Start::ready, lobby_loop_setup},
    {"graphics heap log", Start::ready, graphics_heap_setup},
    {"pit probe", Start::ready, pit_probe_setup},
    {"field census", Start::ready, field_census_setup},
    {"boot route", Start::ready, boot_route_setup},
    {"asset loader", Start::ready, asset_loader_setup},
    {"team hq stall", Start::ready, team_hq_setup},
    {"stall ring wait", Start::ready, stall_ring_setup},
    {"load stall", Start::ready, load_stall_setup},
    {"race watch", Start::ready, race_watch_setup},
    {"perf sampler", Start::ready, perf::start},
};

}

std::span<const Subsystem> subsystems() { return SUBSYSTEMS; }

}
