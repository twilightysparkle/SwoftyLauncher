---
title: Radio lines
description: Post a line of team radio for any driver, with text and an optional clip of your own, and show every addon's lines with the radio.line events from swofty/systems/radio.hpp.
---

# Radio lines

F1 25 only has radio for the player's own car. The radio library lets an addon put a line on the radio for any driver, such as a crashed driver's "I'm OK" or a rival's engineer calling a stop, and lets a receiver such as a broadcast overlay show it. The poster gives the speaker, the text and, if it wants sound, a clip from its own folder. The core queues the lines one at a time, plays the clip, and fires three events a receiver follows: the line posted, started and ended. The [voice line](./speech) events stay the game's own lines.

```cpp [native/src/incident_radio.cpp]
#include <swofty/events.hpp>
#include <swofty/mixin.hpp>
#include <swofty/systems/race_control.hpp>
#include <swofty/systems/radio.hpp>

namespace rc = swofty::race_control;
namespace rd = swofty::radio;
namespace ev = swofty::events;

SWOFTY_ON_LOAD
{
    if (!rd::available()) {
        swofty::log("[incident-radio] this core has no radio module");
        return;
    }
    ev::on<rc::events::CarStatus>().after([](const rc::events::CarStatus &e, const ev::Context &) {
        if (e.status != rc::Status::retired)
            return;
        rd::Message m;
        m.text = "Engine's gone, I'm stopping the car.";
        m.vehicle = uint8_t(e.car);
        m.role = rd::Role::driver;
        m.category = rd::Category::incident;
        m.audio = "radio/engine_gone.wav";
        rd::Posted p = rd::post(m);
        if (!p.ok())
            swofty::log("[incident-radio] vehicle %u: %s", e.car, rd::name(p.result));
    });
}

SWOFTY_ADDON()
```

```cpp [native/src/radio_log.cpp]
#include <swofty/events.hpp>
#include <swofty/mixin.hpp>
#include <swofty/systems/radio.hpp>

namespace rd = swofty::radio;
namespace ev = swofty::events;

SWOFTY_ON_LOAD
{
    if (!rd::live()) {
        swofty::log("[radio-log] this core does not fire radio line events");
        return;
    }
    ev::on<rd::events::Started>().after([](const rd::events::Started &l, const ev::Context &) {
        auto car = rd::vehicle(l);
        swofty::log("[radio-log] %s of vehicle %d (%s): \"%.*s\", %u ms", rd::name(l.role), car ? int(*car) : -1,
                    rd::name(l.category), int(rd::text(l).size()), rd::text(l).data(), l.duration_ms);
    });
    ev::on<rd::events::Ended>().after([](const rd::events::Ended &l, const ev::Context &) {
        swofty::log("[radio-log] line %08x %s after %u ms", l.id, rd::name(l.reason), l.played_ms);
    });
}

SWOFTY_ADDON()
```

```text [swofty/loader.log]
[radio] first line posted by author.incident-radio
[radio] line 80000001 posted by author.incident-radio: driver of vehicle 7, incident, 2400 ms, clip yes, "Engine's gone, I'm stopping the car."
[radio] line 80000001 started (clip playing)
[radio-log] driver of vehicle 7 (incident): "Engine's gone, I'm stopping the car.", 2400 ms
[radio] line 80000001 ended after 2412 ms: finished
[radio-log] line 80000001 finished after 2412 ms
```

- **Header:** `swofty/systems/radio.hpp`, namespace `swofty::radio`; host test fake `swofty/fake_radio.hpp`
- **Core table:** the `SwoftyCoreRadio` export, `SwoftyRadio` in `swofty_api.h`, table version 1 (`SWOFTY_RADIO_VERSION`); `SWOFTY_API_VERSION` stays 9
- **Events:** `radio.line`, `radio.line.start` and `radio.line.end`, notify, through the hooks table (API 9)
- **Feature:** `events` (stable)
- **Thread:** `post`, `cancel` and `pending` from any thread; the three events on the flow thread
- **Changes nothing in the game:** it hooks no game function; it plays your clip beside the game's audio

## Is it there

```cpp
bool rd::available(); // this core exports SwoftyCoreRadio: a poster checks it
bool rd::live();      // the core fires the three events: a receiver checks it
```

A core before this module has no `SwoftyCoreRadio` export and refuses the three event names, so an addon built against the new headers loads on it: `available()` and `live()` are false, `post` answers `Result::off` and nothing fires. A receiver subscribes only when `live()` is true. `live()` is false too with `SWOFTY_RADIO=0` in the game's environment, which turns the module off.

## Posting a line

