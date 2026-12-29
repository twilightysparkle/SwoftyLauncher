---
title: Rendered videos
description: Ask the launcher to render a video from a web page your addon ships, then play it with the overlay's sequence calls, with swofty/render.hpp.
---

# Rendered videos

Your addon ships a web page that draws frames. It asks the launcher to render a video from it. The launcher renders it in a hidden web view while the player is not driving, and writes a `.swseq` pack. Your addon plays the pack with the overlay's [video calls](./overlay#videos-v8).

`swofty/render.hpp`, namespace `swofty::render`. The core export `SwoftyCoreRender` (table version 1), feature-detected: on an older core `available()` is `false` and the addon still loads.

## The page

The page lives in your addon's folder. The launcher serves that folder and nothing else: no network, and no navigation to another URL. The content security policy is `default-src 'self'; img-src 'self' data: blob:; script-src 'self'; connect-src 'self'`, so scripts are files, not inline.

The page loads the launcher's host script, then registers two functions:

```html [web/intro/index.html]
<!doctype html>
<canvas id="c" width="1920" height="1080"></canvas>
<script src="/__swofty/render.js"></script>
<script src="intro.js"></script>
```

```js [web/intro/intro.js]
const canvas = document.getElementById("c");
const ctx = canvas.getContext("2d");
let title = "";

swoftyRender.register({
  // input: the JSON the addon passed to request(). Returns the frame count, 1 to 1500.
  async prepare(input) {
    title = input.title;
    return { frames: 250 };
  },
  // Draws frame i (time i / 50 s) and returns it as a baseline JPEG Blob.
  async frame(i) {
    ctx.fillStyle = "#000";
    ctx.fillRect(0, 0, 1920, 1080);
    ctx.fillStyle = "#fff";
    ctx.font = "96px sans-serif";
    ctx.fillText(title, 120 + i * 4, 540);
    return await new Promise((done) => canvas.toBlob(done, "image/jpeg", 0.9));
  },
});
```

| Rule | Value |
|---|---|
| Size | 1920x1080 |
| Rate | 50 fps; frame `i` is at `i / 50` s |
| Frames | 1 to 1500 (30 s) |
| Each frame | a baseline JPEG, 8-bit, 3 components, at most 2 MiB |

A frame must depend only on `i` and the input. The launcher may stop the page and start it again later from the first frame it does not have. The first bad frame fails the job.

## Calls

