#pragma once
#include <array>
#include <atomic>
#include <cstdint>
#include <deque>
#include <map>
#include <set>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "platform.hpp"
#include "status.hpp"

// The race sim's recording and the puppet that writes a host's seconds into it.
//
// URaceSimManager simulates one whole second ahead on a task (StepSecond), and its Tick appends the finished second to
// arrays inside the sim object on the game thread. CarActor_UpdateCarData, the UI and the cameras read those arrays at
// the playback clock, never the sim's cars. So a game whose StepSecond is skipped shows whatever seconds are written
// there. Offsets from the exe's own readers and writers; the rows race.puppet.* pin each one for a build.
namespace f1m::recording {

// Seconds are numbered by PUBLISHED: once second n is in, pose frames [(n-1)*30, n*30) and the rows of index n are
// there, both row counts are n + 1, and PUBLISHED == NEXT == n.
inline constexpr unsigned FPS = 30, SLOTS = 22, MAX_SECOND = 7327, MAX_TYRE_ROWS = 0xfa;

inline constexpr uintptr_t TASK = 0x140, TASK_PENDING = 0x10;
// Poses: {frame *, count}; a frame is SLOTS poses and its inline array's {num, max}.
inline constexpr uintptr_t POSES = 0xeb0, POSE_COUNT = 0xeb8, STAGED = 0xec8, FRAME_STRIDE = 0x320, POSE_STRIDE = 0x24,
                           POSE_POSITION = 0x10, POSE_RECORD = 0x1c, POSE_RPM = 0x1e, POSE_BITS = 0x20;
// The safety car's poses, one per frame (null when the session has none).
inline constexpr uintptr_t SAFETY_POSES = 0x976998;
// A row per car per second.
inline constexpr uintptr_t ROWS = 0x8c84, ROW_SECOND = 0x530, ROW_STRIDE = 0x3c, ROW_NUM = 0x950a84, ROW_MAX = 0x950a88;
// A TArray of records per car, appended to when something of the car changes; a pose names its record by index.
inline constexpr uintptr_t RECORDS = 0x950a90, RECORD_ARRAYS = 0x950bf0, RECORD_SIZE = 0x44, RECORD_LAP = 0x1c,
                           RECORD_TYRE = 0x1f, RECORD_PLACE = 0x20, RECORD_COMPOUND = 0x22, RECORD_TYRE_ROW = 0x3a;
inline constexpr uintptr_t TIMELINE = 0x976f68, TIMELINE_STRIDE = 0x14, TIMELINE_NUM = 0x99abe8, TIMELINE_MAX = 0x99abec;
// The weather of each second: rain, the air (+0x10) and track (+0x18) temperatures, the state the game draws, and water.
// The game's readers answer zeros for a second it has none of.
inline constexpr uintptr_t WEATHER = 0x99bdc0, WEATHER_STRIDE = 0x28, WEATHER_NUM = 0x9e36c0, WEATHER_MAX = 0x9e36c4,
                           WEATHER_STATE = 0x1d;
inline constexpr uintptr_t TYRE_ROWS = 0x972f9c, TYRE_ROW_SIZE = 0x34, TYRE_ROW_NUM = 0x976264;
// The cars in race order: their blocks, then their indexes and how many.
inline constexpr uintptr_t ORDER_CARS = 0x972e98, ORDER = 0x972f50, ORDER_NUM = 0x972f68;
inline constexpr uintptr_t NEXT = 0x99af1c, PUBLISHED = 0x99af20, CLOCK = 0x99af24, CLOCK_MAX = 0x99af28;
inline constexpr uintptr_t CAR_LAP_DISTANCE = 0x194, CAR_PLACE = 0x7e0, CAR_LAP = 0x7e4, CAR_RACE_TIME = 0x7e8, CAR_RUN = 0x8a8;
// The compound (WeekendTyreType) a car has on. The page of the tyre history takes it when a stint starts or ends, and the
// sim's step copies it into the upper bits of RECORD_PLACE (rva 0x227a2db, row race.puppet.tyres). No save
// takes it, unlike the car's set, which is left alone.
inline constexpr uintptr_t CAR_TYRE_TYPE = 0x978;
// How many cars still run (run state 0 or 1).
inline constexpr uintptr_t RUNNING = 0x760;
// The track object: its segment table's data and count, the main lap's segments, and the pit lane's ends. A row names
// its segment by index and the game's readers check it against nothing.
inline constexpr uintptr_t TRACK = 0x238, TRACK_SEGMENTS = 0x538, TRACK_SEGMENT_COUNT = 0x540, TRACK_LAP_SEGMENTS = 0x620,
                           TRACK_PIT_FROM = 0x638, TRACK_PIT_TO = 0x63c, SESSION_TRACK_ID = 0x5d5df;
inline constexpr uintptr_t ROW_SEGMENT = 0x1, ROW_SEGMENT_DISTANCE = 0x30;
// sim::SESSION_TYPE once the session is over.
inline constexpr int64_t STATE_OVER = 5;
// While it runs, and before its lights go out: at a race's start and at its restart after a red flag.
inline constexpr uint8_t STATE_RACES = 1, STATE_LIGHTS = 2;
// The classification the race's result is made from: kept once built, so a count of 0 has the game build it again.
inline constexpr uintptr_t CLASSIFIED_NUM = 0x972f90;
// Each car's lap times, by its sim index: a TArray of LAP_SIZE {float set at, uint32 ms, uint8 car}, best last. The
// qualifying result is sorted by them.
inline constexpr uintptr_t LAP_STORE = 0x9e3718, LAP_STORE_STRIDE = 0x17c8, LAPS = 0x15f8, LAP_SIZE = 0xc;
// URaceWeekendManager: what its tick looks at before it ends a session whose sim is in STATE_OVER, and where it stands
// with the end (0: not begun).
inline constexpr uintptr_t WEEKEND_STATE = 0x108, WEEKEND_PHASE = 0xb49, WEEKEND_WAITS = 0xb4b, WEEKEND_END = 0xb4d,
                           WEEKEND_SESSION = 0xb4f, WEEKEND_SIM = 0x2e8b8;
inline constexpr uint8_t STATE_RUNS = 2, PHASE_RUNS = 0x12, SESSION_RUNS = 3;

inline constexpr int WIRE_VERSION = 2;

inline constexpr uint8_t UNKNOWN_RUN = 0xff;

struct Pose {
    std::array<float, 3> position{};
    std::array<float, 4> orientation{};
    uint16_t rpm = 0;
    uint32_t bits = 0;
    // Index into the car's records of the same second.
    uint8_t record = 0;
};
struct Car {
    int32_t lap = 0;
    float race_time = 0, lap_distance = 0;
    // Run and pit state (car + CAR_RUN); UNKNOWN_RUN is not written.
    std::array<uint8_t, 2> run{};
    std::array<uint8_t, ROW_STRIDE> row{};
    std::vector<std::array<uint8_t, RECORD_SIZE>> records;
};
// One finished second, as the wire carries it: the poses at a few frames (the reader fills in between).
struct Second {
    unsigned number = 0;
    std::array<uint8_t, TIMELINE_STRIDE> timeline{};
    std::vector<Car> cars;
    std::vector<uint8_t> frames;
    std::vector<std::vector<Pose>> poses;
    std::vector<Pose> safety;
    std::vector<std::pair<uint8_t, std::array<uint8_t, TYRE_ROW_SIZE>>> tyre_rows;
    // Beside the wire form in a frame, so a core that does not know it still reads the second.
    std::optional<std::array<uint8_t, WEATHER_STRIDE>> weather;
};

// EDamageFaultState. A guest is shown the host's up to ERSFailure. PowertrainFailure and Destroyed, the last one, say
// that a car is out, and what the game's sound does with that on a car its own sim still runs cannot be read: such a car
// keeps the last state shown of the host's, unless that is none.
inline constexpr uint8_t MAX_SHOWN_DAMAGE = 5, DAMAGE_DESTROYED = 7;
// What it shows when there is none, or the last was none: MajorMechanicalFault, the worst that names no part. ERSFailure
// has the higher number, but says that the ERS is what failed.
inline constexpr uint8_t DAMAGE_FOR_OUT = 4;
// The most changes of it that are logged in one session.
inline constexpr unsigned MAX_DAMAGE_LINES = 64;

// Lap and sector times and the fault state, which CarActor_UpdateCarData takes from stores the recording does not feed.
struct Times {
    float best = 0, last = 0, current = 0;
    std::array<float, 3> sector{};
    std::array<uint8_t, 3> sector_state{};
    bool disqualified = false;
    // Empty when the host's frame has none or one the game does not know: the car keeps this game's.
    std::optional<uint8_t> damage;
};

struct Track {
    uint8_t id = 0;
    int32_t segments = 0, lap_segments = 0, pit_from = 0, pit_to = 0;
    // Whether the game's readers find the segment and the one after it.
    bool has(int32_t segment) const;
};
std::optional<Track> read_track(Platform &p, uintptr_t sim);

// Why this sim's recording is not laid out as expected; empty when it is.
std::string layout_problem(Platform &p, uintptr_t sim);
// The playback rate the clock advances at. Past a pointer the builds do not all have, so its offset is read from the
// game's own instruction, the operand the row race.puppet.rate names; 0 when it is not one inside the sim.
uintptr_t rate_offset(Platform &p, uintptr_t operand);
// Whether no step of the sim is computed or waits to be committed.
bool idle(Platform &p, uintptr_t sim);
// layout_problem, and the rest of what a second or a result is written over: the car blocks, the race order, the lap
// times and the playback rate. Asked before the first of the host's seconds, orders or results goes into a session. The
// orders and set-ups of race.control, who drives each car, and the incident rows have their own checks.
std::string session_problem(Platform &p, uintptr_t sim, uintptr_t rate_at);
// The last finished second, 0 when there is none.
unsigned published(Platform &p, uintptr_t sim);

// Reads a finished second; what decode would refuse in a host's own odd values is made harmless here.
std::optional<Second> capture(Platform &p, uintptr_t sim, unsigned second);
std::string encode(const Second &s);
// Refuses anything out of range: nothing of a second that does not decode is used.
std::optional<Second> decode(std::string_view bytes, unsigned cars, std::string *why);
// Why the second cannot be shown on this track; empty when it can.
std::string misfit(const Second &s, const Track &track);

// A frame carries its new seconds and REPEATED older ones, at most FRAME_SECONDS.
inline constexpr unsigned FRAME_SECONDS = 4, REPEATED = 1;

// EWeekendStage: a part of a qualifying or of a sprint shootout.
bool qualifying_stage(int64_t stage);

// The host's side: keeps each second as it finishes. Game thread.
class Recorder {
public:
    // Between the game's commit of a second and its next step, when the cars stand at that second. Takes it if it is
    // new, and says whether there is one no frame has carried.
    bool see(Platform &p, uintptr_t sim);
    unsigned last() const { return kept_.empty() ? 0 : kept_.back().number; }
    void set_rate_at(uintptr_t offset) { rate_at_ = offset; }
    // What a frame of race.read carries: {"v", "build", "track", "segments", "stage", "clock", "rate", "seconds": [{"second",
    // "data": base64}]}; empty when no second is new.
    std::string frame(Platform &p, uintptr_t sim, std::optional<int64_t> stage, const std::string &build);

private:
    struct Kept {
        unsigned number = 0;
        std::string data, weather;
    };
    uintptr_t sim_ = 0, rate_at_ = 0;
    unsigned tried_ = 0, sent_ = 0;
    std::deque<Kept> kept_;
};

// Holds this game's sim and writes the host's seconds in its place. A sim that has shown one never computes again: it
// goes on showing the host's, or stands still, until the game starts another session in it or leaves it. Game thread,
// but for set_on and on.
class Puppet {
public:
    // Seconds of the host's a guest starts with at most, and how far a new session's lie below the old one's.
    static constexpr unsigned MAX_BEHIND = 4;
    // The most seconds kept.
    static constexpr unsigned MAX_BUFFERED = 330;
    // The seconds the guest may trail the newest one at `rate` before its clock jumps: two of its player's own time, and
    // enough at the normal rate that a link's short stop is caught up with instead.
    static float most_late(float rate);
    // How far behind the newest second a jump lands, so that the race runs on from there.
    static unsigned lands_behind(float rate);
    // The last second that went in before a jump and the first one after it, once all of that jump is in; once a jump.
    std::optional<std::pair<unsigned, unsigned>> jumped();
    // Off, a guest jumps only once it has more than FAR_SECONDS of the host's waiting at the normal rate, and never hurries.
    void keep_near(bool on) { near_ = on; }
    bool keeps_near() const { return near_; }
    // In a race the guest's own start runs until a host car is this far into a lap.
    static constexpr float START_METRES = 300;
    // How long the game has to begin a session's end after finish.
    static constexpr int64_t FINISH_MS = 5000;

