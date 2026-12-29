#include "recording.hpp"

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <cstring>

#include <swofty/json.hpp>

#include "clock.hpp"
#include "race.hpp"
#include "ws.hpp"

namespace f1m::recording {

namespace {

using Writes = std::vector<std::pair<uintptr_t, std::vector<uint8_t>>>;

constexpr float MAX_COORDINATE = 1e8f;
// Every other float of a second. The segment distance is looped down by segment lengths, so it must be small.
constexpr float MAX_VALUE = 1e6f, MIN_SEGMENT_DISTANCE = -1000, MAX_SEGMENT_DISTANCE = 20000;
constexpr int32_t MIN_LAP = -100, MAX_LAP = 1000, MAX_SEGMENTS = 4096;
// WeekendTyreType, over the place in RECORD_PLACE; the game finds no row for a higher one and reads through null.
constexpr int TYRE_TYPE_SHIFT = 5, TYRE_TYPES = 5;
constexpr uint8_t RUN_STATES = 0xc, PIT_STATES = 0x10;
// How far past the clock the host's seconds are written, in seconds of the race and of the player's own time: the game
// asks for the next half a second before it needs it, and its clock moves on by a whole frame at a time.
constexpr float AHEAD = 0.5f, AHEAD_REAL = 0.25f;
// A guest that trails by more than this many seconds, and as many of its player's own time, plays up to twice as fast.
constexpr float TRAILS = 2, TRAILS_REAL = 1.5f;
// How far it may trail before it jumps instead: this many seconds and as many of its player's own time, or LATE_LEAST.
constexpr float LATE = 2, LATE_REAL = 2, LATE_LEAST = 6;
// The same where it is not kept near: as many seconds waiting, at the normal rate.
constexpr float FAR_SECONDS = 20;
// Where the host's session stands or is over, a guest still this far off in its player's own time plays twice as fast,
// and one HURRY_REAL off faster still until it is that near: it stands there too within about a second.
constexpr float NEARLY_REAL = 0.3f, HURRY_REAL = 2, HURRY = 5;
// The clock is set back when it is past the host's by no more than this, in the player's own time.
constexpr float MAX_BACK_REAL = 4;
constexpr float STANDS_WITHIN = 0.001f;
// The game's Tick stops its clock a thirtieth before the last second it has.
constexpr float LAST_FRAME = 1.0f / 30;
constexpr float MAX_RATE = 16, MAX_BEST_LAP = 3600, MAX_HOST_RATE = 64;
constexpr unsigned KEY_STEP = 3;
constexpr unsigned RPM_BITS = 0x3fff, SPEED_SHIFT = 4, SPEED_BITS = 0x1ff;
constexpr unsigned COMPOUNDS = 8;
// Between seconds this far apart the cars are drawn moving; past it they stand at the later one's first pose.
constexpr unsigned MAX_JOINED_GAP = 4;
constexpr unsigned MAX_GAP_POSES = 120;
constexpr int32_t MAX_RECORDS = 0x10000, MAX_CAPACITY = 1 << 22;

template <class T> T load(const uint8_t *at)
{
    T v;
    std::memcpy(&v, at, sizeof v);
    return v;
}
template <class T> void store(uint8_t *at, T v) { std::memcpy(at, &v, sizeof v); }

template <class T> void put(std::string &out, const T &v) { out.append(reinterpret_cast<const char *>(&v), sizeof v); }
void put(std::string &out, const uint8_t *data, size_t n) { out.append(reinterpret_cast<const char *>(data), n); }

struct Reader {
    std::string_view in;
    bool ok = true;
    void bytes(void *out, size_t n)
    {
        if (!ok || in.size() < n) {
            ok = false;
            std::memset(out, 0, n);
            return;
        }
        std::memcpy(out, in.data(), n);
        in.remove_prefix(n);
    }
    template <class T> T get()
    {
        T v;
        bytes(&v, sizeof v);
        return v;
    }
};

// The floats of a row, a record and the timeline, which the UI formats and the readers multiply.
constexpr std::array<uintptr_t, 6> ROW_FLOATS = {0x1c, 0x20, 0x24, 0x2c, 0x30, 0x34};
constexpr std::array<uintptr_t, 7> RECORD_FLOATS = {0x0, 0x4, 0x8, 0xc, 0x10, 0x14, 0x18};
constexpr std::array<uintptr_t, 3> TIMELINE_FLOATS = {0x8, 0xc, 0x10};
constexpr std::array<uintptr_t, 6> WEATHER_FLOATS = {0x0, 0x8, 0x10, 0x18, 0x20, 0x24};
constexpr uint8_t MAX_WEATHER_STATE = 0x20;

bool sane(float v) { return std::isfinite(v) && std::fabs(v) <= MAX_VALUE; }
float tamed(float v) { return std::isfinite(v) ? std::clamp(v, -MAX_VALUE, MAX_VALUE) : 0; }

template <size_t N, size_t M> bool sane(const std::array<uint8_t, N> &data, const std::array<uintptr_t, M> &at)
{
    return std::all_of(at.begin(), at.end(), [&](uintptr_t o) { return sane(load<float>(data.data() + o)); });
}
template <size_t N, size_t M> void tame(std::array<uint8_t, N> &data, const std::array<uintptr_t, M> &at)
{
    for (uintptr_t o : at)
        store(data.data() + o, tamed(load<float>(data.data() + o)));
}

// From 0, the leader's.
unsigned place_of(const Car &c) { return c.records.back()[RECORD_PLACE] & 0x1f; }
uint8_t tyre_type_of(const Car &c) { return static_cast<uint8_t>(c.records.back()[RECORD_PLACE] >> TYRE_TYPE_SHIFT); }

void put_pose(std::string &out, const Pose &q)
{
    put(out, q.position);
    for (float v : q.orientation)
        put(out, static_cast<int16_t>(std::lround(std::clamp(v, -1.0f, 1.0f) * 32767)));
    put(out, q.rpm);
    put(out, q.bits);
    put(out, q.record);
}

bool get_pose(Reader &r, Pose *q)
{
    q->position = r.get<std::array<float, 3>>();
    for (float &v : q->orientation)
        v = static_cast<float>(r.get<int16_t>()) / 32767;
    q->rpm = r.get<uint16_t>();
    q->bits = r.get<uint32_t>();
    q->record = r.get<uint8_t>();
    return r.ok && std::all_of(q->position.begin(), q->position.end(),
                               [](float v) { return std::isfinite(v) && std::fabs(v) <= MAX_COORDINATE; });
}

std::optional<Pose> read_pose(const uint8_t *entry, uint16_t *record)
{
    Pose q;
    q.orientation = load<std::array<float, 4>>(entry);
    q.position = load<std::array<float, 3>>(entry + POSE_POSITION);
    q.rpm = load<uint16_t>(entry + POSE_RPM);
    q.bits = load<uint32_t>(entry + POSE_BITS);
    *record = load<uint16_t>(entry + POSE_RECORD);
    for (float v : q.orientation)
        if (!std::isfinite(v))
            return std::nullopt;
    for (float v : q.position)
        if (!std::isfinite(v) || std::fabs(v) > MAX_COORDINATE)
            return std::nullopt;
    return q;
}

void write_pose(uint8_t *entry, const Pose &q, uint16_t record)
{
    store(entry, q.orientation);
    store(entry + POSE_POSITION, q.position);
    store(entry + POSE_RECORD, record);
    store(entry + POSE_RPM, q.rpm);
    store(entry + POSE_BITS, q.bits);
}

// Between two poses as the game's own reader mixes them: position, orientation, rpm and speed; the rest is `a`'s.
Pose between(const Pose &a, const Pose &b, float t)
{
    Pose q = a;
    for (size_t i = 0; i < 3; i++)
        q.position[i] = a.position[i] + (b.position[i] - a.position[i]) * t;
    float dot = 0, length = 0;
    for (size_t i = 0; i < 4; i++)
        dot += a.orientation[i] * b.orientation[i];
    for (size_t i = 0; i < 4; i++) {
        q.orientation[i] = a.orientation[i] * (1 - t) + b.orientation[i] * (dot < 0 ? -t : t);
        length += q.orientation[i] * q.orientation[i];
    }
    if (length = std::sqrt(length); length > 1e-3f)
        for (float &v : q.orientation)
            v /= length;
    else
        q.orientation = a.orientation;
    auto mix = [t](unsigned x, unsigned y) {
        return static_cast<unsigned>(std::lround(static_cast<float>(x) + (static_cast<float>(y) - static_cast<float>(x)) * t));
    };
    q.rpm = static_cast<uint16_t>((a.rpm & ~RPM_BITS) | mix(a.rpm & RPM_BITS, b.rpm & RPM_BITS));
    q.bits = (a.bits & ~(SPEED_BITS << SPEED_SHIFT)) |
             (mix(a.bits >> SPEED_SHIFT & SPEED_BITS, b.bits >> SPEED_SHIFT & SPEED_BITS) << SPEED_SHIFT);
    return q;
}

struct Ring {
    uintptr_t frames = 0, safety = 0;
    int32_t count = 0;
};

bool read_ring(Platform &p, uintptr_t sim, Ring *r)
{
    return p.get(sim + POSES, &r->frames) && r->frames && p.get(sim + POSE_COUNT, &r->count) && r->count >= int32_t(FPS) &&
           r->count <= MAX_CAPACITY && p.get(sim + SAFETY_POSES, &r->safety);
}

struct Records {
    uintptr_t data = 0;
    int32_t num = 0, max = 0;
};

bool read_records(Platform &p, uintptr_t sim, unsigned car, Records *r)
{
    return p.get(sim + RECORDS + car * 0x10, r) && r->num >= 0 && r->num <= r->max && r->max <= MAX_CAPACITY &&
           (r->data || !r->max);
}

bool in_session(float v) { return std::isfinite(v) && v >= 0 && v < float(MAX_SECOND + 1); }

template <class T> std::vector<uint8_t> bytes_of(const T &v)
{
    auto at = reinterpret_cast<const uint8_t *>(&v);
    return {at, at + sizeof v};
}

// Whether the host's places suit the list this game keeps of the cars that take part: every one of them is placed ahead
// of the cars that are out. In the second and third qualifying the list has fewer cars than the session.
bool takes_part(Platform &p, uintptr_t sim, const std::vector<uint8_t> &order, int32_t listed)
{
    if (listed < 1 || size_t(listed) > order.size())
        return false;
    std::vector<uint8_t> own(static_cast<size_t>(listed)), host(order.begin(), order.begin() + listed);
    if (!p.read(sim + ORDER, own.data(), own.size()))
        return false;
    std::sort(own.begin(), own.end());
    std::sort(host.begin(), host.end());
    return own == host;
}

} // namespace

bool idle(Platform &p, uintptr_t sim)
{
    uintptr_t task = 0;
    int32_t pending = 1, staged = 1;
    return p.get(sim + TASK, &task) && task && p.get(task + TASK_PENDING, &pending) && !pending && p.get(sim + STAGED, &staged) &&
           !staged;
}

bool Track::has(int32_t segment) const
{
    // The game's own next segment (0x22c9c30).
    int32_t next = segment == lap_segments - 1 ? 0 : segment == pit_to + 1 ? pit_from + 1 : segment + 1;
    return segment >= 0 && segment < segments && next >= 0 && next < segments;
}

std::optional<Track> read_track(Platform &p, uintptr_t sim)
{
    uintptr_t session = 0, track = 0, table = 0;
    Track t;
    if (!p.get(sim + sim::SESSION, &session) || !session || !p.get(session + SESSION_TRACK_ID, &t.id) ||
        !p.get(sim + TRACK, &track) || !track || !p.get(track + TRACK_SEGMENTS, &table) || !table ||
        !p.get(track + TRACK_SEGMENT_COUNT, &t.segments) || t.segments < 1 || t.segments > MAX_SEGMENTS ||
        !p.get(track + TRACK_LAP_SEGMENTS, &t.lap_segments) || t.lap_segments < 1 || t.lap_segments > t.segments ||
        !p.get(track + TRACK_PIT_FROM, &t.pit_from) || !p.get(track + TRACK_PIT_TO, &t.pit_to) ||
        std::max(std::abs(t.pit_from), std::abs(t.pit_to)) > MAX_SEGMENTS)
        return std::nullopt;
    return t;
}

std::string misfit(const Second &s, const Track &track)
{
    for (size_t i = 0; i < s.cars.size(); i++)
        if (!track.has(s.cars[i].row[ROW_SEGMENT]))
            return "car " + std::to_string(i) + " is on a segment this game's track does not have";
    return {};
}

std::string layout_problem(Platform &p, uintptr_t sim)
{
    unsigned cars = car_count(p, sim);
    if (!cars || cars > SLOTS)
        return "the session's car count";
    Ring ring;
    if (!read_ring(p, sim, &ring))
        return "the pose recording";
    int32_t num = 0, max = 0;
    if (!p.get(sim + ROW_NUM, &num) || !p.get(sim + ROW_MAX, &max) || max != int32_t(MAX_SECOND + 1) || num < 0 || num > max)
        return "the per-second car rows";
    if (!p.get(sim + TIMELINE_NUM, &num) || !p.get(sim + TIMELINE_MAX, &max) || max != int32_t(MAX_SECOND + 1) || num < 0 ||
        num > max)
        return "the session timeline";
    if (!p.get(sim + RECORD_ARRAYS, &num) || num != int32_t(SLOTS))
        return "the car record arrays";
    for (unsigned i = 0; i < cars; i++)
        if (Records r; !read_records(p, sim, i, &r))
            return "the records of car " + std::to_string(i);
    if (!p.get(sim + TYRE_ROW_NUM, &num) || num < 0 || num > int32_t(MAX_TYRE_ROWS))
        return "the tyre rows";
    std::array<float, 3> clock{};
    if (!p.get(sim + NEXT, &clock) || !in_session(clock[0]) || !in_session(clock[1]) || !std::isfinite(clock[2]))
        return "the sim clock";
    if (!read_track(p, sim))
        return "the track";
    return {};
}

uintptr_t rate_offset(Platform &p, uintptr_t operand)
{
    uint32_t at = 0;
    return operand && p.get(operand, &at) && at > CLOCK_MAX && at % sizeof(float) == 0 && at <= sim::OBJECT_SIZE - sizeof(float)
               ? at
               : 0;
}

std::string session_problem(Platform &p, uintptr_t sim, uintptr_t rate_at)
{
    if (std::string why = layout_problem(p, sim); !why.empty())
        return why;
    const unsigned cars = car_count(p, sim);
    for (unsigned i = 0; i < cars; i++) {
        uint8_t index = 0;
        if (!p.get(car_block(sim, i) + sim::CAR_INDEX, &index) || index != i)
            return "the block of car " + std::to_string(i);
        Records laps;
        if (!p.get(sim + LAP_STORE + i * LAP_STORE_STRIDE + LAPS, &laps) || laps.num < 0 || laps.num > laps.max ||
            laps.max > MAX_CAPACITY || (laps.max && !laps.data))
            return "the lap times of car " + std::to_string(i);
    }
    int32_t ordered = 0, running = 0;
    if (!p.get(sim + ORDER_NUM, &ordered) || ordered < 0 || ordered > int32_t(cars))
        return "the race order";
    for (int32_t i = 0; i < ordered; i++) {
        uint8_t car = 0;
        uintptr_t block = 0;
        if (!p.get(sim + ORDER + static_cast<uintptr_t>(i), &car) || car >= cars ||
            !p.get(sim + ORDER_CARS + static_cast<uintptr_t>(i) * sizeof block, &block))
            return "the race order";
        // Filled apart from the indexes, so a place may still be empty; a pointer that is there leads back to a car.
        if (block &&
            (block < car_block(sim, 0) || block >= car_block(sim, cars) || (block - car_block(sim, 0)) % sim::CAR_STRIDE))
            return "the cars in race order";
    }
    if (!p.get(sim + RUNNING, &running) || running < 0 || running > int32_t(cars))
        return "the count of cars running";
    if (float rate = 0; !rate_at || !p.get(sim + rate_at, &rate) || !(rate >= 0 && rate <= MAX_HOST_RATE))
        return "the playback rate";
    return {};
}

unsigned published(Platform &p, uintptr_t sim)
{
    float v = 0;
    return p.get(sim + PUBLISHED, &v) && in_session(v) ? static_cast<unsigned>(v) : 0;
}

// Whether the sim's weather is laid out as expected and has seconds up to `second`.
static bool has_weather(Platform &p, uintptr_t sim, unsigned second)
{
    int32_t num = 0, max = 0;
    return p.get(sim + WEATHER_NUM, &num) && p.get(sim + WEATHER_MAX, &max) && max == int32_t(MAX_SECOND + 1) &&
           num > int32_t(second) && num <= max;
}

std::optional<Second> capture(Platform &p, uintptr_t sim, unsigned second)
{
    unsigned cars = car_count(p, sim);
    auto track = read_track(p, sim);
    Ring ring;
    int32_t rows = 0, timeline = 0, tyre_rows = 0;
    if (!track || !second || second > published(p, sim) || !cars || cars > SLOTS || !read_ring(p, sim, &ring) ||
        !p.get(sim + ROW_NUM, &rows) || rows <= int32_t(second) || !p.get(sim + TIMELINE_NUM, &timeline) ||
        timeline <= int32_t(second) || !p.get(sim + TYRE_ROW_NUM, &tyre_rows))
        return std::nullopt;
    Second s;
    s.number = second;
    s.cars.resize(cars);
    if (!p.get(sim + TIMELINE + second * TIMELINE_STRIDE, &s.timeline))
        return std::nullopt;
    tame(s.timeline, TIMELINE_FLOATS);
    std::array<uint8_t, WEATHER_STRIDE> weather;
    if (has_weather(p, sim, second) && p.get(sim + WEATHER + second * WEATHER_STRIDE, &weather) &&
        weather[WEATHER_STATE] <= MAX_WEATHER_STATE) {
        tame(weather, WEATHER_FLOATS);
        s.weather = weather;
    }
    for (unsigned f = 0; f < FPS; f += KEY_STEP)
        s.frames.push_back(static_cast<uint8_t>(f));
    if (s.frames.back() != FPS - 1)
        s.frames.push_back(FPS - 1);
    std::vector<std::map<uint16_t, uint8_t>> seen(cars);
    bool safety = ring.safety != 0;
    for (uint8_t f : s.frames) {
        auto at = static_cast<uintptr_t>(((second - 1) * FPS + f) % static_cast<unsigned>(ring.count));
        std::array<uint8_t, FRAME_STRIDE> frame;
        if (!p.get(ring.frames + at * FRAME_STRIDE, &frame))
            return std::nullopt;
        auto &poses = s.poses.emplace_back();
        for (unsigned i = 0; i < cars; i++) {
            uint16_t index = 0;
            auto q = read_pose(frame.data() + i * POSE_STRIDE, &index);
            if (!q)
                return std::nullopt;
            auto [it, fresh] = seen[i].emplace(index, static_cast<uint8_t>(s.cars[i].records.size()));
            if (fresh) {
                Records r;
                auto &record = s.cars[i].records.emplace_back();
                if (!read_records(p, sim, i, &r) || index >= r.num || !p.get(r.data + index * RECORD_SIZE, &record))
                    return std::nullopt;
                tame(record, RECORD_FLOATS);
                if (record[RECORD_PLACE] >> TYRE_TYPE_SHIFT >= TYRE_TYPES)
                    record[RECORD_PLACE] &= (1 << TYRE_TYPE_SHIFT) - 1;
            }
            q->record = it->second;
            poses.push_back(*q);
        }
        std::array<uint8_t, POSE_STRIDE> entry;
        uint16_t unused = 0;
        std::optional<Pose> q;
        if (safety && p.get(ring.safety + at * POSE_STRIDE, &entry))
            q = read_pose(entry.data(), &unused);
        safety = q.has_value();
        if (safety)
            s.safety.push_back(*q);
    }
    if (!safety)
        s.safety.clear();
    for (unsigned i = 0; i < cars; i++) {
        Car &c = s.cars[i];
        uintptr_t block = car_block(sim, i);
        if (!p.get(sim + ROWS + second * ROW_SECOND + i * ROW_STRIDE, &c.row) || !p.get(block + CAR_LAP, &c.lap) ||
            !p.get(block + CAR_RACE_TIME, &c.race_time) || !p.get(block + CAR_LAP_DISTANCE, &c.lap_distance) ||
            !p.get(block + CAR_RUN, &c.run))
            return std::nullopt;
        tame(c.row, ROW_FLOATS);
        store(c.row.data() + ROW_SEGMENT_DISTANCE,
              std::clamp(load<float>(c.row.data() + ROW_SEGMENT_DISTANCE), MIN_SEGMENT_DISTANCE, MAX_SEGMENT_DISTANCE));
        if (!track->has(c.row[ROW_SEGMENT]))
            c.row[ROW_SEGMENT] = 0;
        c.lap = std::clamp(c.lap, MIN_LAP, MAX_LAP);
        c.race_time = tamed(c.race_time);
        c.lap_distance = tamed(c.lap_distance);
        if (c.run[0] >= RUN_STATES || c.run[1] >= PIT_STATES)
            c.run = {UNKNOWN_RUN, UNKNOWN_RUN};
        for (const auto &record : c.records) {
            uint8_t id = record[RECORD_TYRE_ROW];
            if (int32_t(id) >= std::min<int32_t>(tyre_rows, MAX_TYRE_ROWS) ||
                std::any_of(s.tyre_rows.begin(), s.tyre_rows.end(), [&](const auto &t) { return t.first == id; }))
                continue;
            auto &row = s.tyre_rows.emplace_back(id, std::array<uint8_t, TYRE_ROW_SIZE>{});
            if (!p.get(sim + TYRE_ROWS + id * TYRE_ROW_SIZE, &row.second))
                return std::nullopt;
        }
    }
    return s;
}

std::string encode(const Second &s)
{
    std::string out;
    put(out, static_cast<uint8_t>(WIRE_VERSION));
    put(out, static_cast<uint8_t>(s.cars.size()));
    put(out, static_cast<uint16_t>(s.number));
    put(out, static_cast<uint8_t>(s.frames.size()));
    put(out, static_cast<uint8_t>(s.safety.empty() ? 0 : 1));
    put(out, static_cast<uint8_t>(s.tyre_rows.size()));
    put(out, s.frames.data(), s.frames.size());
    put(out, s.timeline);
    for (const Car &c : s.cars) {
        put(out, c.lap);
        put(out, c.race_time);
        put(out, c.lap_distance);
        put(out, c.run);
        put(out, c.row);
        put(out, static_cast<uint8_t>(c.records.size()));
        for (const auto &r : c.records)
            put(out, r);
    }
    for (const auto &frame : s.poses)
        for (const Pose &q : frame)
            put_pose(out, q);
    for (const Pose &q : s.safety)
        put_pose(out, q);
    for (const auto &[id, row] : s.tyre_rows) {
        put(out, id);
        put(out, row);
    }
    return out;
}

std::optional<Second> decode(std::string_view bytes, unsigned cars, std::string *why)
{
    auto bad = [why](const std::string &what) {
        *why = "a second of the host's recording is refused: " + what;
        return std::nullopt;
    };
    Reader r{bytes};
    if (r.get<uint8_t>() != WIRE_VERSION)
        return bad("not version " + std::to_string(WIRE_VERSION));
    if (r.get<uint8_t>() != cars || !cars || cars > SLOTS)
        return bad("its car count is not this session's");
    Second s;
    s.number = r.get<uint16_t>();
    if (!s.number || s.number > MAX_SECOND)
        return bad("its number is out of range");
    s.frames.resize(r.get<uint8_t>());
    uint8_t flags = r.get<uint8_t>(), tyre_rows = r.get<uint8_t>();
    if (s.frames.size() < 2 || s.frames.size() > FPS || flags > 1 || tyre_rows > MAX_TYRE_ROWS)
        return bad("its header is out of range");
    r.bytes(s.frames.data(), s.frames.size());
    if (!r.ok || s.frames.front() != 0 || s.frames.back() != FPS - 1 ||
        std::adjacent_find(s.frames.begin(), s.frames.end(), std::greater_equal<>()) != s.frames.end())
        return bad("its frames are not in order");
    s.timeline = r.get<std::array<uint8_t, TIMELINE_STRIDE>>();
    if (!sane(s.timeline, TIMELINE_FLOATS))
        return bad("its timeline is out of range");
    for (unsigned i = 0; i < cars; i++) {
        Car &c = s.cars.emplace_back();
        c.lap = r.get<int32_t>();
        c.race_time = r.get<float>();
        c.lap_distance = r.get<float>();
        c.run = r.get<std::array<uint8_t, 2>>();
        c.row = r.get<std::array<uint8_t, ROW_STRIDE>>();
        c.records.resize(r.get<uint8_t>());
        float into = load<float>(c.row.data() + ROW_SEGMENT_DISTANCE);
        bool run_known = c.run[0] != UNKNOWN_RUN || c.run[1] != UNKNOWN_RUN;
        if (!r.ok || c.lap < MIN_LAP || c.lap > MAX_LAP || !sane(c.race_time) || !sane(c.lap_distance) ||
            !sane(c.row, ROW_FLOATS) || into < MIN_SEGMENT_DISTANCE || into > MAX_SEGMENT_DISTANCE ||
            (run_known && (c.run[0] >= RUN_STATES || c.run[1] >= PIT_STATES)) || c.records.empty() ||
            c.records.size() > s.frames.size())
            return bad("car " + std::to_string(i) + " is out of range");
        for (auto &record : c.records) {
            record = r.get<std::array<uint8_t, RECORD_SIZE>>();
            if (!r.ok || !sane(record, RECORD_FLOATS) || (record[RECORD_PLACE] & 0x1fu) >= cars ||
                record[RECORD_PLACE] >> TYRE_TYPE_SHIFT >= TYRE_TYPES || record[RECORD_TYRE_ROW] >= MAX_TYRE_ROWS)
                return bad("a record of car " + std::to_string(i) + " is out of range");
            // The pit crew indexes its wheel table by the compound of a tyre change, and ends the game on "none".
            if (record[RECORD_COMPOUND] >= COMPOUNDS)
                record[RECORD_TYRE] &= 0xfe;
        }
    }
    for (size_t f = 0; f < s.frames.size(); f++) {
        auto &poses = s.poses.emplace_back(cars);
        for (unsigned i = 0; i < cars; i++)
            if (!get_pose(r, &poses[i]) || poses[i].record >= s.cars[i].records.size())
                return bad("a pose of car " + std::to_string(i) + " is out of range");
    }
    for (size_t f = 0; flags && f < s.frames.size(); f++)
        if (!get_pose(r, &s.safety.emplace_back()))
            return bad("a pose of the safety car is out of range");
    for (unsigned i = 0; i < tyre_rows; i++) {
        auto id = r.get<uint8_t>();
        auto row = r.get<std::array<uint8_t, TYRE_ROW_SIZE>>();
        if (!r.ok || id >= MAX_TYRE_ROWS)
            return bad("a tyre row is out of range");
        s.tyre_rows.emplace_back(id, row);
    }
    if (!r.in.empty())
        return bad("it does not end where it should");
    return s;
}

bool Recorder::see(Platform &p, uintptr_t sim)
{
    unsigned newest = published(p, sim);
    if (sim != sim_ || newest < tried_) {
        kept_.clear();
        tried_ = sent_ = 0;
        sim_ = sim;
    }
    if (newest != tried_ && idle(p, sim)) {
        tried_ = newest;
        if (layout_problem(p, sim).empty())
            if (auto s = capture(p, sim, newest)) {
                std::string data = encode(*s);
                kept_.push_back({newest, ws::base64(reinterpret_cast<const uint8_t *>(data.data()), data.size()),
                                 s->weather ? ws::base64(s->weather->data(), s->weather->size()) : ""});
                while (kept_.size() > FRAME_SECONDS)
                    kept_.pop_front();
            }
    }
    return last() > sent_;
}

std::string Recorder::frame(Platform &p, uintptr_t sim, std::optional<int64_t> stage, const std::string &build)
{
    auto track = read_track(p, sim);
    if (sim != sim_ || last() <= sent_)
        return {};
    auto first = std::find_if(kept_.begin(), kept_.end(), [this](const Kept &k) { return k.number > sent_; });
    first -= std::min<std::ptrdiff_t>(REPEATED, first - kept_.begin());
    swofty::json::Array seconds;
    for (; first != kept_.end(); ++first) {
        swofty::json::Object o;
        o["second"] = static_cast<int64_t>(first->number);
        o["data"] = first->data;
        if (!first->weather.empty())
            o["weather"] = first->weather;
        seconds.emplace_back(std::move(o));
    }
    sent_ = last();
    if (!track)
        return {};
    float clock = 0;
    p.get(sim + CLOCK, &clock);
    swofty::json::Object o;
    o["v"] = static_cast<int64_t>(WIRE_VERSION);
    o["build"] = build;
    o["track"] = static_cast<int64_t>(track->id);
    o["segments"] = static_cast<int64_t>(track->segments);
    o["stage"] = stage ? swofty::json::Value(*stage) : swofty::json::Value();
    o["clock"] = static_cast<double>(clock);
    if (float rate = 0; rate_at_ && p.get(sim + rate_at_, &rate) && std::isfinite(rate))
        o["rate"] = static_cast<double>(rate);
    o["seconds"] = std::move(seconds);
    return swofty::json::dump(swofty::json::Value(std::move(o)));
}

namespace {

bool number(const swofty::json::Value *v, float *out)
{
    if (!v || !v->is_number())
        return false;
    *out = static_cast<float>(v->as_double());
    return std::isfinite(*out);
}

std::optional<std::vector<Times>> frame_times(const swofty::json::Value &frame, unsigned cars)
{
    const auto *list = frame.find("cars");
    if (!list || !list->if_array() || list->if_array()->size() != cars)
        return std::nullopt;
    std::vector<Times> out(cars);
    std::vector<bool> seen(cars);
    for (const auto &c : *list->if_array()) {
        const auto *index = c.find("index");
        if (!index || !index->is_int() || index->as_int() < 0 || index->as_int() >= int64_t(cars) ||
            seen[static_cast<size_t>(index->as_int())])
            return std::nullopt;
        auto i = static_cast<size_t>(index->as_int());
        seen[i] = true;
        const auto *times = c.find("times"), *dq = c.find("disqualified");
        const auto *sectors = times ? times->find("sectors") : nullptr;
        Times &t = out[i];
        if (!times || !number(times->find("best_lap"), &t.best) || !number(times->find("last_lap"), &t.last) ||
            !number(times->find("current_lap"), &t.current) || !sectors || !sectors->if_array() ||
            sectors->if_array()->size() != 3 || !dq || !dq->is_bool())
            return std::nullopt;
        t.disqualified = dq->as_bool();
        if (const auto *damage = c.find("damage");
            damage && damage->is_int() && damage->as_int() >= 0 && damage->as_int() <= DAMAGE_DESTROYED)
            t.damage = static_cast<uint8_t>(damage->as_int());
        for (size_t s = 0; s < 3; s++) {
            const auto &sector = (*sectors->if_array())[s];
            const auto *state = sector.find("state");
            if (!number(sector.find("time"), &t.sector[s]) || !state || !state->is_int() || state->as_int() < 0 ||
                state->as_int() > 255)
                return std::nullopt;
            t.sector_state[s] = static_cast<uint8_t>(state->as_int());
        }
    }
    return out;
}

// EWeekendStage: the race and the sprint.
bool race_stage(int64_t stage) { return stage == 9 || stage == 12; }

} // namespace

bool qualifying_stage(int64_t stage) { return (stage >= 5 && stage <= 7) || (stage >= 14 && stage <= 16); }

std::optional<Puppet::Taken> Puppet::take(Platform &p, uintptr_t sim, std::string_view frame_json, std::string *why)
{
    auto refuse = [why](std::string s) {
        *why = std::move(s);
        return std::nullopt;
    };
    swofty::json::Error err;
    const auto frame = swofty::json::parse(frame_json, &err);
    if (!err.ok() || !frame.is_object())
        return refuse("the frame is not a race.read frame");
    // Known from a frame that comes before this game's race is loaded as well: a host that pauses sends no other.
    if (const auto *of = frame.find("recording"); of && of->is_object() && (*of)["stage"].is_int())
        host_at_ = (*of)["stage"].as_int();
    unsigned cars = car_count(p, sim);
    if (!cars)
        return refuse("no race session on this game");
    if (!frame["car_count"].is_int() || frame["car_count"].as_int() != int64_t(cars))
        return refuse("the frame's car count is not this session's (" + std::to_string(cars) + ")");
    const auto *rec = frame.find("recording");
    if (!rec || !rec->is_object())
        return refuse("the frame has no recording (the host's core is older, or its recording does not read)");
    const auto *list = rec->find("seconds"), *stage = rec->find("stage");
    if (!(*rec)["v"].is_int() || (*rec)["v"].as_int() != WIRE_VERSION)
        return refuse("the frame's recording is of another version of the launcher's core");
    if (!(*rec)["build"].is_string() || (*rec)["build"].as_string() != build_)
        return refuse("the host's game is another version (" +
                      ((*rec)["build"].is_string() ? std::string((*rec)["build"].as_string()) : "not named") + ", this one is " +
                      build_ + ")");
    auto track = read_track(p, sim);
    if (!track)
        return refuse("this session's track does not read");
    if (!(*rec)["track"].is_int() || (*rec)["track"].as_int() != int64_t(track->id))
        return refuse("the host is on another track than this game (" + std::to_string(track->id) + ")");
    if (!(*rec)["segments"].is_int() || (*rec)["segments"].as_int() != int64_t(track->segments))
        return refuse("the host's track is laid out differently from this game's");
    float clock = 0;
    if (!list || !list->if_array() || list->if_array()->empty() || list->if_array()->size() > FRAME_SECONDS || !stage ||
        !(stage->is_null() || stage->is_int()) || !number(rec->find("clock"), &clock))
        return refuse("the frame's recording is not laid out as expected");
    auto times = frame_times(frame, cars);
    if (!times)
        return refuse("the frame's lap times are missing or out of range");
    std::vector<Second> seconds;
    for (const auto &e : *list->if_array()) {
        std::string bytes;
        if (!e["data"].is_string() || !ws::unbase64(e["data"].as_string(), &bytes))
            return refuse("a second of the host's recording is not base64");
        auto s = decode(bytes, cars, why);
        if (!s)
            return std::nullopt;
        if (const auto *w = e.find("weather")) {
            std::array<uint8_t, WEATHER_STRIDE> weather;
            if (!w->is_string() || !ws::unbase64(w->as_string(), &bytes) || bytes.size() != weather.size())
                return refuse("the weather of a second of the host's recording is not laid out as expected");
            std::copy(bytes.begin(), bytes.end(), weather.begin());
            if (!sane(weather, WEATHER_FLOATS) || weather[WEATHER_STATE] > MAX_WEATHER_STATE)
                return refuse("the weather of a second of the host's recording is out of range");
            s->weather = weather;
        }
        if (std::string off = misfit(*s, *track); !off.empty())
            return refuse(off);
        if (!seconds.empty() && s->number <= seconds.back().number)
            return refuse("the frame's seconds are not in order");
        seconds.push_back(std::move(*s));
    }
    std::optional<int64_t> now = stage->is_int() ? std::optional(stage->as_int()) : std::nullopt;
    unsigned first = seconds.front().number, last = seconds.back().number;
    // Seconds that start over are a new session of the host's. Its stage is polled, so it may change a little after.
    bool moved = now && host_stage_ && *now != *host_stage_, goes_on = last >= newest_ && first <= newest_ + FRAME_SECONDS;
    if (last + MAX_BEHIND < newest_ || (moved && !goes_on)) {
        buffer_.clear();
        newest_ = written_ = 0;
        jumped_.reset();
        moves_++;
        under_way_ = skip_ = false;
        next_ = attached();
        stand_.reset();
        rates_.clear();
        states_.clear();
    }
    if (now)
        host_stage_ = now;
    host_state_ = frame["session_type"].is_int() ? std::optional(frame["session_type"].as_int()) : std::nullopt;
    host_races_ = !skip_ && now && race_stage(*now) && host_state_ == STATE_RACES;
    newest_ = std::max(newest_, last);
    if (host_state_ == STATE_RACES || host_state_ == STATE_LIGHTS)
        states_[last] = static_cast<uint8_t>(*host_state_);
    // 0 is a pause, which is this game's own affair.
    if (float rate = 0; number(rec->find("rate"), &rate) && rate > 0 && rate <= MAX_HOST_RATE)
        host_rate_ = rate;
    if (host_rate_ > 0)
        for (const auto &s : seconds)
            rates_.try_emplace(s.number, host_rate_);
    Taken t;
    for (auto &s : seconds) {
        unsigned n = s.number;
        if (skip_ || n <= written_ || buffer_.count(n))
            continue;
        for (const Car &c : s.cars)
            under_way_ = under_way_ || (c.lap >= 0 && c.lap_distance > START_METRES);
        buffer_[n] = {std::move(s), *times, clock};
        t.seconds++;
    }
    while (buffer_.size() > MAX_BUFFERED)
        buffer_.erase(buffer_.begin());
    t.cars = cars;
    t.buffered = static_cast<unsigned>(buffer_.size());
    t.second = written_;
    t.attached = attached();
    return t;
}

void Puppet::set_on(bool on, End end)
{
    if (on) {
        skip_ = false;
        again_ = true;
    } else {
        end_ = end;
        ended_ = true;
    }
    on_ = on;
}

bool Puppet::ready(std::optional<int64_t> stage) const
{
    if (buffer_.empty() || (host_stage_ && stage && *host_stage_ != *stage))
        return false;
    auto known = host_stage_ ? host_stage_ : stage;
    return under_way_ || (known && !race_stage(*known));
}

bool Puppet::can_start(Platform &p, uintptr_t sim, std::optional<int64_t> stage) const
{
    // The session's own first step comes before its first tick, while its cars are still being set up.
    return on_ && !attached_ && !quiet() && sim && sim == ticked_ && ready(stage) && idle(p, sim) &&
           session_problem(p, sim, rate_at_).empty();
}

bool Puppet::step(Platform &p, uintptr_t sim, std::optional<int64_t> stage)
{
    if (replaced(p, sim))
        drop("the game started another session");
    if (quiet())
        return !attached_;
    own_race_ = on_ && stage && race_stage(*stage) && host_at_ == stage ? sim : 0;
    if (!attached_) {
        if (!can_start(p, sim, stage))
            return true;
        write_buffered(p, sim);
        // Nothing of the host's went in, so the guest's own race goes on.
        return !attached_;
    }
    if (finish_ != Finish::none)
        return false;
    // What came before an end still goes in. Seconds of the host's next session wait for this game's.
    if (!next_ && idle(p, sim))
        write_buffered(p, sim);
    return false;
}

float Puppet::rate(Platform &p, uintptr_t sim) const
{
    float rate = 1;
    if (!rate_at_ || !p.get(sim + rate_at_, &rate) || !std::isfinite(rate))
        rate = 1;
    return std::clamp(std::max(rate, played_), 1.0f, MAX_RATE);
}

float Puppet::played_at(float clock) const
{
    // A second carries the rate it began with, so a change shows in the next one's.
    const auto n = static_cast<unsigned>(std::max(clock, 0.0f)) + 1;
    float rate = 0;
    for (unsigned at : {n, n + 1})
        if (auto it = rates_.find(at); it != rates_.end())
            rate = std::max(rate, it->second);
    return rate > 0 ? rate : host_rate_;
}

float Puppet::most_late(float rate) { return std::max(LATE_LEAST, LATE + LATE_REAL * rate); }

unsigned Puppet::lands_behind(float rate) { return 1 + static_cast<unsigned>(std::ceil(AHEAD_REAL * rate)); }

float Puppet::advance(Platform &p, uintptr_t sim, float delta)
{
    if (ended_.exchange(false)) {
        stand_.reset();
        host_at_.reset();
    }
    played_ = 0;
    float clock = 0, game = 0;
    if (replays_)
        return delta;
    if (waits_at_lights(p, sim))
        return 0;
    // Before its lights the race goes on: the host may wait for this game to get there.
    if (uint8_t state = 0; !attached_ && on_ && frees_ && !quiet() && stand_ && own_race_ == sim &&
                           p.get(sim + sim::SESSION_TYPE, &state) && state == STATE_RACES && p.get(sim + CLOCK, &clock) &&
                           std::isfinite(clock))
        return std::min(delta, std::max(*stand_ - clock, 0.0f));
    if (!attached_ || attached_ != sim || quiet() || finish_ != Finish::none || next_ || !p.get(sim + CLOCK, &clock) ||
        !std::isfinite(clock))
        return delta;
    if (stand_ && clock >= *stand_) {
        const float past = clock - *stand_;
        // Behind the furthest its clock has been the game takes the picture for a replay, and its panels show every car as
        // out on the road (rva 0x21f2d70).
        float top = 0;
        if (past <= MAX_BACK_REAL * std::max(1.0f, played_at(clock)) && (past <= 0 || p.put(sim + CLOCK, *stand_)) &&
            p.get(sim + CLOCK_MAX, &top) && top > *stand_)
            p.put(sim + CLOCK_MAX, *stand_);
        return 0;
    }
    if (!rate_at_ || !p.get(sim + rate_at_, &game) || !std::isfinite(game) || !(game > 0) || !(delta > 0))
        return delta;
    rates_.erase(rates_.begin(), rates_.lower_bound(static_cast<unsigned>(std::max(clock, 0.0f))));
    float rate = played_at(clock);
    if (!(rate > 0))
        rate = game;
    const float trails = float(newest_) - clock, most = TRAILS + TRAILS_REAL * rate;
    if (trails > most)
        rate *= 1 + std::min(1.0f, (trails - most) / most);
    if (near_ && (stand_ || host_state_ == STATE_OVER)) {
        const float left = (stand_ ? *stand_ : float(newest_)) - clock, own = std::max(played_at(clock), 1.0f);
        hurries_ = left > (hurries_ ? NEARLY_REAL : HURRY_REAL) * own;
        if (hurries_)
            rate = std::max(rate, HURRY * left);
        else if (left > NEARLY_REAL * own)
            rate = std::max(rate, 2 * own);
    } else {
        hurries_ = false;
    }
    played_ = rate;
    const float step = delta / game * rate;
    return stand_ ? std::min(step, *stand_ - clock) : step;
}

void Puppet::show_state(Platform &p, uintptr_t sim)
{
    float clock = 0;
    uint8_t state = 0;
    if (!follow_state_ || state_failed_ || !attached_ || attached_ != sim || quiet() || finish_ != Finish::none || next_ ||
        replays_ || states_.empty() || !p.get(sim + CLOCK, &clock) || !std::isfinite(clock) ||
        !p.get(sim + sim::SESSION_TYPE, &state) || (state != STATE_RACES && state != STATE_LIGHTS))
        return;
    // A second is sent as it ends, so its state holds from the one before it on.
    auto after = states_.upper_bound(static_cast<unsigned>(std::max(clock, 0.0f)) + 1);
    if (after == states_.begin())
        return;
    const auto now = std::prev(after);
    states_.erase(states_.begin(), now);
    if (now->second == state || p.put(sim + sim::SESSION_TYPE, now->second))
        return;
    state_failed_ = true;
    problem_ = "the state of the host's session does not write";
}

void Puppet::hold_start(bool on, bool renews)
{
    hold_renewed_ms_ = on && renews ? now_ms() : 0;
    hold_start_ = on;
}

bool Puppet::waits_at_lights(Platform &p, uintptr_t sim)
{
    uint8_t state = 0;
    if (attached_ || !p.get(sim + sim::SESSION_TYPE, &state) || state != STATE_LIGHTS) {
        start_over_ = false;
        start_since_ms_ = 0;
        return false;
    }
    // Told to go on, it can be told to wait again, as with stand().
    const bool asked = hold_start_ && on_ && !quiet();
    if (start_over_ || (!asked && !start_since_ms_))
        return false;
    const int64_t now = now_ms(), renewed = hold_renewed_ms_;
    const bool runs = host_races_ || (!buffer_.empty() && buffer_.rbegin()->first >= HOLD_START_SECONDS);
    const char *why = !asked                                                      ? "it was told to"
                      : runs                                                      ? "the host's race runs"
                      : renewed && now - renewed >= HOLD_RENEW_MS                 ? "its launcher no longer asks for it"
                      : start_since_ms_ && now - start_since_ms_ >= HOLD_START_MS ? "the host took too long"
                                                                                  : nullptr;
    if (!why) {
        if (!start_since_ms_) {
            start_since_ms_ = now;
            problem_ = "this game's start waits at the lights";
        }
        return true;
    }
    if (start_since_ms_)
        problem_ = std::string("this game's start goes on: ") + why;
    start_over_ = asked;
    start_since_ms_ = 0;
    return false;
}

bool Puppet::stands(Platform &p) const
{
    float clock = 0;
    return stand_ && attached_ && p.get(attached_ + CLOCK, &clock) && clock >= *stand_ - STANDS_WITHIN;
}

bool Puppet::spent(Platform &p) const
{
    float clock = 0, last = 0;
    return attached_ && (buffer_.empty() || quiet() || finish_ != Finish::none || next_) && p.get(attached_ + CLOCK, &clock) &&
           p.get(attached_ + PUBLISHED, &last) && clock >= last - LAST_FRAME - STANDS_WITHIN;
}

bool Puppet::ahead(Platform &p, uintptr_t sim) const
{
    float clock = 0;
    return p.get(sim + CLOCK, &clock) && float(written_) >= clock + AHEAD + AHEAD_REAL * rate(p, sim);
}

void Puppet::top_up(Platform &p, uintptr_t sim)
{
    if (attached_ && attached_ == sim && !replaced(p, sim) && !quiet() && finish_ == Finish::none && !next_ && !buffer_.empty() &&
        !ahead(p, sim) && idle(p, sim))
        write_buffered(p, sim);
}

void Puppet::write_buffered(Platform &p, uintptr_t sim)
{
    if (buffer_.empty())
        return;
    const bool keeps = near_;
    const float fast = std::clamp(std::max(rate(p, sim), host_rate_), 1.0f, MAX_RATE),
                most = keeps ? most_late(fast) : FAR_SECONDS * fast;
    float clock = 0;
    const bool jumps = attached_ && (keeps ? p.get(sim + CLOCK, &clock) && float(newest_) - clock > most
                                           : buffer_.size() > static_cast<unsigned>(most));
    // With all of them in at once the next ones would pile up for as long as these play, so a guest that fell behind once
    // would get its race in lumps from then on, and the standing and the lap times, which are those of the last one
    // written, would run ahead of the cars. The first ones and a jump go in whole.
    bool paced = attached_ != 0;
    // The second a jump lands on. The one before it goes in as well: what the game shows at the start of a second besides
    // the cars' places is that one's, and a host can stand right there.
    std::optional<unsigned> lands;
    if (jumps && keeps) {
        const unsigned last = std::prev(buffer_.end())->first, back = lands_behind(fast);
        lands = buffer_.lower_bound(last - std::min(last, back - 1))->first;
        buffer_.erase(buffer_.begin(), buffer_.lower_bound(*lands - std::min(*lands, 1u)));
        paced = false;
    } else if (jumps || (!attached_ && buffer_.size() > MAX_BEHIND)) {
        buffer_.erase(buffer_.begin(), std::prev(buffer_.end(), 2));
        paced = false;
    }
    if (jumps && written_ && buffer_.begin()->first > written_ + 1)
        jumped_ = {jumped_ ? jumped_->first : written_, buffer_.begin()->first};
    while (!buffer_.empty()) {
        auto b = std::move(buffer_.begin()->second);
        buffer_.erase(buffer_.begin());
        std::string why = write(p, sim, b, lands ? 0 : static_cast<unsigned>(most));
        if (lands && why.empty() && b.second.number >= *lands)
            lands.reset();
        if (!why.empty() && why != last_reason_)
            problem_ = "second " + std::to_string(b.second.number) + " of the host's race was not written: " + why;
        last_reason_ = std::move(why);
        if (paced && last_reason_.empty() && ahead(p, sim))
            break;
    }
}

float Puppet::rate_wanted() const
{
    return attached_ && !quiet() && finish_ == Finish::none && host_rate_ != rate_ ? host_rate_ : 0;
}

std::optional<std::pair<unsigned, unsigned>> Puppet::jumped()
{
    return jumped_ && written_ >= jumped_->second ? std::exchange(jumped_, {}) : std::nullopt;
}

std::string Puppet::problem() { return std::exchange(problem_, {}); }

void Puppet::attach(uintptr_t sim, unsigned stands)
{
    if (!attached_)
        again_ = false;
    attached_ = sim;
    stands_ = stands;
}

bool Puppet::replaced(Platform &p, uintptr_t sim) const
{
    return attached_ && (attached_ != sim || published(p, sim) != stands_);
}

void Puppet::drop(const char *why)
{
    drops_++;
    attached_ = ticked_ = 0;
    stands_ = written_ = 0;
    jumped_.reset();
    finish_ = Finish::none;
    rate_ = 0;
    last_poses_.clear();
    times_.clear();
    damage_shown_.clear();
    damage_host_.clear();
    damage_out_.clear();
    damage_lines_ = 0;
    dropped_ = why;
    state_failed_ = false;
    if (std::exchange(next_, false))
        return;
    buffer_.clear();
    states_.clear();
    under_way_ = host_races_ = false;
    skip_ = true;
}

void Puppet::left()
{
    if (!attached_)
        return;
    bool wanted = again_ || next_;
    drop("the game left the race weekend");
    if (!wanted)
        on_ = false;
}

void Puppet::ticked(Platform &p, uintptr_t sim)
{
    if (replaced(p, sim)) {
        bool same = attached_ == sim;
        drop("the game started another session");
        if (same)
            return;
    }
    ticked_ = sim;
    show_state(p, sim);
    if (on_ || attached_)
        return;
    buffer_.clear();
    under_way_ = false;
}

Puppet::Feed Puppet::feed() const
{
    Feed f;
    f.second = written_;
    f.host_state = host_state_;
    if (barred() && finish_ == Finish::none) {
        f.state = attached_ ? "failed" : !on_ ? "off" : skip_ ? "dropped" : "failed";
        f.why = barred_.c_str();
        return f;
    }
    if (!attached_) {
        f.state = skip_ ? "dropped" : on_ ? "waiting" : "off";
        f.why = skip_ ? dropped_ : "";
        return f;
    }
    if (finish_ == Finish::ending) {
        f.state = "ending";
        f.why = "the host's result is in, and the game is to end the session";
    } else if (finish_ == Finish::ended) {
        f.state = "ended";
        f.why = "the game ended the session with the host's result";
    } else if (finish_ == Finish::failed) {
        f.state = "failed";
        f.why = "the game did not end the session";
    } else if (next_) {
        f.state = "holding";
        f.why = "the host is in its next session";
    } else if (host_state_ == STATE_OVER && buffer_.empty()) {
        f.state = "finished";
        f.why = "the host's session is over";
    } else if (on_) {
        f.state = "showing";
    } else {
        f.state = "holding";
        f.why = end_ == End::closed ? "the connection that began it closed" : "it was ended";
    }
    return f;
}

std::string Puppet::write(Platform &p, uintptr_t sim, const Buffered &b, unsigned behind)
{
    const Second &s = b.second;
    const auto cars = static_cast<unsigned>(s.cars.size());
    unsigned before = published(p, sim), n = s.number;
    Ring ring;
    if (cars != car_count(p, sim) || !layout_problem(p, sim).empty() || !read_ring(p, sim, &ring))
        return "the sim is not laid out as expected";
    if (auto track = read_track(p, sim); !track)
        return "the track does not read";
    else if (std::string off = misfit(s, *track); !off.empty())
        return off;
    // Everything is read, checked and laid out first; the writes come last, the published second at the very end.
    Writes out;
    const auto count = static_cast<unsigned>(ring.count);

    std::vector<std::vector<uint16_t>> index(cars);
    for (unsigned i = 0; i < cars; i++) {
        Records r;
        std::array<uint8_t, RECORD_SIZE> last{};
        if (!read_records(p, sim, i, &r) || (r.num && !p.get(r.data + (r.num - 1) * RECORD_SIZE, &last)))
            return "a car's records do not read";
        int32_t num = r.num;
        std::vector<uint8_t> fresh;
        for (const auto &record : s.cars[i].records) {
            if (!num || record != last) {
                fresh.insert(fresh.end(), record.begin(), record.end());
                last = record;
                num++;
            }
            index[i].push_back(static_cast<uint16_t>(num - 1));
        }
        if (num > MAX_RECORDS)
            return "a car has too many records";
        if (num > r.max) {
            uintptr_t at = sim + RECORDS + i * 0x10, ret = 0;
            if (!grow_ || !p.call(grow_, at, static_cast<uintptr_t>(num + num / 2 + 16), 0, &ret) ||
                !read_records(p, sim, i, &r) || num > r.max)
                return "a car's records could not grow";
        }
        if (!fresh.empty()) {
            out.emplace_back(r.data + static_cast<uintptr_t>(r.num) * RECORD_SIZE, std::move(fresh));
            out.emplace_back(sim + RECORDS + i * 0x10 + 8, bytes_of(num));
        }
    }

    bool follows = written_ && before == written_ && last_poses_.size() == cars && n > before;
    unsigned gap = n > before + 1 ? n - before - 1 : 0;
    if (!follows && !gap)
        gap = 1;
    gap = std::min(gap, n);
    std::array<uint8_t, FRAME_STRIDE> frame;
    std::array<uint8_t, 8> footer;
    unsigned model = ((before ? before * FPS : 1) - 1) % count;
    if (!p.get(ring.frames + static_cast<uintptr_t>(model) * FRAME_STRIDE + SLOTS * POSE_STRIDE, &footer))
        return "the last pose frame does not read";
    if (load<int32_t>(footer.data()) < int32_t(cars) || load<int32_t>(footer.data()) > int32_t(SLOTS) ||
        load<int32_t>(footer.data() + 4) != int32_t(SLOTS))
        return "the last pose frame is not laid out as expected";
    auto lay = [&](unsigned at, const std::vector<Pose> &poses, const Pose *safety) {
        uintptr_t slot = at % count;
        if (!p.get(ring.frames + slot * FRAME_STRIDE, &frame))
            return false;
        for (unsigned i = 0; i < cars; i++)
            write_pose(frame.data() + i * POSE_STRIDE, poses[i], index[i][poses[i].record]);
        std::copy(footer.begin(), footer.end(), frame.begin() + SLOTS * POSE_STRIDE);
        out.emplace_back(ring.frames + slot * FRAME_STRIDE, std::vector<uint8_t>(frame.begin(), frame.end()));
        if (safety && ring.safety) {
            std::array<uint8_t, POSE_STRIDE> entry;
            if (!p.get(ring.safety + slot * POSE_STRIDE, &entry))
                return false;
            write_pose(entry.data(), *safety, load<uint16_t>(entry.data() + POSE_RECORD));
            out.emplace_back(ring.safety + slot * POSE_STRIDE, std::vector<uint8_t>(entry.begin(), entry.end()));
        }
        return true;
    };
    const Pose *first_safety = s.safety.empty() ? nullptr : s.safety.data();
    unsigned drawn = std::min({gap, n - 1, MAX_GAP_POSES, count / FPS - 1});
    for (unsigned k = 0; k < drawn * FPS; k++) {
        std::vector<Pose> poses = s.poses.front();
        if (follows && gap <= MAX_JOINED_GAP)
            for (unsigned i = 0; i < cars; i++) {
                Pose from = last_poses_[i];
                from.record = 0;
                poses[i] = between(from, s.poses.front()[i], float(k + 1) / float(drawn * FPS + 1));
            }
        if (!lay((n - 1 - drawn) * FPS + k, poses, first_safety))
            return "a pose frame does not read";
    }
    for (unsigned f = 0, key = 0; f < FPS; f++) {
        while (key + 2 < s.frames.size() && f >= s.frames[key + 1])
            key++;
        float t = float(f - s.frames[key]) / float(s.frames[key + 1] - s.frames[key]);
        const auto &a = s.poses[key], &c = s.poses[key + 1];
        std::vector<Pose> poses(cars);
        for (unsigned i = 0; i < cars; i++)
            poses[i] = t >= 1 ? c[i] : between(a[i], c[i], t);
        std::optional<Pose> safety;
        if (first_safety)
            safety = between(s.safety[key], s.safety[key + 1], t);
        if (!lay((n - 1) * FPS + f, poses, safety ? &*safety : nullptr))
            return "a pose frame does not read";
    }

    // The first second, which the session starts with, is there in any sim laid out as expected.
    const bool weather = s.weather && has_weather(p, sim, 0);
    for (unsigned second = n - gap; second <= n; second++) {
        std::vector<uint8_t> row(ROW_SECOND);
        if (!p.read(sim + ROWS + second * ROW_SECOND, row.data(), row.size()))
            return "a row of cars does not read";
        for (unsigned i = 0; i < cars; i++)
            std::copy(s.cars[i].row.begin(), s.cars[i].row.end(), row.begin() + i * ROW_STRIDE);
        store(row.data() + SLOTS * ROW_STRIDE, int32_t(SLOTS));
        store(row.data() + SLOTS * ROW_STRIDE + 4, int32_t(SLOTS));
        out.emplace_back(sim + ROWS + second * ROW_SECOND, std::move(row));
        out.emplace_back(sim + TIMELINE + second * TIMELINE_STRIDE, bytes_of(s.timeline));
        if (weather)
            out.emplace_back(sim + WEATHER + second * WEATHER_STRIDE, bytes_of(*s.weather));
    }

    int32_t tyre_rows = 0;
    if (!p.get(sim + TYRE_ROW_NUM, &tyre_rows))
        return "the tyre rows do not read";
    for (const auto &[id, row] : s.tyre_rows) {
        out.emplace_back(sim + TYRE_ROWS + id * TYRE_ROW_SIZE, bytes_of(row));
        tyre_rows = std::max(tyre_rows, int32_t(id) + 1);
    }
    out.emplace_back(sim + TYRE_ROW_NUM, bytes_of(tyre_rows));

    // The race order, when the host's places are one for each car and this game's list has the same cars in front.
    std::vector<uint8_t> order(cars, 0xff);
    std::vector<uint8_t> cars_at;
    int32_t ordered = 0;
    int32_t running = 0;
    bool runs_known = true;
    bool whole = p.get(sim + ORDER_NUM, &ordered);
    for (unsigned i = 0; i < cars; i++) {
        unsigned place = place_of(s.cars[i]);
        whole = whole && place < cars && order[place] == 0xff;
        if (whole)
            order[place] = static_cast<uint8_t>(i);
        uintptr_t block = car_block(sim, i);
        out.emplace_back(block + CAR_PLACE, bytes_of(static_cast<uint8_t>(place)));
        out.emplace_back(block + CAR_LAP, bytes_of(s.cars[i].lap));
        out.emplace_back(block + CAR_RACE_TIME, bytes_of(s.cars[i].race_time));
        const auto &run = s.cars[i].run;
        runs_known = runs_known && run[0] != UNKNOWN_RUN;
        running += run[0] <= 1;
        if (run[0] != UNKNOWN_RUN)
            out.emplace_back(block + CAR_RUN, bytes_of(run));
        if (tyres_ && !tyres_left_)
            out.emplace_back(block + CAR_TYRE_TYPE, bytes_of(tyre_type_of(s.cars[i])));
    }
    if (whole && takes_part(p, sim, order, ordered)) {
        for (uint8_t car : order)
            for (uint8_t byte : bytes_of(car_block(sim, car)))
                cars_at.push_back(byte);
        out.emplace_back(sim + ORDER, std::vector<uint8_t>(order.begin(), order.begin() + ordered));
        out.emplace_back(sim + ORDER_CARS, std::move(cars_at));
    }

    if (runs_known)
        out.emplace_back(sim + RUNNING, bytes_of(running));
    // The game's commit copies the session's flags into the timeline.
    out.emplace_back(sim + sim::FLAGS, bytes_of(load<uint32_t>(s.timeline.data())));

    out.emplace_back(sim + ROW_NUM, bytes_of(int32_t(n + 1)));
    out.emplace_back(sim + TIMELINE_NUM, bytes_of(int32_t(n + 1)));
    if (weather)
        out.emplace_back(sim + WEATHER_NUM, bytes_of(int32_t(n + 1)));
    float clock = 0;
    if (!p.get(sim + CLOCK, &clock))
        return "the playback clock does not read";
    if (!(clock > float(n) - 1 - float(behind) && clock < float(n)) || !written_) {
        std::array<float, 2> now = {float(n) - 1, float(n) - 1};
        out.emplace_back(sim + CLOCK, bytes_of(now));
    }

    // Every target must read before the first is written, so an array that is not all there leaves the sim as it was.
    std::vector<uint8_t> probe;
    for (const auto &[at, bytes] : out) {
        probe.resize(bytes.size());
        if (!p.read(at, probe.data(), probe.size()))
            return "a target does not read";
    }
    // From the first write on the recording is the host's, so the sim is held even when a later one fails.
    attach(sim, before);
    for (const auto &[at, bytes] : out)
        if (!p.write(at, bytes.data(), bytes.size()))
            return "a target did not take the write";
    if (!p.put(sim + PUBLISHED, float(n)))
        return "the published second did not take the write";
    attach(sim, n);
    p.put(sim + NEXT, float(n));
    written_ = n;
    last_poses_ = s.poses.back();
    times_ = b.times;
    times_clock_ = b.clock;
    return {};
}

Status Puppet::finish(Platform &p, uintptr_t sim, uintptr_t weekend, std::optional<int64_t> stage, int64_t host_stage,
                      const std::vector<Result> &cars, int64_t now_ms)
{
    if (barred())
        return Status::unavailable(barred_);
    if (held_)
        return Status::busy("this game's session is not settled");
    if (!on_)
        return Status::refused("race.puppet finish needs race.puppet begin first");
    if (finish_ != Finish::none && !replaced(p, sim))
        return Status::refused("this session was finished already");
    if (!weekend || !sim || sim != ticked_ || replaced(p, sim))
        return Status::refused("no session runs on this game");
    if (!stage || *stage != host_stage)
        return Status::refused("this game is in stage " + (stage ? std::to_string(*stage) : "none") +
                               ", the host's result is of " + std::to_string(host_stage));
    uintptr_t own = 0;
    uint8_t state = 0, phase = 0, waits = 0, end = 0, session = 0, over = 0;
    if (!p.get(weekend + WEEKEND_SIM, &own) || own != sim || !p.get(weekend + WEEKEND_STATE, &state) ||
        !p.get(weekend + WEEKEND_PHASE, &phase) || !p.get(weekend + WEEKEND_WAITS, &waits) ||
        !p.get(weekend + WEEKEND_END, &end) || !p.get(weekend + WEEKEND_SESSION, &session) ||
        !p.get(sim + sim::SESSION_TYPE, &over))
        return Status::refused("the race weekend does not read");
    if (end || over == STATE_OVER)
        return Status::refused("this session is ending already");
    if (state != STATE_RUNS || phase != PHASE_RUNS || session != SESSION_RUNS)
        return Status::refused("this game's session is not running");
    if (waits || !idle(p, sim))
        return Status::busy("the game is computing");
    if (next_)
        return Status::refused("the host is in its next session");
    if (!buffer_.empty() && (attached_ || ready(stage)))
        return Status::busy("the host's last seconds are not in yet");

    const unsigned count = car_count(p, sim);
    int32_t ordered = 0;
    const bool timed = qualifying_stage(host_stage);
    if (!count || cars.size() != count || !session_problem(p, sim, rate_at_).empty() || !p.get(sim + ORDER_NUM, &ordered) ||
        (ordered != int32_t(count) && !timed))
        return Status::refused("the result is not of this session's cars (" + std::to_string(count) + ", " +
                               std::to_string(ordered) + " take part)");
    std::vector<uint8_t> order(count, 0xff);
    for (unsigned i = 0; i < count; i++) {
        unsigned place = cars[i].place;
        if (place < 1 || place > count || order[place - 1] != 0xff)
            return Status::refused("the result's places are not one for each car");
        if (!(cars[i].best_lap >= 0 && cars[i].best_lap <= MAX_BEST_LAP))
            return Status::refused("a best lap of the result is out of range");
        order[place - 1] = static_cast<uint8_t>(i);
    }
    if (!takes_part(p, sim, order, ordered))
        return Status::refused("the first " + std::to_string(ordered) + " of the result are not the cars that take part");
    auto ms_of = [&](unsigned car) { return static_cast<uint32_t>(std::lround(cars[car].best_lap * 1000)); };
    std::vector<uint8_t> cars_at;
    Writes out;
    for (unsigned at = 0; at < count; at++) {
        unsigned car = order[at];
        // The game sorts by the time, those without one last; its result cannot be made another order.
        if (timed && at && ms_of(car) - 1 < ms_of(order[at - 1]) - 1)
            return Status::refused("the result's places do not follow its best laps");
        for (uint8_t byte : bytes_of(car_block(sim, car)))
            cars_at.push_back(byte);
        out.emplace_back(car_block(sim, car) + CAR_PLACE, bytes_of(static_cast<uint8_t>(at)));
    }
    out.emplace_back(sim + ORDER, std::vector<uint8_t>(order.begin(), order.begin() + ordered));
    out.emplace_back(sim + ORDER_CARS, std::move(cars_at));
    out.emplace_back(sim + CLASSIFIED_NUM, bytes_of(int32_t(0)));
    for (unsigned at = 0; timed && at < count; at++) {
        unsigned car = order[at];
        uintptr_t laps = sim + LAP_STORE + car * LAP_STORE_STRIDE + LAPS;
        Records list;
        if (!p.get(laps, &list) || list.num < 0 || list.num > list.max || list.max > MAX_CAPACITY || (list.max && !list.data))
            return Status::refused("the lap times do not read");
        const uint32_t ms = ms_of(car);
        if (ms && !list.max) {
            // The game's resize makes room for the count it finds in the array.
            uintptr_t ret = 0;
            bool grown = grow_laps_ && p.put(laps + 8, int32_t(1)) && p.call(grow_laps_, laps, 0, 0, &ret);
            p.put(laps + 8, int32_t(0));
            if (!grown || !p.get(laps, &list) || list.max < 1 || !list.data)
                return Status::refused("the lap times could not grow");
        }
        if (ms) {
            std::vector<uint8_t> lap(LAP_SIZE);
            // Before any clock, and in the host's order where two times are the same.
            store(lap.data(), float(at) - float(2 * SLOTS));
            store(lap.data() + 4, ms);
            lap[8] = static_cast<uint8_t>(car);
            out.emplace_back(list.data, std::move(lap));
        }
        out.emplace_back(laps + 8, bytes_of(int32_t(ms ? 1 : 0)));
    }
    std::vector<uint8_t> probe;
    for (const auto &[at, bytes] : out) {
        probe.resize(bytes.size());
        if (!p.read(at, probe.data(), probe.size()))
            return Status::refused("the result's place in the game does not read");
    }
    // From here on this sim never computes again, whether or not it has shown a second.
    buffer_.clear();
    attach(sim, published(p, sim));
    finish_ = Finish::failed;
    for (const auto &[at, bytes] : out)
        if (!p.write(at, bytes.data(), bytes.size()))
            return Status::failed("the result did not take a write");
    if (!p.put(sim + sim::SESSION_TYPE, static_cast<uint8_t>(STATE_OVER)))
        return Status::failed("the session's state did not take the write");
    state_before_ = over;
    finish_weekend_ = weekend;
    finish_ms_ = now_ms;
    finish_ = Finish::ending;
    stand_.reset();
    return Status::good();
}

void Puppet::follow_finish(Platform &p, uintptr_t weekend, int64_t now_ms)
{
    if (finish_ != Finish::ending)
        return;
    uint8_t end = 0;
    if (weekend != finish_weekend_ || !p.get(weekend + WEEKEND_END, &end) || end) {
        finish_ = Finish::ended;
        return;
    }
    if (now_ms - finish_ms_ < FINISH_MS)
        return;
    // The room falls back now, so the game must not end the session later on its own.
    if (uintptr_t own = 0; p.get(weekend + WEEKEND_SIM, &own) && own == attached_ && !replaced(p, attached_))
        p.put(attached_ + sim::SESSION_TYPE, state_before_);
    finish_ = Finish::failed;
}

std::string Puppet::car_updated(Platform &p, uintptr_t actor)
{
    using namespace cardata;
    uint8_t car = 0;
    uintptr_t own = 0;
    if (!attached_ || quiet() || times_.empty() || !p.get(actor + ACTOR_SIM_ID, &car) || car >= times_.size() ||
        !p.get(attached_ + CAR_ACTORS + car * 8, &own) || own != actor)
        return {};
    const Times &t = times_[car];
    float clock = 0;
    p.get(attached_ + CLOCK, &clock);
    uintptr_t data = actor + CAR_DATA;
    p.put(data + BEST_LAP, t.best);
    p.put(data + LAST_LAP, t.last);
    p.put(data + CURRENT_LAP, t.current > 0 && clock > times_clock_ ? t.current + clock - times_clock_ : t.current);
    for (size_t i = 0; i < 3; i++) {
        p.put(data + SECTOR_TIMES + i * SECTOR_STRIDE, t.sector[i]);
        p.put(data + SECTOR_TIMES + i * SECTOR_STRIDE + SECTOR_STATE, t.sector_state[i]);
    }
    p.put(data + DISQUALIFIED, static_cast<uint8_t>(t.disqualified ? 1 : 0));

    // Once the room lets go, the game's own value stands again.
    uint8_t before = 0;
    if (!on_ || !t.damage || !p.get(data + DAMAGE, &before)) {
        damage_shown_.erase(car);
        return {};
    }
    if (const auto shown = damage_shown_.find(car); shown != damage_shown_.end())
        before = shown->second;
    uint8_t state = *t.damage;
    const bool out = state > MAX_SHOWN_DAMAGE;
    if (out) {
        const auto last = damage_host_.find(car);
        state = last != damage_host_.end() && last->second ? last->second : DAMAGE_FOR_OUT;
    }
    if (!p.put(data + DAMAGE, state))
        return {};
    damage_shown_[car] = state;
    const std::string line = "race.puppet: car " + std::to_string(car);
    if (!out)
        damage_host_[car] = state;
    else if (damage_out_.insert(car).second)
        return line + ": host reports state " + std::to_string(*t.damage) + ", shown as " + std::to_string(state);
    if (before == state || damage_lines_ >= MAX_DAMAGE_LINES)
        return {};
    damage_lines_++;
    return line + " fault state " + std::to_string(before) + " -> " + std::to_string(state) + ", the host's" +
           (damage_lines_ == MAX_DAMAGE_LINES ? "; no more of these in this session" : "");
}

} // namespace f1m::recording
