#!/usr/bin/env bash
# Host-only. Every game function, global and site name the core asks for must be exported on every build, or sit in
# native/test/core_sites_unexported.txt with a reason. core_names_exported.py says how names are found.
set -euo pipefail
cd "$(dirname "$0")/../.."
python3 -B native/test/core_names_exported_test.py -q
exec python3 -B native/test/core_names_exported.py