    enum class End { ended, closed };
    void set_on(bool on, End end = End::ended);
    // Whoever feeds it ends it when the host is gone for good. Without that this game's own race never stands for a pause.
    void freed(bool frees) { frees_ = frees; }
    bool on() const { return on_; }
    bool attached() const { return attached_ != 0; }
    // Whether the session `sim` runs shows the host's: only then has one of the host's seconds gone in.
    bool shows(uintptr_t sim) const { return attached_ && attached_ == sim; }
    // Whether the sim is no longer the one, or not in the session, that was attached.
    bool replaced(Platform &p, uintptr_t sim) const;
    // Changes with every session, this game's or the host's, that the other's no longer belongs to.
    unsigned pairing() const { return drops_ + moves_; }
    // The host is in its next session already, and what it sends waits for this game's.
    bool host_ahead() const { return next_; }
    // A session failed its check: nothing more goes in, and the feed says why. One that shows the host's stands still.
    void bar(std::string why) { barred_ = std::move(why); }
    bool barred() const { return !barred_.empty(); }
    // The session is not one to write into right now; what the host sends waits.
    void hold(bool held) { held_ = held; }
    // How many attached sessions the game left or replaced.
    unsigned drops() const { return drops_; }
    // The game's TArray resize for a car's records; 0 leaves an array at the size it has.
    void set_grow(uintptr_t fn) { grow_ = fn; }
    void set_rate_at(uintptr_t offset) { rate_at_ = offset; }
    // Whether each car also gets the compound the host's has on.
    void set_tyres(bool on) { tyres_ = on; }
    // Off for as long as a connection wants it.
    void leave_tyres(bool left) { tyres_left_ = left; }
    // The version of this game, which a host's must be.
    void set_build(std::string build) { build_ = std::move(build); }

