#!/usr/bin/env python3
"""Checks native/f1m/loader/keplerapi.def, the stand-in for the game's KeplerAPI.dll: one forwarder per export to
KeplerAPI_real, sorted, none twice, with every KeplerAPI export the game's exe imports (read from F1Manager24.exe's
import table, 1.11.0 Steam). Standard library only."""

import hashlib
import re
import sys
from pathlib import Path

DEF = Path(__file__).resolve().parents[1] / "loader" / "keplerapi.def"
IMPORTED = {
    "KeplerAPI_CancelRequest",
    "KeplerAPI_DoIO",
    "KeplerAPI_Http_AddPersistentHeader",
    "KeplerAPI_Http_ParseHeaders",
    "KeplerAPI_Http_Request",
    "KeplerAPI_Initialise",
    "KeplerAPI_Shutdown",
    "KeplerAPI_Telemetry_Flush",
    "KeplerAPI_Telemetry_NamedJson",
    "KeplerAPI_User_Set",
}
# The names Steam 1.11.0's KeplerAPI.dll exports, by count and by the SHA-256 of them sorted, one per line.
EXPORTS = 179
EXPORTS_SHA256 = "25f5a1e12d4cb5ddbd93c4a40b02b617533dd5ee007d3d291e69085ab5bbfdb7"


def main() -> int:
    lines = DEF.read_text().splitlines()
    problems = []
    if lines[:2] != ["LIBRARY KeplerAPI.dll", "EXPORTS"]:
        problems.append("the first lines are not LIBRARY KeplerAPI.dll and EXPORTS")
    names = []
    for line in lines[2:]:
        m = re.fullmatch(r"    (KeplerAPI_\w+)=KeplerAPI_real\.\1", line)
        if not m:
            problems.append(f"not a forwarder to KeplerAPI_real of the same name: {line!r}")
        else:
            names.append(m.group(1))
    if len(names) != len(set(names)):
        problems.append("an export is listed twice")
    if names != sorted(names):
        problems.append("the exports are not sorted (kepler_def.py writes them sorted)")
    if len(names) != EXPORTS or hashlib.sha256("\n".join(names).encode()).hexdigest() != EXPORTS_SHA256:
        problems.append(f"the forwarders are not the {EXPORTS} names the game's KeplerAPI.dll exports")
    problems += [f"the exe imports {n}, which is not forwarded" for n in sorted(IMPORTED - set(names))]
    for p in problems:
        print(f"test_kepler_def: {p}", file=sys.stderr)
    if problems:
        return 1
    print(f"test_kepler_def: ok, {len(names)} forwarders, the exe's {len(IMPORTED)} imports among them")
    return 0


if __name__ == "__main__":
    sys.exit(main())
