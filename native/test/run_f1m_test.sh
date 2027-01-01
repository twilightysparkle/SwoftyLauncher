#!/usr/bin/env bash
# Runs the F1 Manager 2024 native tests on the programs native/test/manifest.py builds for them into the folder given
# as $1: the loader's gate and track.slots, the core and its bridge on the host, and a check that
# native/f1m/core/sites.h and native/f1m/common/loader_rows.h are what native/f1m/re/db makes. The manifest also links
# swofty_std.dll for Windows, so the core's Windows side compiles, and the plugin of templates/f1m-native-addon. Run it
# as native/test/run_tests.sh f1m, which builds them first.
set -euo pipefail
SELF=$(readlink -f "$0")
cd "$(dirname "$SELF")/.."
[ -n "${SWOFTY_TEST_GRAPH:-}" ] || exec test/run_tests.sh f1m
OUT=$1
python3 f1m/tools/sites.py f1m/re/db "$OUT/sites.h" "$OUT/loader_rows.h"
if ! cmp -s "$OUT/sites.h" f1m/core/sites.h || ! cmp -s "$OUT/loader_rows.h" f1m/common/loader_rows.h; then
    echo "f1m: native/f1m/core/sites.h or native/f1m/common/loader_rows.h is not what native/f1m/re/db makes; run" \
        "python3 native/f1m/tools/sites.py native/f1m/re/db native/f1m/core/sites.h native/f1m/common/loader_rows.h" >&2
    exit 1
fi
echo "f1m: sites.h and loader_rows.h match native/f1m/re/db"
python3 f1m/tools/support.py f1m/re/db "$OUT/build_table.rs"
if ! cmp -s "$OUT/build_table.rs" ../packages/core/src/games/f1_manager_24/build_table.rs; then
    echo "f1m: packages/core/src/games/f1_manager_24/build_table.rs is not what native/f1m/re/db makes; run" \
        "python3 native/f1m/tools/support.py native/f1m/re/db packages/core/src/games/f1_manager_24/build_table.rs" >&2
    exit 1
fi
echo "f1m: build_table.rs matches native/f1m/re/db"
python3 f1m/tools/test_builds.py
python3 -I f1m/tools/test_kepler_def.py
"$OUT/f1m_gate_test"
"$OUT/f1m_track_guard_test"
"$OUT/f1m_track_fallback_test"
"$OUT/f1m_string_guard_test"
"$OUT/f1m_draw_guard_test"
"$OUT/f1m_reentry_test"
"$OUT/f1m_heap_guard_test"
"$OUT/f1m_core_test"
"$OUT/f1m_bridge_test"
"$OUT/f1m_live_test"
python3 -I test/f1m/database_images.py "$OUT/f1m-databases"
"$OUT/f1m_database_test" "$OUT/f1m-databases"
"$OUT/f1m_follow_slice_test"
"$OUT/f1m_render_check_test"
"$OUT/f1m_looks_test"
"$OUT/f1m_race_rules_test"
"$OUT/f1m_frame_limit_test"
"$OUT/f1m_ue_table_test"
"$OUT/f1m_mixin_test"
"$OUT/f1m_guard_test"
"$OUT/f1m_crash_test"