| Call | Does |
|---|---|
| `available()` | `true` when the core has the table, the overlay feature is on, sequences are on and the game has the launcher's data folder |
| `request(page, input_json)` | asks for a video of `page` (relative to your addon's folder) with `input_json`. Returns the job id, or `""` when refused |
| `state(job, out)` | fills a `Job`: `state`, `frame` of `frames` written, `pack` when done, `error` when failed or unavailable. `false` for an unknown job |
| `cancel(job)` | deletes the job file and the launcher's state for it, which stops the job |

`request` writes the job file on its first call each launch and again every 10 minutes while the job waits or is done; other calls answer from memory. `state` answers from what the core last read: it reads a waiting job's state twice a second on a thread of its own. A job `state` has not seen this launch is read once on your thread. Call them where `load_image` would go, not in a paint callback, and about once a second.

`page` uses letters, digits, `.`, `_` and `-`, with `/` between folders. No `..`, no leading `/`, no backslash. `input_json` must be strict JSON in UTF-8, nested at most 64 deep, with numbers that fit a double and `\u` surrogates in pairs, and the job file at most 64 KiB.

The same page and input give the same job id. A finished video is kept, so asking again costs nothing. Keep calling `request` for as long as you want the video: a job renders only while a game that asked for it runs, and the job file it writes again every 10 minutes keeps the launcher from evicting the pack. One addon can have at most 8 of this launch's jobs queued or rendering; `request` refuses a ninth.

A `failed` or `unavailable` job stays that way for the launch: `request` does not write its job file again, so the launcher never tries it again behind your back. To try again, `cancel` it and `request` it again. The first `request` of the next launch also tries again. A `done` job whose pack the launcher evicted turns `failed` with `the finished pack is gone` within about 5 s.

| `State` | Means |
|---|---|
| `queued` | waiting. Also what you see when no launcher reads the job: an older launcher, a game you started yourself (from Steam, say), or none running |
| `rendering` | `frame` of `frames` written; `frames` is 0 until `prepare` answers |
| `done` | `pack` is the absolute path to pass to `open_sequence` |
| `failed` | `error` says why |
| `unavailable` | this PC can not render: no render program, one that will not start, no web view runtime, a web view that will not start, the render program stopping 3 times in a row before it sends anything, no GPU numbers for 30 s, or `SWOFTY_NO_RENDER=1` |

`pack` is the game's own path to `<data>/cache/render/<addon>/<job>.swseq`, built by the core from its data folder (a `Z:\` path under Proton). The core reports `done` only when that file is there. It never passes on the path the launcher wrote in the state file, which can be a Linux path when the launcher runs natively on Linux; that path only goes to the log.

```cpp [native/src/intro.cpp]
#include <swofty/mixin.hpp>
#include <swofty/overlay.hpp>
#include <swofty/render.hpp>

namespace ov = swofty::overlay;
namespace rd = swofty::render;

static bool opened = false;
static int retries = 0;
static ULONGLONG next_poll = 0;

// From a tick, never from paint. Once a second is plenty.
static void poll_intro()
{
    ULONGLONG now = GetTickCount64();
    if (now < next_poll || !rd::available())
        return;
    next_poll = now + 1000;
    // Each poll, for as long as you want the video: it answers from memory and keeps the pack in the cache.
    std::string job = rd::request("web/intro/index.html", R"({"title": "Round 1"})");
    rd::Job j;
    if (opened || job.empty() || !rd::state(job, j))
        return;
    if (j.state == rd::State::failed && retries < 3) {
        // It waited more than 10 minutes, or its pack was evicted, and it will not be tried again by itself. Cancel
        // it; the request a few seconds later, once the launcher has seen it go, starts it afresh.
        retries++;
        rd::cancel(job);
        next_poll = now + 5000;
        return;
    }
    if (j.state == rd::State::done && ov::open_sequence("intro", j.pack) == ov::Result::ok &&
        ov::play_sequence("intro") == ov::Result::ok)
        opened = true;
}
```

## When it renders

Never while the player drives. The launcher renders only while all of these hold, checked every 50 ms:

- the game shows a menu, a cutscene or a replay, and has for 5 s. A session's pause menu does not render: online the car keeps going under it;
- the session is not online or a room, when the core knows it;
- the GPU has 2.5 GiB free to start and 1 GiB to go on;
- the PC has 6 GiB of free memory to start and 3 GiB to go on.

When one stops holding, the launcher stops the page at once and goes on later from the next frame. One job renders at a time, oldest first. No game running, no rendering. A job that can not run for 10 minutes fails with `waited too long`, and is not tried again by itself: cancel it and request it again, as the example above does.

The core tells the launcher what the game shows through `<data>/render/gate`, four times a second, only while a job this game asked for is queued or rendering. A game with no render jobs writes nothing. When no read has found a state file in the 30 s after a request, no launcher is reading the jobs, and the core writes the record every 5 s until one shows up. Once a state file has shown up for a request, a read that fails later does not slow it down.

The GPU numbers come from the adapter of the game's own swap chain, read in the overlay's present hook, so the core opens no GPU objects of its own. Without that hook running there are none: while RivaTuner Statistics Server runs without `SWOFTY_OVERLAY_RIVAL=1`, before the overlay has drawn a frame, and after the GPU is lost. Then the numbers are 0, nothing renders, and after 30 s the launcher marks the jobs `unavailable`. `SWOFTY_OVERLAY_KILL=all` switches sequences off too, so `request` refuses.

## Not yet seen in game

These parts are built and unit tested but have not run in a game yet:

- the gate's flags against real views: menus, cutscenes, replays, photo mode, a session's pause menu, online and room sessions;
- the GPU numbers, on Windows and under Proton;
- the hold starting again after the core missed the view for more than 500 ms;
- the record slowing to every 5 s with no launcher, and speeding up when one answers;
- the check every 5 s that a done job's pack is still there;
- the cap of 8 waiting jobs per addon;
- a whole render from `request` to a pack that `open_sequence` plays.

## Files

| File | What |
|---|---|
| `<data>/render/jobs/<addon>/<job>.json` | the request, written by the core |
| `<data>/render/jobs/<addon>/<job>.state` | the job's state, written by the launcher |
| `<data>/cache/render/<addon>/<job>.swseq` | the pack |
| `<data>/render/host.log` | one line per job event from the launcher |

`<data>` is the launcher's data folder, `%LOCALAPPDATA%\Swofty` unless you moved it.

## Cache

The launcher keeps at most 3 packs for all addons. The oldest goes first, never one asked for in the last 30 minutes. Packs made more than 7 days ago go each time Play starts the game, even ones still asked for; those render again. A `request` writes the job file again every 10 minutes, which counts as asking. A gone pack makes its job `failed` with `the finished pack is gone`: cancel it and request it again.

## Switches

- `SWOFTY_NO_RENDER=1` in the launcher's environment: no rendering; every job is `unavailable`.
- `SWOFTY_OVERLAY_KILL=sequences` for the game, or `"overlay_kill": ["sequences"]` in `swofty/assets.json`: `request` refuses, and the overlay plays no videos.

## Log

The core writes `[render]` lines to `swofty/loader.log`, one per state change, never per frame:

```text [swofty/loader.log]
[render] api: author.my-addon request 6c1f0e2a9b8d4e7f1a2b3c4d5e6f7a8b (web/intro/index.html, 20 byte(s) of input) -> queued
[render] gate: writing C:\Users\me\AppData\Local\Swofty\render\gate while 1 job(s) of this game wait
[render] gate: the game's GPU is 10de:2684
[render] author.my-addon job 6c1f0e2a9b8d4e7f1a2b3c4d5e6f7a8b: rendering
[render] author.my-addon job 6c1f0e2a9b8d4e7f1a2b3c4d5e6f7a8b: done (250 frames), pack C:\Users\me\AppData\Local\Swofty\cache\render\author.my-addon\6c1f0e2a9b8d4e7f1a2b3c4d5e6f7a8b.swseq (the launcher wrote C:\Users\me\AppData\Local\Swofty\cache\render\author.my-addon\6c1f0e2a9b8d4e7f1a2b3c4d5e6f7a8b.swseq)
[render] gate: stopped; no job of this game waits
```

A refused call says why, once per reason:

```text
[render] api: author.my-addon request -> invalid: the page path has an empty, '.' or '..' folder
[render] api: author.my-addon request -> unavailable: sequences are switched off (SWOFTY_OVERLAY_KILL)
[render] api: author.my-addon request -> unavailable: 8 jobs of this addon already wait; ask for more once one is done
```

With no launcher reading the jobs, the gate slows down, and says so once:

```text
[render] gate: no launcher has answered for 30 s; the record goes out every 5 s until one does
```

The launcher writes its own lines to `<data>/render/host.log`: each start, frame count, stop reason, time per frame and peak memory.