```cpp
namespace swofty::radio {

enum class Role : uint8_t { engineer, driver };
enum class Category : uint8_t { other, strategy, incident };

struct Message {
    std::string text;                  // UTF-8, 1 to 240 bytes, no control characters
    uint8_t vehicle = NO_CAR;          // the speaker's vehicle id, 0 to 21
    std::string driver;                // or a driver reference ("game/hamilton"), at most 63 bytes
    Role role = Role::engineer;        // whose voice: the driver's or his race engineer's
    Category category = Category::other;
    uint32_t duration_ms = 0;          // 0: the clip's length, else from the text
    std::string audio;                 // a .wav of your own folder, "" for no sound
};

struct Posted { Result result; uint32_t id; bool ok() const; };

Posted post(const Message &m);         // queues the line; never plays from this call
Result cancel(uint32_t id);            // a queued line never starts, the playing one stops
uint32_t pending();                    // this addon's lines queued or playing

}
```

`post` returns the line's id, which the three events carry as `id`. A radio id has bit 31 set (`ID_BIT`), so it never equals the id of a game voice line. Name the speaker with `vehicle`, `driver` or both; one is required. A receiver takes `vehicle` when it is set and otherwise looks the driver reference up in the live state, so a line for `"game/hamilton"` finds his car when he is in the session.

### The result

| Result | Means |
|---|---|
| `ok` | queued, and `id` is set |
| `off` | no radio module on this core, the `events` feature is off, or `SWOFTY_RADIO=0` |
| `no_addon` | the calling DLL is in no addon's manifest, so it has no folder and no name for the log |
| `bad_text` | the text is empty, not valid UTF-8, or holds a control character (a newline or a tab too) |
| `too_long` | the text is over 240 bytes; it is refused, never cut |
| `bad_audio` | the path is not a relative `.wav` inside your folder, or the file is missing, or it is not PCM |
| `bad_speaker` | no vehicle and no driver, a vehicle past 21, an unknown role or category, or an invalid or 64 byte driver reference |
| `rate_limited` | the addon made 8 calls in the last 10 s |
| `full` | 16 lines wait and none is of a lower category than this one |
| `unknown` | `cancel` only: no such line of yours, because it ended, or it is another addon's |

Strings are validated as UTF-8 (overlong forms, surrogates and values past U+10FFFF are invalid) and are copied. A refusal queues nothing, fires nothing and is written once to `swofty/loader.log`:

```text
[radio] post refused for author.incident-radio: the text is over the byte cap
[radio] post refused for author.incident-radio: the clip is not a PCM .wav inside the addon's folder (radio/gone.wav is not in swofty/addons/author.incident-radio/)
```

### Limits

- **Text:** at most `TEXT_BYTES` (240) bytes, 1 minimum.
- **Rate:** at most `SWOFTY_RADIO_RATE_LINES` (8) calls to `post` per addon in any `SWOFTY_RADIO_RATE_WINDOW_MS` (10 s). Every call counts, refused ones too, so a loop that posts a bad line is cut off as well.
- **Queue:** `SWOFTY_RADIO_QUEUE_LINES` (16) lines wait for the channel. A line posted to a full queue takes the place of the lowest, newest waiting line when its category is higher, and is refused with `full` otherwise.
- **Waiting:** a line that has waited `SWOFTY_RADIO_WAIT_MS` (30 s) without starting ends as `expired`.
- **Length:** a line plays for `duration_ms` when you give one, clamped to 800 ms to 30 s, else for its clip, else for `1200 ms + 60 ms per character` of its text up to 15 s. A clip longer than the line is stopped when the line ends.

## The channel

There is one channel, so lines play one at a time, whoever posted them. The rule:

1. A line waits until nothing plays and the gap of 0.4 s after the last line, an addon's or the game's, is over.
2. The next line is the waiting one of the highest category: `incident`, then `strategy`, then `other`; among equals the one posted first.
3. A playing line is never cut for another addon's line, whatever its category. `cancel` and the line's own length end it.
4. **The game's own radio wins.** While the player's engineer or driver reply is on the air (the [voice line](./speech) events, category 2 from `engineer` or `drivers`), no addon line starts, and an addon line that is playing when the game's line starts ends as `preempted` and is not played again. The core cannot hold the game's own lines back, so one the game posts during an addon line starts on top of it for the moment before the core stops the clip, at the next frame. On a build without the speech events the core never sees the game's radio, and only addon lines use the channel.
5. A session change ends every line as `lost`.

Lines of the same moment keep their order: three lines posted in one frame announce in the order posted, then the best starts.

## The events

