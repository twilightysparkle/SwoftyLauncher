#include <swofty/career_wizard.hpp>
#include <swofty/mfd.hpp>
#include <swofty/my_team.hpp>
#include <swofty/systems/career.hpp>
#include <swofty/systems/ai.hpp>
#include <swofty/systems/cars.hpp>
#include <swofty/systems/content.hpp>
#include <swofty/systems/laps.hpp>
#include <swofty/systems/pitlane.hpp>
#include <swofty/systems/race_control.hpp>
#include <swofty/systems/sessions.hpp>
#include <swofty/systems/sounds.hpp>
#include <swofty/systems/spectator.hpp>
#include <swofty/systems/radio.hpp>
#include <swofty/systems/voice.hpp>
#include <swofty/systems/speech.hpp>
#include <swofty/systems/tracks.hpp>
#include <swofty/systems/tyre_damage.hpp>
#include <swofty/systems/ui.hpp>
#include <swofty/systems/weather.hpp>

#include "core/hooks/core_events.hpp"
#include "core/hooks/hooks.hpp"
#include "core/hooks/payloads.hpp"

namespace swofty_core::hooks::events {
namespace {

constexpr bool same(const char *a, const char *b)
{
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

template <class E> constexpr bool declared(uint32_t kind)
{
    for (auto &e : catalogue::EVENTS)
        if (same(e.id, E::point))
            return e.kind == kind && e.version == E::version;
    return false;
}

namespace ce = swofty::career::events;
namespace ca = swofty::cars::events;
namespace so = swofty::sounds::events;

static_assert(declared<ce::SeasonStart>(SWOFTY_POINT_NOTIFY));
static_assert(declared<ce::AddActivity>(SWOFTY_POINT_CANCEL));
static_assert(declared<ce::ContractDecide>(SWOFTY_POINT_CANCEL));
static_assert(declared<ce::ContractSign>(SWOFTY_POINT_CANCEL));
static_assert(declared<swofty::tracks::events::FuelLoad>(SWOFTY_POINT_CANCEL));
static_assert(declared<ce::StandingsRebuild>(SWOFTY_POINT_MODIFY));
static_assert(declared<ce::Created>(SWOFTY_POINT_NOTIFY));
static_assert(declared<ce::Loaded>(SWOFTY_POINT_NOTIFY));
static_assert(declared<ce::Unloaded>(SWOFTY_POINT_NOTIFY));
static_assert(declared<ce::SeasonEnd>(SWOFTY_POINT_NOTIFY));
static_assert(declared<ce::SeasonBreak>(SWOFTY_POINT_NOTIFY));
static_assert(declared<ce::Saving>(SWOFTY_POINT_MODIFY));
static_assert(declared<ce::Saved>(SWOFTY_POINT_NOTIFY));
static_assert(declared<ce::Missing>(SWOFTY_POINT_NOTIFY));
static_assert(declared<ca::UpgradesFit>(SWOFTY_POINT_MODIFY));
static_assert(declared<ca::VtfRead>(SWOFTY_POINT_MODIFY));
static_assert(declared<ca::Built>(SWOFTY_POINT_NOTIFY));
static_assert(declared<ca::Reset>(SWOFTY_POINT_NOTIFY));
static_assert(declared<ca::UpgradesReplayed>(SWOFTY_POINT_NOTIFY));
static_assert(declared<ca::SetupApplied>(SWOFTY_POINT_NOTIFY));
static_assert(declared<ca::PartsRegister>(SWOFTY_POINT_NOTIFY));
static_assert(declared<ca::Damage>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::sessions::events::Pit>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::sessions::events::PitStop>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::sessions::events::PitStopTyres>(SWOFTY_POINT_NOTIFY));
static_assert(declared<ca::ControllersRebuilt>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::ai::events::ControllerUpdate>(SWOFTY_POINT_CANCEL));
static_assert(declared<swofty::sessions::events::PlayerControl>(SWOFTY_POINT_CANCEL));
static_assert(declared<swofty::sessions::events::Lap>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::race_control::events::Flag>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::race_control::events::SafetyCar>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::race_control::events::RedFlag>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::race_control::events::Sector>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::race_control::events::CarStatus>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::race_control::events::Penalty>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::race_control::events::PenaltyServed>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::race_control::events::Drs>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::race_control::events::StartLights>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::race_control::events::SafetyCarPhase>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::race_control::events::FastestLap>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::race_control::events::Classification>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::race_control::events::StartReaction>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::tyre_damage::events::Damage>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::speech::events::Line>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::speech::events::Timed>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::speech::events::Ended>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::speech::events::Dropped>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::radio::events::Line>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::radio::events::Started>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::radio::events::Ended>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::hud::mfd::events::Row>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::voice::events::Listen>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::voice::events::Command>(SWOFTY_POINT_CANCEL));
static_assert(declared<swofty::laps::events::Sealing>(SWOFTY_POINT_MODIFY));
static_assert(declared<swofty::weather::events::Setup>(SWOFTY_POINT_MODIFY));
static_assert(declared<swofty::laps::events::Recorded>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::career::my_team::events::Adopted>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::spectator::events::HudVisible>(SWOFTY_POINT_MODIFY));
static_assert(declared<so::BundleResolve>(SWOFTY_POINT_MODIFY));
static_assert(declared<swofty::pitlane::events::GarageLeave>(SWOFTY_POINT_CANCEL));
static_assert(declared<swofty::ui::events::EraTiles>(SWOFTY_POINT_MODIFY));
static_assert(declared<swofty::ui::events::HomeTiles>(SWOFTY_POINT_MODIFY));
static_assert(declared<swofty::ui::events::CareerContentTiles>(SWOFTY_POINT_MODIFY));
static_assert(declared<swofty::ui::events::CarCategoryTiles>(SWOFTY_POINT_MODIFY));
static_assert(declared<swofty::ui::events::TrackSelectBuild>(SWOFTY_POINT_MODIFY));
static_assert(declared<swofty::ui::events::ScreenBuilt>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::ui::events::RouteOpen>(SWOFTY_POINT_CANCEL));
static_assert(declared<swofty::ui::events::VmResolve>(SWOFTY_POINT_MODIFY));
static_assert(declared<swofty::ui::events::LangLookup>(SWOFTY_POINT_MODIFY));
static_assert(declared<swofty::ui::events::MfdPages>(SWOFTY_POINT_MODIFY));
static_assert(declared<swofty::career::wizard::events::Choice>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::career::my_team::events::TeamPicked>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::career::my_team::events::TeamSwitched>(SWOFTY_POINT_NOTIFY));
static_assert(declared<swofty::career::my_team::events::OfferResult>(SWOFTY_POINT_NOTIFY));
static_assert(sizeof(ce::Loaded) == sizeof(Shell) && sizeof(ce::Created) == sizeof(Shell));

constexpr auto fire_core = [](auto &e) { return fire(e); };

template <class E> bool shell()
{
    E e{};
    return fire(e);
}

}

bool career_created() { return shell<ce::Created>(); }
bool career_season_end() { return shell<ce::SeasonEnd>(); }
bool career_season_break() { return shell<ce::SeasonBreak>(); }
bool career_saving() { return shell<ce::Saving>(); }
bool career_saved() { return shell<ce::Saved>(); }
bool career_missing() { return shell<ce::Missing>(); }

bool career_wizard_choice(const char *group, const char *id, uint32_t option)
{
    swofty::career::wizard::events::Choice e{};
    e.group = group;
    e.id = id;
    e.option = option;
    return fire(e);
}

bool my_team_team_picked(uint32_t team, uint32_t teammate, const char *team_label, const char *team_name)
{
    swofty::career::my_team::events::TeamPicked e{};
    e.team = team;
    e.teammate = teammate;
    e.team_label = team_label;
    e.team_name = team_name;
    return fire(e);
}

bool career_season_start(int year, int season_index)
{
    ce::SeasonStart e{};
    e.year = year;
    e.season_index = season_index;
    return fire(e);
}

bool career_add_activity(ce::AddActivity &payload) { return fire(payload); }
bool career_standings_rebuild(ce::StandingsRebuild &payload) { return fire(payload); }
bool car_upgrades_fit(ca::UpgradesFit &payload) { return fire(payload); }
bool car_vtf_read(ca::VtfRead &payload) { return fire(payload); }
bool car_built(ca::Built &payload) { return fire(payload); }
bool car_reset(ca::Reset &payload) { return fire(payload); }
bool car_upgrades_replayed(ca::UpgradesReplayed &payload) { return fire(payload); }
bool car_setup_applied(ca::SetupApplied &payload) { return fire(payload); }
bool car_parts_register(ca::PartsRegister &payload) { return fire(payload); }
bool audio_bundle_resolve(so::BundleResolve &payload) { return fire(payload); }

bool car_upgrades_fit(int32_t car, const char *vehicle, swofty::cars::Department department, float driver_stat, float &rating)
{
    return payloads::upgrades_fit(fire_core, car, vehicle, department, driver_stat, rating);
}

bool car_vtf_read(const swofty::cars::live::Car &car, const char *section, const char *field, const char *upgrade, float &value)
{
    return payloads::vtf_read(fire_core, car, section, field, upgrade, value);
}

bool car_built(const swofty::cars::live::Car &car) { return payloads::built(fire_core, car); }
bool car_reset(const swofty::cars::live::Car &car, bool upgrade) { return payloads::reset(fire_core, car, upgrade); }
bool car_upgrades_replayed(const swofty::cars::live::Car &car, float progress)
{
    return payloads::upgrades_replayed(fire_core, car, progress);
}
bool car_setup_applied(const swofty::cars::live::Car &car, const int32_t *steps)
{
    return payloads::setup_applied(fire_core, car, steps);
}

bool car_parts_register(int32_t car, const char *vehicle, void *front_wing, const payloads::PartSink &add)
{
    return payloads::parts_register(fire_core, car, vehicle, front_wing, add);
}

bool audio_bundle_resolve(int32_t car, const char *vehicle, const char *switch_name, std::string &engine_sound)
{
    return payloads::bundle_resolve(fire_core, car, vehicle, switch_name, engine_sound);
}

bool car_damage(const swofty::cars::live::Car &car, uint32_t part, float amount)
{
    return payloads::damage(fire_core, car, part, amount);
}

bool session_pit(uint32_t car, uint32_t previous, uint32_t status) { return payloads::pit(fire_core, car, previous, status); }

bool session_pit_stop(uint32_t car, uint32_t stops) { return payloads::pit_stop(fire_core, car, stops); }

bool session_pit_stop_tyres(uint32_t car, bool kept) { return payloads::pit_stop_tyres(fire_core, car, kept); }

bool session_garage_leave(swofty::pitlane::events::GarageLeave &payload) { return fire(payload); }

bool session_lap(uint32_t car)
{
    swofty::sessions::events::Lap e{};
    e.car = swofty::cars::live::Car(car);
    return fire(e);
}

bool session_flag(swofty::race_control::events::Flag &payload) { return fire(payload); }
bool session_safety_car(swofty::race_control::events::SafetyCar &payload) { return fire(payload); }
bool session_red_flag(swofty::race_control::events::RedFlag &payload) { return fire(payload); }
bool session_penalty(swofty::race_control::events::Penalty &payload) { return fire(payload); }
bool session_penalty_served(swofty::race_control::events::PenaltyServed &payload) { return fire(payload); }
bool session_drs(swofty::race_control::events::Drs &payload) { return fire(payload); }
bool session_start_lights(swofty::race_control::events::StartLights &payload) { return fire(payload); }
bool session_safety_car_phase(swofty::race_control::events::SafetyCarPhase &payload) { return fire(payload); }
bool session_fastest_lap(swofty::race_control::events::FastestLap &payload) { return fire(payload); }
bool session_classification(swofty::race_control::events::Classification &payload) { return fire(payload); }
bool session_start_reaction(swofty::race_control::events::StartReaction &payload) { return fire(payload); }
bool session_sector(swofty::race_control::events::Sector &payload) { return fire(payload); }
bool session_car_status(swofty::race_control::events::CarStatus &payload) { return fire(payload); }
bool car_tyre_damage(swofty::tyre_damage::events::Damage &payload) { return fire(payload); }
bool speech_line(swofty::speech::events::Line &payload) { return fire(payload); }
bool speech_line_timed(swofty::speech::events::Timed &payload) { return fire(payload); }
bool speech_line_end(swofty::speech::events::Ended &payload) { return fire(payload); }
bool speech_line_dropped(swofty::speech::events::Dropped &payload) { return fire(payload); }
bool radio_line(swofty::radio::events::Line &payload) { return fire(payload); }
bool radio_line_start(swofty::radio::events::Started &payload) { return fire(payload); }
bool radio_line_end(swofty::radio::events::Ended &payload) { return fire(payload); }
bool mfd_row(swofty::hud::mfd::events::Row &payload) { return fire(payload); }
bool voice_listen(swofty::voice::events::Listen &payload) { return fire(payload); }
bool voice_command(swofty::voice::events::Command &payload) { return fire(payload); }

bool laps_sealing(swofty::laps::events::Sealing &payload) { return fire(payload); }
bool weather_setup(swofty::weather::events::Setup &payload) { return fire(payload); }

bool my_team_adopted(uint32_t team, const char *data_group)
{
    swofty::career::my_team::events::Adopted e{};
    e.team = team;
    e.data_group = data_group;
    return fire(e);
}

bool my_team_team_switched(uint32_t from_team, uint32_t from_kind, uint32_t to_team, uint32_t to_kind, uint32_t flags,
                           uint32_t released)
{
    swofty::career::my_team::events::TeamSwitched e{};
    e.from_team = from_team;
    e.from_kind = from_kind;
    e.to_team = to_team;
    e.to_kind = to_kind;
    e.flags = flags;
    e.released = released;
    return fire(e);
}

bool my_team_offer_result(uint32_t token, uint32_t outcome, uint32_t team, uint32_t kind, int32_t code, const char *message)
{
    swofty::career::my_team::events::OfferResult e{};
    e.token = token;
    e.outcome = outcome;
    e.team = team;
    e.kind = kind;
    e.code = code;
    e.message = message;
    return fire(e);
}

bool laps_recorded(const char *path, int32_t time_ms, int32_t valid)
{
    swofty::laps::events::Recorded e{};
    e.path_str = path;
    e.time_ms = time_ms;
    e.valid = valid;
    return fire(e);
}

}
