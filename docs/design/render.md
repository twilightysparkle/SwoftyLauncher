# Render service

If you're changing how add-on videos are rendered, this is how the launcher side works. An add-on asks the core for
a video made from a web page it ships. The core writes a job file. The launcher renders the page frame by frame in a
webview no one sees, only while the player isn't driving, and writes a `.swseq` pack the core plays. The service is
`packages/render`; the webview process is `packages/render-host`, a crate of its own so that the `swofty` CLI never
links WebView2, GTK or WebKitGTK (CI checks the CLI's `NEEDED` libraries on Linux).

## Where it runs

Only `swofty run` starts the service (`apps/cli/src/commands/run/render.rs`); the launcher app never does, though its
Play and the test runs both go through `swofty run`. It starts once the game's session has begun and stops when the
game exits. A Steam launch through the wrapper alone has no service. One service renders per data folder: it holds
`<data>/render/service.lock`, and a second `swofty run` on the same folder starts none.

The webview runs in a process of its own, which the service starts and kills:

| | Program | Confinement |
|---|---|---|
| Windows | `swofty-launcher.exe render-host --data <dir>` | job object: 3 GiB for all its processes, killed when the job closes; below normal priority |
| Linux | `swofty-ads render --data <dir>` | own process group, killed as a group; SIGKILL when the starting thread ends; nice 19 |

The process waits for a `start` line on stdin before it does anything. On Windows the service puts it in the job
object first. It ends itself when the 2 s heartbeat on stdin stops for 6 s, when stdin closes, or when the service's
process is gone. After a kill on Windows the service waits up to 2 s for the job to empty, so the next process never
meets the last one's WebView2 processes in `<data>/render/webview`. Memory and the process count are read every
250 ms while a render runs; on Linux nothing is left to read once the group is killed.

The host program is `SWOFTY_RENDER_HOST` (the launcher sets it to itself, or to the `swofty-ads` beside it, for the
CLI it starts), else the one beside the running program, else the one in `<data>/bin/`. `SWOFTY_NO_RENDER=1`, or no
host program, makes every job `unavailable` for the session. So do no WebView2 runtime, GTK failing to start, a
webview that can't be made, three render processes in a row that end without sending anything (the reason quotes the
end of `host-stderr.log`), and a gate with no GPU memory number for 30 s.

## Files

The contract is `<data>/render/jobs/<addon>/<job>.json` in, `<job>.state` and `<data>/cache/render/<addon>/<job>.swseq`
out, `<data>/render/gate` from the core. `<data>/render/host.log` has a line per job event: start, stop and why,
frames, ms per frame, peak memory, processes at most and after the kill. Control characters in a line become spaces,
so a page's error text can't forge one. `host-stderr.log` beside it is the last render process's stderr.

The service never writes through a link (`file.rs`): `.state.part`, `.swseq.part` and `host-stderr.log` are made new
after whatever was there is removed, and nothing is opened through a link at its last part.

## Job checks

Every job is checked before anything else happens to it (`job.rs`):

- the file is at most 64 KiB and has exactly the fields of version 1;
- its id is 32 lowercase letters or digits and matches its file name;
- its add-on matches its folder and is installed and enabled in the running profile;
- its page path is at most 240 bytes of `[A-Za-z0-9._/-]`, as the core writes it, relative, with no `..`, `.` or
  empty part;
- the page, symlinks resolved, is a file inside the add-on's folder, symlinks resolved.

A job that fails a check is `failed` with the reason and never renders.

## What the page can reach

The page is served from the `swofty-render` scheme, the add-on's folder as the root (`route.rs`). A GET reaches a
file only if, symlinks resolved, it is inside that folder, and `/__swofty/render.js` and `/__swofty/job`. Nothing
else is served. POSTs reach only `/__swofty/prepared`, `frame`, `error` and `done`, which must come in that order;
anything out of order fails the job. Every answer carries the CSP
`default-src 'self'; img-src 'self' data: blob:; script-src 'self'; connect-src 'self'`.

The webview may navigate only within the page's origin. New windows, downloads and permission requests are refused,
and alert, confirm and prompt boxes are dismissed unshown. It runs incognito, so nothing is kept between jobs. The network is behind a proxy at a dead address, loopback
included; the scheme itself isn't proxied. WebRTC, media and sound are off, and so are devtools.

On Linux WebKitGTK gives the scheme no request bodies (that needs webkit2gtk 2.40), so `render.js` sends the same
messages over the webview's IPC, frames as base64, and waits for each answer. The router checks them the same way.

## The queue

`supervisor.rs` holds the jobs. One renders at a time, oldest first. Each 50 ms it checks the gate's rules; when
one fails, it kills the render process at once and the job goes back to `queued`. The next process starts from the
first frame not yet in the pack. A job that can't run for 10 minutes fails. Three crashes with no frame between them
fail it, and so does a process that sends nothing for 60 s three times. A frame that fails the core's checks fails
the job and deletes its unfinished pack, and so does a pack that can't be finished. Deleting the job file cancels it.

A render may run only while the gate is under 500 ms old, the view is known, the session isn't online, and the
game has been in a menu, cutscene or replay (bit 1) for at least 5 s (`gate.rs`). Paused (bit 2) is not enough:
online the car keeps driving under the pause menu, and the core can't tell a public lobby from offline play. The
gate's freshness is the only sign the game is alive; its pid is a Windows pid under Proton, so it is never checked.
To start, it also needs 2.5 GiB of free GPU memory and 6 GiB of RAM; to go on, 1 GiB and 3 GiB. These are in GiB,
which is stricter than the contract's GB.

## Cache

At most 3 packs. The oldest by mtime goes first, never one whose job file exists and was requested in the last
30 minutes. At start, packs older than 7 days go, and so do unfinished packs and state files whose job is gone.
A done job whose pack is deleted becomes `failed`, so the add-on can ask again.

## Tests

`cargo nextest run -p swofty-render` covers the pack writer against `pack.py`'s bytes, gate parsing and rules, job
checks, path confinement (symlinks, and junctions on Windows), the queue with a fake process, process groups and job
objects. `apps/ads-helper/tests` runs the Linux process without a display. `packages/render-host/tests/render_host.rs` renders
a test page to a pack in WebView2 on Windows; the page also checks that the network, loopback and files outside its
folder can't be reached, and the run's log line shows more than one process in the job and none after the kill.
