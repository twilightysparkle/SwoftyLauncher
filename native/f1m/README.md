# Swofty Std native for F1 Manager 2024

The loader (`version.dll`) and the core (`swofty_std.dll`), built by `build.sh`. Like F1 25's, they are multi-version:
each analysed exe build is a known build with its own bindings, and nothing is read of an exe that is not one.

The loader is two proxies of one body (`loader/loader_core.h`): `version.dll` (the system's, forwarded through stubs) and
`carrier/KeplerAPI.dll` (`loader/keplerapi.c`), a stand-in for the game's own `KeplerAPI.dll` whose exports are all
forwarders to the game's DLL renamed `KeplerAPI_real.dll` (`loader/keplerapi.def`, from `tools/kepler_def.py` and the
Steam 1.11.0 DLL, sha256 `80ab0fc8...bf4cc`). It is for a copy where Windows loads its own `version.dll` and never the one
beside the exe (Exploit Protection's "prefer System32", a KnownDLLs entry, another program's module that got there first):
Windows has no `KeplerAPI.dll` to prefer. With both in the folder, the first loaded takes the mutex
`Local\SwoftyF1mLoader-<pid>` and the other only forwards. The launcher places it only after a session on the computer
showed `version.dll` kept out, over a `KeplerAPI.dll` it knows, and then without `version.dll` (`stand_in.rs`).

- **Versions.** A version is a distribution (Steam or Epic) and a game version, one file in `re/db/builds/`:
  `steam-1.11.0.json`, `epic-1.10.0.json`. `signatures.json` holds the rows (pattern, section, how the match resolves)
  as analysed on the KB build, Steam 1.11.0, whose file has no entries beyond its identity and `layout`. The core and
  the loader pick the running exe's build by SHA-256.
- **A build file** has the exe's identity (`sha256`, `size`, `pe_timestamp`, `image_base`, `distribution`, `version`),
  `sections`, and accounts for every row in exactly one of `hints` (the analysed pattern resolves exactly once in the
  mapped section; the match and target found), `overrides` (the row's fields on this build: its own `pattern`,
  `section`, `resolve`, `anchor`, `expect`, or just a `target` with the `expect` bytes to check there) and
  `unresolvable` (why it does not). `capabilities` records what is available. `sites.py` stops the build when a file
  leaves a row out, lists one twice, or records capabilities its rows do not give.
- **Sections.** The protector shuffles section names per build (Epic's `.udata` is a data section; its code is
  `.srdata`), so `sections` maps the analysed names onto the build's, and `buildport.py` finds them by layout: the KB
  file's `layout` gives each section's characteristics and its rank by size among sections with the same ones.
- **Capabilities** are per build and per row: one is available where every row it needs resolves (`capabilities.tsv`,
  `pending.tsv` rows never do), and a row the loader reads (`loader.tsv`) needs a target on the build. The core
  refuses the rest one by one, saying which row and why in `native.log` (`capability X: unavailable: <row>`, then
  `refused on <build>: <row>: <why>`); the loader says why `track.slots` stays off. On an exe that is no known build
  every capability is `unavailable: build` and nothing is touched. Steam 1.11.0 resolves exactly as it did before.
- **The launcher** reads the same files: `support.py` writes
  `packages/core/src/games/f1_manager_24/build_table.rs` (versions, exe identity, capabilities) and
  `build_support.rs` checks an exe against it (`check`, by size and PE timestamp, cached; `by_sha` where the SHA-256 is
  at hand). A build that lacks `track.slots` has its own-id tracks left out, never a refused Play.

`build.sh` and `native/test/run_tests.sh f1m` stop when `core/sites.h`, `common/loader_rows.h` or `build_table.rs` is
not what `re/db` makes; regenerate with

    python3 native/f1m/tools/sites.py native/f1m/re/db native/f1m/core/sites.h native/f1m/common/loader_rows.h
    python3 native/f1m/tools/support.py native/f1m/re/db packages/core/src/games/f1_manager_24/build_table.rs

## Porting a new build

1. Get the exe onto a machine that may hold it (game binaries do not leave it). Read it, never run it.
2. `python3 -I native/f1m/tools/buildport.py port F1Manager24.exe --distribution Epic --version 1.11.0` writes
   `re/db/builds/epic-1.11.0.json`: the section map, every row's match or miss, the capabilities, and a list of the
   misses by capability for an RE pass. It keeps the `overrides` an existing file for the same SHA-256 has.
3. For a miss the capability needs, find it in the exe, then put an `overrides` entry in the build file (a new
   `pattern` for the row on this build, or a `target` with `expect` bytes), move the row out of `unresolvable`, and run
   `buildport.py check F1Manager24.exe` and rewrite `capabilities` (re-run `port`, which keeps the override).
4. Regenerate the two outputs above and run the native and workspace checks. A new KB build is a different matter:
   `buildport.py kb` proves every `signatures.json` row reproduces on it and writes its `layout`.