    struct Taken {
        unsigned cars = 0, seconds = 0, buffered = 0, second = 0;
        bool attached = false;
    };
    // Takes a host frame's seconds; the whole frame or none of it.
    std::optional<Taken> take(Platform &p, uintptr_t sim, std::string_view frame_json, std::string *why);
    // StepSecond of `sim`: whether the game's own runs. `stage` is this game's weekend stage.
    bool step(Platform &p, uintptr_t sim, std::optional<int64_t> stage);
    // Whether that step will have `sim` show the host's session from then on.
    bool can_start(Platform &p, uintptr_t sim, std::optional<int64_t> stage) const;
    // After the game's Tick of `sim`.
    void ticked(Platform &p, uintptr_t sim);
    // The time the game's Tick of `sim` gets instead of `delta`. Each second plays at the rate the host played it at, a
    // guest that trails far plays faster, and a session that stands stops on the host's own clock.
    float advance(Platform &p, uintptr_t sim, float delta);
    // A shown session takes the host's state, running or before its lights, in the host's second: the game's own step,
    // which would change it, doesn't run.
    void follow_state(bool on) { follow_state_ = on; }
    // This game's own race stands before its lights until the host's runs or this is off again. Who asked for it lets go
    // of a host that is gone after 5 minutes, as with stand(); HOLD_START_MS is for one that never does.
    static constexpr int64_t HOLD_START_MS = 420000;
    static constexpr unsigned HOLD_START_SECONDS = 3;
    // One that `renews` says it again and again. A launcher that hangs keeps its connection, so its hold ends this long
    // after it last said so.
    static constexpr int64_t HOLD_RENEW_MS = 10000;
    void hold_start(bool on, bool renews = false);
    // Where the host's clock stands; the guest plays up to it and stops there, in a race with its own start too. nullopt
    // while the host's session runs.
    void stand(std::optional<float> clock)
    {
        ended_ = false;
        stand_ = clock;
    }
    // A replay is on this game's screen: its clock is the replay's until that is
    // over.
    void replays(bool on) { replays_ = on; }
    bool shows_replay() const { return replays_; }
    // Whether the shown session's clock is at the end of all there is of it, with nothing left to write.
    bool spent(Platform &p) const;
    // Whether the shown session has come to where the host's stands.
    bool stands(Platform &p) const;
    // Then, once the session was looked at: writes what the clock may need before the game next asks for a step. A frame
    // that takes the clock past the last second is lost to it.
    void top_up(Platform &p, uintptr_t sim);
    // The game is in its menu or career: the session that was shown is gone.
    void left();
    // One car of the host's result: its place from 1, though the game's own count from 0; best_lap 0 is no time.
    struct Result {
        unsigned place = 0;
        float best_lap = 0;
    };
    // Writes the host's result, a car per entry, into the session `weekend` (URaceWeekendManager) runs in `sim`, and
    // leaves the sim over, which has the game's own weekend tick end it. Once a session.
    Status finish(Platform &p, uintptr_t sim, uintptr_t weekend, std::optional<int64_t> stage, int64_t host_stage,
                  const std::vector<Result> &cars, int64_t now_ms);
    // Follows a finish; `weekend` is 0 once the game has left it. One the game did not act on is taken back.
    void follow_finish(Platform &p, uintptr_t weekend, int64_t now_ms);
    // The host's playback rate when this session does not have it yet, else 0: the game puts the rate back to 1 at the
    // start and the end of a session, so one set earlier is lost.
    float rate_wanted() const;
    void rate_set(float rate) { rate_ = rate; }
    bool finishing() const { return finish_ == Finish::ending; }
    // The session's end was asked for, whatever came of it.
    bool finish_asked() const { return finish_ != Finish::none; }
    void set_grow_laps(uintptr_t fn) { grow_laps_ = fn; }
    // Why a second did not go in, once for each reason.
    std::string problem();
    // After the game refreshed `actor`'s FCarData. Returns the line to log when the fault state shown for it changed, or
    // the host first reported one that is not shown.
    std::string car_updated(Platform &p, uintptr_t actor);