```cpp
namespace swofty::radio {

enum class End : uint8_t { finished, cancelled, preempted, expired, lost, dropped };

namespace events {
struct Line {                       // notify, the flow thread
    static constexpr const char *point = "radio.line";
    static constexpr uint32_t version = 1;
    uint32_t size, payload_version;
    uint32_t id;                    // the id post returned, bit 31 set
    uint32_t duration_ms;           // the length the core planned, in all three events
    uint32_t played_ms;             // ms since radio.line.start, 0 before it
    uint8_t vehicle;                // the speaker's vehicle id, NO_CAR when the poster named the driver only
    Role role;
    Category category;
    uint8_t has_audio;              // 1 when the line has a clip
    End reason;                     // radio.line.end only
    uint8_t reserved[3];
    char addon[64];                 // the posting addon's id
    char driver[64];                // the driver reference, "" when none
    char text[256];                 // the text, UTF-8
};                                  // 412 bytes

struct Started : Line { static constexpr const char *point = "radio.line.start"; };
struct Ended : Line { static constexpr const char *point = "radio.line.end"; };
}

std::string_view text(const events::Line &l);
std::string_view driver(const events::Line &l);
std::string_view addon(const events::Line &l);
std::optional<uint32_t> vehicle(const events::Line &l); // vehicle, else the driver reference's car from the live state
bool incident(const events::Line &l);
const char *name(End e);            // "finished", "cancelled", "preempted", "expired", "lost", "dropped"

}
```

Subscribe with `swofty::events::on<E>().after(...)` from `SWOFTY_ON_LOAD`, as for every notify event (see [Events](./events)).

- **`radio.line`** fires on the first flow frame after the core takes the line, once per line, even when it never plays. The line is queued; it has not started.
- **`radio.line.start`** fires when the line begins: the clip starts, or at once for a line with no clip. A line that is cancelled, preempted before it began, dropped, expired or lost while waiting has none.
- **`radio.line.end`** fires once per line. `reason` is `finished` when its time is up, `cancelled` after `cancel`, `preempted` when the game's own radio cut it, `expired` after 30 s of waiting, `dropped` when a higher line took its queue place, and `lost` when the session changed. `played_ms` is how long it was on the air, 0 for a line that never started.

The order for one line is always `radio.line`, then `radio.line.start` when it starts, then `radio.line.end`. A receiver matches the three by `id`, and shows one line at a time: a `start` is never fired while another line is open.

## Audio

`audio` is a path to a PCM `.wav` inside your own folder, `swofty/addons/<your id>/`, relative, with no `..`, drive or leading slash, at most 120 bytes. The core checks at `post` that the file exists and reads its length from the RIFF header, so a bad clip fails the call (`bad_audio`) rather than playing nothing later. The clip starts with `radio.line.start` and is stopped when the line ends for any reason but `finished`.

No std or core call played an addon's own audio before this one (the game's sound is changed with [engine sounds](/std/systems/sounds) and the speech events only observe). The core plays a clip with winmm's `PlaySound`, which mixes beside the game's own audio. It supports PCM `.wav` only and one clip at a time, which the channel already guarantees; convert an `.ogg` or an `.mp3` to PCM `.wav` first (mono 22 or 44 kHz keeps a clip small).

## Test it on the host

`swofty/fake_radio.hpp` installs a fake core whose hooks table runs your handlers and whose radio table records what you post.

```cpp
#include <swofty/fake_radio.hpp>
#include <cassert>

int main()
{
    swofty::fake::Radio fake;
    fake.install();

    std::string shown;
    swofty::events::on<swofty::radio::events::Started>().after([&](const swofty::radio::events::Started &l, const swofty::events::Context &) {
        shown = std::string(swofty::radio::text(l));
    });

    uint32_t id = fake.line(3, swofty::radio::Role::driver, "Contact, front wing!", swofty::radio::Category::incident);
    fake.start(id);            // radio.line.start
    assert(shown == "Contact, front wing!");
    fake.end(id);              // radio.line.end, reason finished

    swofty::radio::Message m;  // the poster side
    m.text = "Box, box.";
    m.vehicle = 1;
    assert(swofty::radio::post(m).ok() && fake.posted().size() == 1);
}
```

- `line(vehicle, role, text, category = other, duration_ms = 3000, driver = "", audio = false)` fires `radio.line` and returns the id; `start(id)` and `end(id, reason = finished, played_ms = duration)` fire the other two.
- `posted()` and `cancelled()` list what the addon posted and cancelled; `set_result(r)` makes `post` refuse with `r`.
- `set_live(false)` makes `live()` false; `set_table_present(false)` removes the table, as on an older core.