5. `buildport.py check` re-reads an exe against its build file: the section map, each row's match and target and the
   capabilities.

Test: `python3 native/f1m/tools/test_builds.py` (also run by `native/test/run_tests.sh f1m`).

## Exit record

However the game ends its own process (`ExitProcess` or a return from `main`, `TerminateProcess` on itself, which is
Unreal's forced `RequestExit`, or `abort()`), `swofty_std.dll` appends one `exit: ` line to `native.log`: the exit code,
the last screen and `session_state`, and, for anything but code 0, the caller, the thread and a scan of the stack. A
game ended from another process runs none of this: the launcher then finds `exit record: on` with no `exit: ` line and
writes that the game was ended from outside.

When the game starts to quit (the menu's Quit or its window closing: Unreal's `RequestExit` posts the quit message on the
game's thread, then takes the engine down), one `exit begins: ` line comes first. With `exit record: on, its start too` in
the log and a fault's exit code (3221225477), `exit begins: ` and no `exit: ` line is a game that died while it closed, and
neither line most likely a crash while it ran (a quit before the engine's first tick or from another thread leaves none
either). A log that only says `exit record: on` can't tell.

`SWOFTY_F1M_EXIT_RECORD=0` (or `off`) leaves the hooks out.

## Render data check

A log only check for a crash at a race weekend's teardown, where one byte of an instanced static mesh's reference
controller was overwritten (`core/render_check.hpp`). While a race weekend is on, the game thread compares every
`InstancedStaticMeshComponent`'s controller with the table the game makes it with, at most 150 us a tick, a pass every
2 s and again at each weekend stage change. The first difference is one `render data check: MISMATCH` line in
`native.log`: the expected and the found table pointer and the bytes that differ, no other memory. The check ends for
that run. Epic 1.10.0 has no address row, so it is off there. `SWOFTY_F1M_RENDER_CHECK=0` (or `off`) leaves it out.

## What string.guard logs

Beside the length of a string it would not copy, `native.log` has the callers, as module file name and offset, for the
first four of a run. No memory is logged.

## Hooks and UE4SS

UE4SS follows the jump at a hooked `UGameEngine::Tick` and reads the bytes of the address it lands on as an
instruction. Every hook into the game goes through a relay on a 64 KiB boundary (`core/hook_slot.hpp`), so those bytes
are never a jump or a call whatever address the core loads at or wherever its code is linked.

## Handlers and a full stack

The crash context and the exit record are called for every exception, on threads that may have next to no stack left.
Each first looks at what is left and takes no stack to do it. The crash context writes a whole record from 6 KB up, a few
lines saying there was too little to examine the fault from 2 KB up, and nothing below that; the exit record notes an
exception from 4 KB up. A fault raised inside either on the same thread is passed on at once. This takes the two handlers
off the end of the stack; it does not give a thread more of it.

## Stack reserve

Windows grows a stack through the few guard pages it keeps below the part in use. Another thread that reads one uses it
up, and a stack with none left ends the game as it grows: exit code 3221225477, no report, nothing any handler sees. On
the engine's first tick `swofty_std.dll` keeps 64 KB of the game thread's stack in reserve (`SetThreadStackGuarantee`),
which leaves it 17 such pages instead of 3. This is off until a real game has run with it: `SWOFTY_F1M_STACK_RESERVE=1`
(or `on`) turns it on for one start, `STACK_RESERVE_ON` in `core/crash.hpp` for everyone. `native.log` says which it is.

With or without it, the crash context has one `guard page: ` line for each instruction that used such a page up: three at
most for the game thread's stack, and one for a guard page anywhere else (`GUARD_PAGE_LINES_ON`).

With the reserve, for a stack that is really full (3221225725) the crash context says what filled it: the calls that
repeat, how much was in use and how the thread got there. Other threads keep what the game gave them.

A car look that fills the stack then pauses the car looks after two such ends in a row, not one: the fault does not mark
the look itself, since a full stack says nothing about the look.

## Crash context

When the game takes a hard fault (access violation, in-page error, illegal or privileged instruction, divide by zero,
array bounds), `swofty_std.dll` writes a record to `%LOCALAPPDATA%\F1Manager24\Saved\Swofty\crash-context.log` (the
previous run's is `crash-context.1.log`; Send Logs collects both): the exception and the address it touched, the
faulting place and a scan of the stack's return addresses as `module+offset`, the registers, the build, what arm.json
armed and its hash, the track slots, and the core's counters (engine ticks, bridge requests, the last game day). The
filter is first in line and always lets the search go on, so the game's own crash report is unchanged; it allocates
nothing and takes no lock. Faults inside the core's own guarded reads and writes are counted, not recorded. A record
means the fault happened, not that the game died of it (something may have handled it); at most four are written a run.