    struct Feed {
        // off, waiting, showing, finished, holding, dropped, ending, ended, failed.
        const char *state = "off", *why = "";
        unsigned second = 0;
        std::optional<int64_t> host_state;
    };
    Feed feed() const;

private:
    struct Buffered {
        Second second;
        std::vector<Times> times;
        float clock = 0;
    };
    bool ready(std::optional<int64_t> stage) const;
    float rate(Platform &p, uintptr_t sim) const;
    // The rate the host played the second at `clock` at; 0 when it never said.
    float played_at(float clock) const;
    // Whether enough is written past the clock.
    bool ahead(Platform &p, uintptr_t sim) const;
    void write_buffered(Platform &p, uintptr_t sim);
    // Why the second is not in; empty once it is.
    std::string write(Platform &p, uintptr_t sim, const Buffered &b, unsigned behind);
    void attach(uintptr_t sim, unsigned stands);
    void show_state(Platform &p, uintptr_t sim);
    bool waits_at_lights(Platform &p, uintptr_t sim);
    void drop(const char *why);

    enum class Finish { none, ending, ended, failed };
    std::atomic<bool> on_{false};
    // Nothing is taken of a host session that was dropped, until a begin or the host's next session.
    std::atomic<bool> skip_{false};
    // begin came again after the attach.
    std::atomic<bool> again_{false};
    std::atomic<End> end_{End::ended};
    // The room's session is over for this game, and with it where that stands.
    std::atomic<bool> ended_{false};
    std::string build_;
    // stands_ is the attached sim's PUBLISHED, which only this class moves.
    uintptr_t grow_ = 0, grow_laps_ = 0, rate_at_ = 0, attached_ = 0, ticked_ = 0;
    std::string barred_;
    bool held_ = false, tyres_ = false;
    bool quiet() const { return held_ || barred(); }
    unsigned drops_ = 0;
    Finish finish_ = Finish::none;
    uintptr_t finish_weekend_ = 0;
    int64_t finish_ms_ = 0;
    float host_rate_ = 0, rate_ = 0, played_ = 0;
    std::optional<float> stand_;
    bool hurries_ = false;
    std::atomic<bool> near_{true};
    bool replays_ = false;
    // The host's rate in each second it sent, from the one on screen on.
    std::map<unsigned, float> rates_;
    // The host's state from the second on it was first sent with.
    std::map<unsigned, uint8_t> states_;
    std::atomic<bool> follow_state_{true}, hold_start_{false}, frees_{false}, tyres_left_{false};
    // When a hold that is renewed was last asked for; 0 for one that isn't.
    std::atomic<int64_t> hold_renewed_ms_{0};
    // The newest frame is of a race that runs.
    bool host_races_ = false;
    bool state_failed_ = false, start_over_ = false;
    int64_t start_since_ms_ = 0;
    // The stage of the newest frame, one this game could not take included.
    std::optional<int64_t> host_at_;
    // This game's session, when it is the race the host is in.
    uintptr_t own_race_ = 0;
    uint8_t state_before_ = 0;
    unsigned stands_ = 0;
    std::map<unsigned, Buffered> buffer_;
    // The host's session: its stage, its state, the newest second it sent and the last one written.
    std::optional<int64_t> host_stage_, host_state_;
    unsigned newest_ = 0, written_ = 0;
    std::optional<std::pair<unsigned, unsigned>> jumped_;
    // How often the host began another session.
    unsigned moves_ = 0;
    // The buffered seconds are of a session after the one attached.
    bool next_ = false, under_way_ = false;
    const char *dropped_ = "";
    std::string problem_, last_reason_;
    std::vector<Pose> last_poses_;
    std::vector<Times> times_;
    float times_clock_ = 0;
    // The fault state each car shows in place of this game's.
    std::map<uint8_t, uint8_t> damage_shown_;
    // The last one of the host's that could be shown, and the cars it was logged for that the host's could not.
    std::map<uint8_t, uint8_t> damage_host_;
    std::set<uint8_t> damage_out_;
    unsigned damage_lines_ = 0;
};

} // namespace f1m::recording
