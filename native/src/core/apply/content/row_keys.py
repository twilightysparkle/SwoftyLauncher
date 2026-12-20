#!/usr/bin/env python3
"""Write row_keys.inc: the row keys of the tables the content registries copy rows in, per row shape, from the
launcher's packages/core/src/games/f1_25/activation/row_keys.txt.gz (the same lines: `@shape`, then its keys; `+word` is a nested
table). Run it after that file changes."""

import gzip
import os
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
SOURCE = HERE.parents[4] / "packages" / "core" / "src" / "games" / "f1_25" / "activation" / "row_keys.txt.gz"
ROOTS = ["audio.audio_bundle_settings.audio_bundle_settings_N", "car_setup.presets.vehicle_package_setups_N",
         "drs.drs_allowed_lap.drs_allowed_lap_group_N",
         "entrants.entrant_lists.entrant_list_N", "entrants.entrant_lists.entrants.entrant_N",
         "entrants.standings.standings_N", "entrants.vehicles.vehicle_N",
         "entrants.vehicles.vehicle_packages.vehicle_package_N", "game_setup.scenarios.scenario_N",
         "options_system.options.multiplayer.options_folder_N.option_N.value_N",
         "customisation.custom_avatar.helmets.Helmet_N", "customisation.custom_avatar.suits.Suit_N",
         "customisation.custom_avatar.gloves.Gloves_N", "entrants.animation.driver_heads.driver_head_N",
         "entrants.driver_customisations.folder_N", "entrants.team_customisation.team_customisation_for_year_N",
         "entrants.drivers.driver_N", "driver_statistics.driver_statistics.DriverStatisticsHolder_N",
         "engine_management.driver_wear_rates.driver_wear_rate_N",
         "entrants.teams.team_N", "pit_lane.pit_times.team_pit_times_N", "bank.initial_team_cash.InitialTeamCash_N",
         "showroom.teams_history.team_history_N", "leaderboards.leaderboard_descriptor_N",
         "game_setup.session_standings.session_standing_preset_N", "game_setup.seasons.season_N",
         "game_setup.branding.game_setup_branding_N",
         "track_data.track_layers.TrackLayer_N", "game_modes.ModeChampionship_N", "championships.Championship_N",
         "career.my_team_renown_and_form.MyTeamRenownAndFormDataGroup_N"]
CATALOG = HERE.parents[4] / "tools" / "gamedb" / "catalog" / "keys.tsv.gz"
CATALOGUED = ["facilities.facilities.Facilities_N.team_developments.TeamDevelopment_N",
              "driver_market.driver_market.DataGroup_N.team_driver_rating_range_requirements."
              "TeamDriverRatingRangeRequirement_N",
              "driver_market.driver_market.DataGroup_N.driver_retirements.DriverRetirementSchedule_N.DriverRetirement_N",
              "driver_market.driver_market.DataGroup_N.driver_firings.DriverFiredSchedule_N.DriverFired_N",
              "recognition.RecognitionDataGroup_N.team_modifiers.TeamModifier_N",
              "career.my_team_renown_and_form.MyTeamRenownAndFormDataGroup_N.initial_renown_and_form."
              "InitialTeamRenownAndForm_N",
              "career.my_team_sponsors.MyTeamSponsorsDataGroup_N.team_primary_sponsors.team_primary_sponsor_N"]


# Rows whose tables sit in a field group (game_modes.ModeChampionship_N.championships.ChampionshipReference_N), which
# the launcher's row_keys.txt.gz leaves out: linked as `+group.word` from the key catalogue.
GROUPED = ["game_modes.ModeChampionship_N", "career.my_team_renown_and_form.MyTeamRenownAndFormDataGroup_N"]


def catalog_tables():
    tables = {}
    for line in gzip.decompress(CATALOG.read_bytes()).decode().splitlines()[1:]:
        cols = line.split("\t")
        if len(cols) > 2:
            tables.setdefault(cols[1], []).append(cols[2])
    return tables


def table_shape(tables, table):
    keys = [f for f in tables[table] if not (f.startswith("_") and f.endswith("_instancecount_"))]
    nested = sorted({t[len(table) + 1:-2] for t in tables if t.startswith(table + ".") and t.endswith("_N")
                     and "." not in t[len(table) + 1:]})
    return keys + ["+" + n for n in nested]


def catalogued():
    """Shapes the launcher's row_keys.txt.gz lacks (rows nested in a data group), from the key catalogue: a table's
    fields, with `+word` for each nested table below it."""
    tables = catalog_tables()
    out = {}
    for root in CATALOGUED:
        for table in sorted(t for t in tables if t == root or t.startswith(root + ".")):
            out[table] = table_shape(tables, table)
    return out


def grouped(shapes):
    tables = catalog_tables()
    for root in GROUPED:
        for table in sorted(t for t in tables if t.startswith(root + ".") and t.endswith("_N")):
            rest = table[len(root) + 1:]
            if "." not in rest:
                continue
            if "_N" not in rest.rsplit(".", 1)[0] and "+" + rest[:-2] not in shapes[root]:
                shapes[root].append("+" + rest[:-2])
            shapes.setdefault(table, table_shape(tables, table))


EXTRA = {
    "entrants.drivers.driver_N": (Path(os.environ.get("SWOFTY_ADDON_REPOS") or HERE.parents[4].parent) / "classic-seasons" / "classic-seasons-2019" / "db" / "season.json",
                                  "entrants.drivers.driver"),
}


def main():
    shapes, current = {}, None
    for line in gzip.decompress(SOURCE.read_bytes()).decode().splitlines():
        if not line or line.startswith("#"):
            continue
        if line.startswith("@"):
            current = shapes.setdefault(line[1:], [])
        elif current is not None:
            current.append(line)
    for shape, (path, table) in EXTRA.items():
        listed = json.loads(path.read_text())["fields"][table]
        shapes[shape] += [k for k in listed if k not in shapes[shape]]
    shapes.update(catalogued())
    grouped(shapes)
    keep = sorted(s for s in shapes if any(s == r or s.startswith(r + ".") for r in ROOTS + CATALOGUED))
    missing = [r for r in ROOTS if r not in shapes]
    if missing:
        raise SystemExit(f"row_keys.txt.gz has no {', '.join(missing)}")
    body = "\n".join(f"@{s}\n" + "\n".join(shapes[s]) for s in keep)
    chunks = [body[i:i + 8000] for i in range(0, len(body), 8000)]
    out = ["// Generated by row_keys.py from packages/core/src/games/f1_25/activation/row_keys.txt.gz. Do not edit by hand.",
           "inline constexpr const char *ROW_KEYS[] = {"]
    out += [f'    R"keys({c})keys",' for c in chunks]
    out.append("};")
    (HERE / "row_keys.inc").write_text("\n".join(out) + "\n")
    print(f"row_keys.inc: {len(keep)} shapes, {sum(len(shapes[s]) for s in keep)} keys")


if __name__ == "__main__":
    main()
