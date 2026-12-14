---
title: movie
description: A movie record replaces one of F1 Manager 2024's videos, the title sequence at startup or a new career's video, with an MP4 for Windows and a WebM for Linux. Swofty Std's own startup intro is one.
---

# movie

A `movie` record replaces one of the game's videos with a video in the addon: an MP4 for Windows and a WebM for Linux. Its key names the video. At **Play**, the launcher puts the file at the stock video's path in the pak it builds. The game's own file stays as it is.

```json [registry/movies.json]
{
  "records": [
    { "registry": "movie", "key": "startup", "data": { "file": "movies/intro.mp4", "webm": "movies/intro.webm" } },
    {
      "registry": "movie",
      "key": "new_career",
      "data": {
        "file": "movies/team.mp4",
        "webm": "movies/team.webm",
        "when": { "option": "team_video", "is": true }
      }
    }
  ]
}
```

- **`file`**: the MP4 the game plays on Windows, from the addon's folder.
- **`webm`**: the WebM the game plays on Linux, under Proton. Proton shows a colour-bars test pattern in place of an H.264 video. A record without a `webm` is left out on Linux.
- **`when`**: the record applies while one of the addon's own options matches. The launcher reads it when it builds: a change applies at the next **Play**. See [Conditions](/f1-manager-2024/std/#conditions).
- One movie per key. Two records on one key are a [conflict](/f1-manager-2024/std/conflicts): the player's pick, else the higher `priority`, else the later addon in load order.
- `movie` records apply at **Play** only. They aren't in `registry.json`.

## Movies

```text
startup         when the game starts, before the main menu    Movies/Title/F1_Final_Comp_RENDER_25FPS_1.mp4
new_career      when a new career starts                      Movies/NewCareer/INGAME_CAREER_VIDEO.mp4
create_a_team   when a new Create a Team career starts        Movies/NewCareer/INGAME_CAT_VIDEO.mp4
```

The paths are below `F1Manager24/Content/`. The stock `startup` video is the 45 s title sequence with the driver cards.

## The video

- `file`: H.264, High or Main profile, 8-bit 4:2:0, 1920x1080.
- `webm`: VP9 or VP8, 8-bit 4:2:0, 1920x1080.

The game shows the picture and moves on when the video ends. It doesn't play the video's own sound: the game's front-end music plays under the `startup` movie. ffmpeg makes both from any video:

```sh
ffmpeg -i in.mov -c:v libx264 -profile:v high -crf 16 -pix_fmt yuv420p -c:a aac -b:a 160k -movflags +faststart intro.mp4
ffmpeg -i in.mov -c:v libvpx-vp9 -pix_fmt yuv420p -crf 4 -b:v 0 -row-mt 1 -c:a libopus -b:a 160k -ar 48000 -ac 2 intro.webm
```

## The Swofty startup intro

Swofty Std plays a 6 second Swofty logo intro as the `startup` movie every time the game starts. It has no setting, like F1 25's. An addon's `startup` record takes its place, without a conflict. **Play** places Swofty Std's pak for the intro with every addon off too.

The video and its generator are vmknolle's work. The generator writes the F1 Manager 2024 files with `--format f1m f1m-webm`:

```sh
python addons/swoftymod/startup_intro/tools/make_intro.py --logo logo.png --format f1m f1m-webm --out out
```

It writes `out/startup.mp4` and `out/startup.webm`, about 5 MB each, and needs Python 3, numpy, Pillow and ffmpeg. `--format mp4 f1m f1m-webm` renders F1 25's too, in one pass. To make an F1 25 intro, see [Make a startup video](/make/startup-video).

## At Play

The build log names each movie:

```text
movie startup: the Swofty startup intro
```

```text
movie startup: yourname.my-intro/startup
movie new_career: yourname.my-intro/new_career is off by its when
```

A record that can't be used is left out with a warning:

```text
yourname.my-intro: registry/movies.json: movie title is left out: the movies are startup, new_career, create_a_team
yourname.my-intro: registry/movies.json: movie startup is left out: movies/intro.mp4 is not an MP4 file
yourname.my-intro: registry/movies.json: movie startup is left out: it has no webm, and under Proton an H.264 MP4 plays as a colour-bars test pattern
```

<!-- TODO(docs): from the intro lane's movie schema (games/f1_manager_24/std/schemas/movie.json) and movies.rs (1cd0edcac; webm 0fb4a76c7, on by default everywhere 705d853bf, no sound a93c464d5, make_intro f1m-webm 2d74a729d), the no-addon placing (5a404e24b), make_intro.py --format f1m (8abd0afb8) and notes/intro.md. Proven on Linux in the intro lane's run 20261212-142818-intro (Proton Experimental: the WebM intro plays in full, the main menu follows, the Opus track is not played, the front-end music is) and 142826 (intro off: the stock title plays); not run on Windows. The setting was taken out on the library lane (2026-12-13, swofty: the intro always plays, like F1 25's); an old `startup_intro` in addon-data/swofty.core/options.json is ignored. The build lines are from the code: replace them with a box build's. -->
