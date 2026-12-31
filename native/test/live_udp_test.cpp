// Host unit test for the live state's UDP source (core/live/live_udp.hpp): the session clock, lap count, pit window,
// per-car DRS, pit limiter, FIA flag, driver status, pit timing and identity decoded from the game's UDP packets and
// merged into a snapshot without overwriting the memory read, the race control messages it queues, the broadcast
// moments the race control tracker fires from them, and the SDK reads in swofty/live.hpp.
#include "core/live/live_hud.hpp"
#include "core/live/live_udp.hpp"
#include "core/live/race_control.hpp"

#include <swofty/fake_live.hpp>

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <memory>
#include <string>
#include <vector>

namespace lv = swofty_core::live;
namespace udp = swofty_core::live::udp;
namespace rcl = swofty_core::live::race_control;
namespace rc = swofty::race_control;

static int fails;

static void expect(bool ok, const std::string &what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    fails += !ok;
}

using Bytes = std::vector<uint8_t>;

static void put16(Bytes &b, size_t at, unsigned v)
{
    b[at] = v & 255;
    b[at + 1] = v >> 8 & 255;
}

static void put32(Bytes &b, size_t at, uint32_t v)
{
    for (int i = 0; i < 4; i++)
        b[at + i] = v >> (8 * i) & 255;
}

static void putf(Bytes &b, size_t at, float f)
{
    uint32_t v;
    std::memcpy(&v, &f, 4);
    put32(b, at, v);
}

static Bytes packet(int format, int id, size_t size, uint64_t uid = 77)
{
    Bytes b(size, 0);
    put16(b, 0, format);
    b[6] = id;
    put32(b, 7, uint32_t(uid));
    put32(b, 11, uint32_t(uid >> 32));
    return b;
}

static Bytes event(const char *code, std::vector<uint8_t> details = {}, int format = 2025)
{
    Bytes b = packet(format, 3, 45);
    std::memcpy(&b[29], code, 4);
    for (size_t i = 0; i < details.size(); i++)
        b[33 + i] = details[i];
    return b;
}

static bool feed(udp::Source &u, const Bytes &b, uint64_t now = 1000) { return u.feed(b.data(), b.size(), now); }

static lv::Snapshot snapshot(unsigned cars = 4)
{
    lv::Snapshot s{};
    s.valid = true;
    s.ses.have = SWOFTY_LIVE_SHAVE_TYPE | SWOFTY_LIVE_SHAVE_ORDER | SWOFTY_LIVE_SHAVE_SAFETY_CAR;
    s.ses.type = 15;
    s.ses.classified = cars;
    for (unsigned i = 0; i < cars; i++) {
        s.ses.order[i] = i;
        s.present[i] = true;
        s.cars[i].vehicle = i;
        s.cars[i].have = SWOFTY_LIVE_HAVE_PROGRESS | SWOFTY_LIVE_HAVE_CLASS;
        s.cars[i].lap = 6;
        s.details[i].have = s.cars[i].have;
    }
    return s;
}

static void merge(const udp::Source &u, lv::Snapshot &s, uint64_t now = 1000)
{
    u.merge(s.ses, s.cars, s.details, s.present, now);
}

static void test_session()
{
    udp::Source u;
    Bytes p = packet(2025, 1, 753);
    p[32] = 57;
    put16(p, 38, 3125);
    put16(p, 40, 3600);
    p[153] = 0;
    p[682] = 18;
    p[683] = 24;
    p[684] = 9;
    expect(feed(u, p), "a 2025 Session packet is read");
    lv::Snapshot s = snapshot();
    merge(u, s);
    expect(swofty::live::total_laps(s.ses) == 57u && swofty::live::time_left_s(s.ses) == 3125.f && s.ses.duration_s == 3600.f,
           "total laps 57, 3125 s left of 3600");
    auto w = swofty::live::pit_window(s.ses);
    expect(w && w->ideal_lap == 18 && w->latest_lap == 24 && w->rejoin_position == 9, "the pit window: laps 18 to 24, rejoin P9");

    lv::Snapshot mem = snapshot();
    mem.ses.have |= SWOFTY_LIVE_SHAVE_TIME_LEFT | SWOFTY_LIVE_SHAVE_TOTAL_LAPS;
    mem.ses.time_left_s = 2500.5f;
    mem.ses.duration_s = 3000.f;
    mem.ses.total_laps = 5;
    merge(u, mem);
    expect(swofty::live::total_laps(mem.ses) == 5u && swofty::live::time_left_s(mem.ses) == 2500.5f &&
               mem.ses.duration_s == 3000.f,
           "total laps and time left the memory read filled are not replaced by the UDP packet");
    lv::Snapshot half = snapshot();
    half.ses.have |= SWOFTY_LIVE_SHAVE_TIME_LEFT;
    half.ses.time_left_s = 2500.5f;
    half.ses.duration_s = 3000.f;
    merge(u, half);
    expect(swofty::live::time_left_s(half.ses) == 2500.5f && swofty::live::total_laps(half.ses) == 57u,
           "UDP fills the value memory leaves clear and keeps the one memory read");

    lv::Snapshot late = snapshot();
    merge(u, late, 1000 + udp::STALE_MS + 1);
    expect(!(late.ses.have & (SWOFTY_LIVE_SHAVE_TIME_LEFT | SWOFTY_LIVE_SHAVE_TOTAL_LAPS)),
           "a Session packet older than five seconds leaves the bits clear");

    p[153] = 3;
    feed(u, p);
    lv::Snapshot f = snapshot();
    merge(u, f);
    expect(f.ses.safety_car == 3, "safety car status 3 sets the formation lap while memory reads none");
    f = snapshot();
    f.ses.safety_car = 1;
    merge(u, f);
    expect(f.ses.safety_car == 1, "a deployment memory reads is kept");

    Bytes p24 = packet(2024, 1, 753);
    p24[32] = 5;
    expect(feed(u, p24) && !feed(u, packet(2026, 1, 900)), "2024 Session is read, a 2026 one of another size is not");

    Bytes p26 = packet(2026, 1, 926);
    p26[32] = 44;
    p26[682] = 11, p26[683] = 15, p26[684] = 6;
    expect(feed(u, p26, 2000), "a 2026 Session packet is read");
    lv::Snapshot n = snapshot();
    merge(u, n, 2000);
    w = swofty::live::pit_window(n.ses);
    expect(swofty::live::total_laps(n.ses) == 44u && w && w->ideal_lap == 11 && w->latest_lap == 15 && w->rejoin_position == 6,
           "2026: total laps and the pit window sit where 2025 has them");
}

static void test_mfd()
{
    udp::Source u;
    lv::Snapshot none = snapshot();
    merge(u, none);
    expect(!swofty::live::mfd_panel(none.ses) && !swofty::live::mfd_open(none.ses),
           "no Car Telemetry packet: the MFD is unknown");
    Bytes t = packet(2025, 6, 1352);
    t[29 + 22 * 60] = 5;
    expect(feed(u, t), "a 2025 Car Telemetry packet is read");
    lv::Snapshot s = snapshot();
    merge(u, s);
    expect(swofty::live::mfd_panel(s.ses) == uint8_t(5) && swofty::live::mfd_open(s.ses), "the player's MFD shows panel 5");
    t[29 + 2 * 60 + 56] = 0;
    t[29 + 2 * 60 + 57] = 1;
    t[29 + 2 * 60 + 58] = 7;
    t[29 + 2 * 60 + 59] = 4;
    t[29 + 22 * 60] = SWOFTY_LIVE_MFD_CLOSED;
    feed(u, t, 1100);
    s = snapshot();
    merge(u, s, 1100);
    expect(swofty::live::mfd_panel(s.ses) == uint8_t(SWOFTY_LIVE_MFD_CLOSED) && !swofty::live::mfd_open(s.ses), "then closed");
    expect((s.cars[2].have & SWOFTY_LIVE_HAVE_SURFACE) && (s.details[2].have & SWOFTY_LIVE_HAVE_SURFACE) &&
               s.cars[2].surface[0] == 0 && s.cars[2].surface[1] == 1 && s.cars[2].surface[2] == 7 && s.cars[2].surface[3] == 4,
           "Car Telemetry fills each car's wheel surface[4] (RL RR FL FR) and sets SWOFTY_LIVE_HAVE_SURFACE");
    s = snapshot();
    s.cars[2].have = SWOFTY_LIVE_HAVE_SURFACE;
    s.cars[2].surface[0] = 2;
    s.cars[2].surface[1] = 2;
    s.cars[2].surface[2] = 2;
    s.cars[2].surface[3] = 2;
    merge(u, s, 1100);
    expect(s.cars[2].surface[0] == 2 && s.cars[2].surface[2] == 2, "memory wheel surface is never overwritten by UDP");
    s = snapshot();
    merge(u, s, 1100 + udp::STALE_MS + 1);
    expect(!(s.ses.have & SWOFTY_LIVE_SHAVE_MFD) && !(s.cars[2].have & SWOFTY_LIVE_HAVE_SURFACE),
           "a Car Telemetry packet older than five seconds leaves the bit clear");
    Bytes t26 = packet(2026, 6, 1448);
    t26[29 + 3 * 59 + 55] = 7;
    t26[29 + 3 * 59 + 56] = 7;
    t26[29 + 3 * 59 + 57] = 1;
    t26[29 + 3 * 59 + 58] = 0;
    t26[29 + 24 * 59] = 0;
    expect(feed(u, t26, 2000), "a 2026 Car Telemetry packet is read");
    s = snapshot();
    merge(u, s, 2000);
    expect(swofty::live::mfd_panel(s.ses) == uint8_t(0) && swofty::live::mfd_open(s.ses), "2026: the car setup page");
    expect((s.cars[3].have & SWOFTY_LIVE_HAVE_SURFACE) && s.cars[3].surface[0] == 7 && s.cars[3].surface[1] == 7 &&
               s.cars[3].surface[2] == 1 && s.cars[3].surface[3] == 0,
           "2026 Car Telemetry fills wheel surface[4] at entry+55..58");
    expect(!feed(u, packet(2025, 6, 1349)), "a Car Telemetry packet of another size is not read");
}

static void test_suggested_gear()
{
    udp::Source u;
    lv::Snapshot none = snapshot();
    merge(u, none);
    expect(!swofty::live::suggested_gear(none.ses) && !(none.ses.have & SWOFTY_LIVE_SHAVE_SUGGESTED_GEAR),
           "no Car Telemetry packet: the suggested gear is unknown");
    Bytes t = packet(2025, 6, 1352);
    t[29 + 22 * 60] = SWOFTY_LIVE_MFD_CLOSED;
    t[29 + 22 * 60 + 2] = 4;
    expect(feed(u, t), "a 2025 Car Telemetry packet is read");
    lv::Snapshot s = snapshot();
    merge(u, s);
    expect((s.ses.have & SWOFTY_LIVE_SHAVE_SUGGESTED_GEAR) && s.ses.suggested_gear == 4 &&
               swofty::live::suggested_gear(s.ses) == uint8_t(4),
           "the game suggests fourth gear");
    t[29 + 22 * 60 + 2] = 0;
    feed(u, t, 1100);
    s = snapshot();
    merge(u, s, 1100);
    expect((s.ses.have & SWOFTY_LIVE_SHAVE_SUGGESTED_GEAR) && s.ses.suggested_gear == 0 && !swofty::live::suggested_gear(s.ses),
           "0 is no suggestion: the bit stays set and the helper is empty");
    t[29 + 22 * 60 + 2] = uint8_t(-1);
    feed(u, t, 1200);
    s = snapshot();
    merge(u, s, 1200);
    expect(s.ses.suggested_gear == 0 && !swofty::live::suggested_gear(s.ses), "a value outside 1 to 8 reads as none");
    t[29 + 22 * 60 + 2] = 9;
    feed(u, t, 1300);
    s = snapshot();
    merge(u, s, 1300);
    expect(s.ses.suggested_gear == 0, "a gear above 8 reads as none");
    s = snapshot();
    merge(u, s, 1300 + udp::STALE_MS + 1);
    expect(!(s.ses.have & SWOFTY_LIVE_SHAVE_SUGGESTED_GEAR) && !swofty::live::suggested_gear(s.ses),
           "a Car Telemetry packet older than five seconds leaves the bit clear");
    Bytes t26 = packet(2026, 6, 1448);
    t26[29 + 24 * 59] = 2;
    t26[29 + 24 * 59 + 2] = 7;
    expect(feed(u, t26, 2000), "a 2026 Car Telemetry packet is read");
    s = snapshot();
    merge(u, s, 2000);
    expect(swofty::live::suggested_gear(s.ses) == uint8_t(7) && swofty::live::mfd_panel(s.ses) == uint8_t(2),
           "2026: the suggested gear is the third byte after the 24 cars");
    u.reset();
    s = snapshot();
    merge(u, s, 2000);
    expect(!(s.ses.have & SWOFTY_LIVE_SHAVE_SUGGESTED_GEAR), "a reset clears the suggested gear");
}

static void test_hud_inputs_from_memory()
{
    udp::Source u;
    uint8_t mfd = 0, gear = 0;
    expect(!u.hud_inputs(1000, mfd, gear), "no Car Telemetry packet: nothing to compare with");
    Bytes t = packet(2025, 6, 1352);
    t[29 + 22 * 60] = 5;
    t[29 + 22 * 60 + 2] = 4;
    feed(u, t);
    lv::Snapshot s = snapshot();
    s.ses.have |= SWOFTY_LIVE_SHAVE_MFD | SWOFTY_LIVE_SHAVE_SUGGESTED_GEAR;
    s.ses.mfd_panel = SWOFTY_LIVE_MFD_CLOSED;
    s.ses.suggested_gear = 3;
    merge(u, s);
    expect(s.ses.mfd_panel == SWOFTY_LIVE_MFD_CLOSED && s.ses.suggested_gear == 3,
           "the memory MFD panel and suggested gear are never overwritten by UDP");
    s = snapshot();
    s.ses.have |= SWOFTY_LIVE_SHAVE_MFD;
    s.ses.mfd_panel = 1;
    merge(u, s);
    expect(s.ses.mfd_panel == 1 && (s.ses.have & SWOFTY_LIVE_SHAVE_SUGGESTED_GEAR) && s.ses.suggested_gear == 4,
           "with only the MFD panel read from memory, the suggested gear still comes from UDP");
    expect(u.hud_inputs(1000, mfd, gear) && mfd == 5 && gear == 4, "the newest packet's values are there to compare");
    expect(!u.hud_inputs(1000 + udp::STALE_MS + 1, mfd, gear), "a packet older than five seconds is not compared");
}

static void test_agreement()
{
    using Say = udp::Agreement::Say;
    udp::Agreement a;
    expect(a.step(255, 255, 0) == Say::agree, "the first agreement is reported, at time 0 too");
    expect(a.step(255, 255, 10) == Say::none, "the same agreement is not repeated");
    expect(a.step(3, 255, 20) == Say::none && a.step(3, 255, 20 + udp::Agreement::HOLD_MS - 1) == Say::none,
           "a mismatch shorter than the hold is not reported (the packet trails memory by a frame)");
    expect(a.step(3, 3, 600) == Say::agree, "the new agreed value is reported");
    expect(a.step(3, 2, 700) == Say::none && a.step(3, 2, 700 + udp::Agreement::HOLD_MS) == Say::differ,
           "a mismatch that lasts the hold is reported");
    expect(a.step(3, 2, 5000) == Say::none, "once per mismatch");
    expect(a.step(4, 2, 5100) == Say::none, "a mismatch that changes value is the same mismatch");
    expect(a.step(3, 3, 5200) == Say::agree, "after a mismatch, the same value agreeing again is reported");
    udp::Agreement b;
    expect(b.step(1, 2, 0) == Say::none && b.step(1, 2, udp::Agreement::HOLD_MS) == Say::differ,
           "a mismatch from the first frame is reported after the hold");
}

static lv::Snapshot hud_read(uint8_t mfd, uint8_t gear)
{
    lv::Snapshot s = snapshot();
    s.ses.have |= SWOFTY_LIVE_SHAVE_MFD | SWOFTY_LIVE_SHAVE_SUGGESTED_GEAR;
    s.ses.mfd_panel = mfd;
    s.ses.suggested_gear = gear;
    return s;
}

static void test_hud_guard()
{
    using Say = udp::Agreement::Say;
    const uint64_t hold = udp::Agreement::HOLD_MS;
    const uint64_t mfd_bit = SWOFTY_LIVE_SHAVE_MFD, gear_bit = SWOFTY_LIVE_SHAVE_SUGGESTED_GEAR;
    Bytes t = packet(2025, 6, 1352);
    t[29 + 22 * 60] = 2;
    t[29 + 22 * 60 + 2] = 4;

    udp::Source u;
    udp::HudGuard g;
    feed(u, t, 1000);
    lv::Snapshot s = hud_read(2, 4);
    udp::HudGuard::Result r = g.step(s.ses, u, 1000);
    expect(r.mfd.say == Say::agree && r.gear.say == Say::agree && !r.mfd.dropped_now && !r.gear.dropped_now,
           "memory agreeing with UDP is reported and kept");

    feed(u, t, 1100);
    s = hud_read(7, 4);
    r = g.step(s.ses, u, 1100);
    feed(u, t, 1099 + hold);
    s = hud_read(7, 4);
    r = g.step(s.ses, u, 1099 + hold);
    merge(u, s, 1099 + hold);
    expect(!r.mfd.dropped_now && (s.ses.have & mfd_bit) && s.ses.mfd_panel == 7,
           "a mismatch shorter than the hold keeps the memory value");

    feed(u, t, 1100 + hold);
    s = hud_read(7, 4);
    r = g.step(s.ses, u, 1100 + hold);
    expect(r.mfd.dropped_now && r.mfd.say == Say::differ && r.mfd.memory == 7 && r.mfd.udp == 2,
           "a mismatch that lasts the hold drops the memory value, once, with both values");
    expect(!(s.ses.have & mfd_bit) && (s.ses.have & gear_bit) && !r.gear.dropped_now, "only the value that disagreed is dropped");
    merge(u, s, 1100 + hold);
    expect((s.ses.have & mfd_bit) && s.ses.mfd_panel == 2 && s.ses.suggested_gear == 4, "UDP fills the dropped value");

    feed(u, t, 1200 + hold);
    s = hud_read(2, 4);
    r = g.step(s.ses, u, 1200 + hold);
    expect(!r.mfd.dropped_now && r.mfd.say == Say::none && !(s.ses.have & mfd_bit),
           "a dropped value stays on UDP and is not logged again, even when memory agrees again");
    feed(u, t, 100000);
    s = hud_read(2, 4);
    r = g.step(s.ses, u, 100000);
    expect(!(s.ses.have & mfd_bit) && (s.ses.have & gear_bit), "the drop lasts");

    udp::Source quiet;
    udp::HudGuard q;
    feed(quiet, t, 1000);
    for (uint64_t now = 1000 + udp::HudGuard::LIVE_MS + 1; now < 3000; now += 100) {
        s = hud_read(9, 6);
        r = q.step(s.ses, quiet, now);
        expect(r.mfd.say == Say::none && r.gear.say == Say::none && (s.ses.have & (mfd_bit | gear_bit)) == (mfd_bit | gear_bit),
               "a UDP packet older than LIVE_MS is not compared, so stopped UDP never drops memory");
    }

    udp::Source live;
    udp::HudGuard off;
    for (uint64_t now = 1000; now < 3000; now += 100) {
        feed(live, t, now);
        s = snapshot();
        r = off.step(s.ses, live, now);
        expect(r.mfd.say == Say::none && !r.mfd.dropped_now && !r.gear.dropped_now,
               "with the memory read off or failed nothing is compared");
    }
    merge(live, s, 2900);
    expect(s.ses.mfd_panel == 2 && s.ses.suggested_gear == 4, "and UDP fills both values");
    s = hud_read(9, 6);
    r = off.step(s.ses, live, 2900);
    expect(!r.mfd.dropped_now && (s.ses.have & mfd_bit), "a memory read that comes back starts its own hold");
}

static void test_cars()
{
    udp::Source u;
    Bytes lap = packet(2025, 2, 1285);
    uint8_t *e = &lap[29 + 2 * 57];
    e[32 + 12] = 2;
    e[32 + 14] = 1;
    lap[29 + 2 * 57 + 47] = 0x10, lap[29 + 2 * 57 + 48] = 0x27;
    lap[29 + 2 * 57 + 49] = 0xd0, lap[29 + 2 * 57 + 50] = 0x07;
    putf(lap, 29 + 2 * 57 + 28, -1.25f);
    feed(u, lap);
    Bytes st = packet(2025, 7, 1239);
    uint8_t *c = &st[29 + 2 * 55];
    c[4] = 1;
    c[22] = 1;
    c[23] = 120;
    c[28] = 2;
    feed(u, st);
    Bytes who = packet(2025, 4, 1284);
    who[29] = 4;
    uint8_t *w = &who[30 + 2 * 57];
    w[1] = 9;
    w[3] = 2;
    w[5] = 81;
    w[44] = 1;
    w[45] = 0xff, w[46] = 0x80, w[47] = 0x00;
    feed(u, who);

    lv::Snapshot s = snapshot();
    merge(u, s);
    const SwoftyLiveCarDetail &d = s.details[2];
    expect(swofty::live::driver_status(d) == swofty::live::DriverStatus::in_lap, "Lap Data driverStatus 2: in lap");
    expect(d.pit_lane_timer_active == 1 && d.pit_lane_ms == 10000 && d.pit_stop_ms == 2000,
           "pit lane timer on, 10.000 s in the lane, 2.000 s in the box");
    expect(swofty::live::safety_car_delta_s(d) == -1.25f, "Lap Data safetyCarDelta -1.25 s at entry+28 (2025)");
    e[32 + 14] = 0;
    lap[29 + 2 * 57 + 47] = lap[29 + 2 * 57 + 48] = lap[29 + 2 * 57 + 49] = lap[29 + 2 * 57 + 50] = 0;
    feed(u, lap);
    lv::Snapshot out = snapshot();
    merge(u, out);
    expect(out.details[2].pit_lane_timer_active == 0 && out.details[2].pit_lane_ms == 10000 && out.details[2].pit_stop_ms == 2000,
           "out of the lane the game sends 0: the last visit's times hold");
    expect(swofty::live::drs_allowed(d) == true && d.drs_distance_m == 120.f && swofty::live::pit_limiter(d) == true &&
               swofty::live::fia_flag(d) == int8_t(2),
           "Car Status: DRS allowed 120 m out, limiter on, blue flag");
    expect(swofty::live::race_number(d) == uint8_t(81) && d.team_id == 2 && d.driver_id == 9 &&
               swofty::live::team_colour(d) == 0xff8000u,
           "Participants: number 81, team 2, driver 9, colour ff8000");
    expect((s.cars[2].have & SWOFTY_LIVE_HAVE_PIT_TIMING) && (s.cars[2].have & SWOFTY_LIVE_HAVE_IDENTITY),
           "the car's have bits match the detail's");

    lv::Snapshot m = snapshot();
    m.details[2].have |= SWOFTY_LIVE_HAVE_DRIVER_STATUS;
    m.details[2].driver_status = 4;
    merge(u, m);
    expect(m.details[2].driver_status == 4, "a value memory filled is not overwritten");

    lv::Snapshot absent = snapshot(2);
    merge(u, absent);
    expect(!absent.present[2] && !(absent.details[2].have & SWOFTY_LIVE_HAVE_DRIVER_STATUS),
           "a car not in the snapshot stays empty");

    udp::Source v;
    Bytes st26 = packet(2026, 7, 1445);
    st26[29 + 22] = 1;
    st26[29 + 4] = 1;
    feed(v, st26);
    lv::Snapshot n = snapshot();
    merge(v, n);
    expect(swofty::live::drs_allowed(n.details[0]) == true && swofty::live::pit_limiter(n.details[0]) == true,
           "2026 Car Status gives DRS allowed and the limiter");

    Bytes who26 = packet(2026, 4, 1470);
    who26[29] = 2;
    who26[30 + 1] = 0x2c, who26[30 + 2] = 1, who26[30 + 5] = 0xe1, who26[30 + 6] = 1;
    who26[30 + 47] = 3;
    who26[30 + 48] = 0x80, who26[30 + 49] = 0x20, who26[30 + 50] = 0xf0;
    who26[30 + 60 + 48] = 0xff;
    feed(v, who26);
    n = snapshot();
    merge(v, n);
    expect(n.details[0].driver_id == 300 && n.details[0].team_id == 481 && swofty::live::team_colour(n.details[0]) == 0x8020f0u &&
               !swofty::live::team_colour(n.details[1]),
           "2026 Participants: the first livery colour, none when the game sends no colour");

    Bytes lap24 = packet(2024, 2, 1131);
    lap24[29 + 30 + 12] = 3;
    putf(lap24, 29 + 26, 2.5f);
    feed(v, lap24);
    n = snapshot();
    merge(v, n);
    expect(swofty::live::driver_status(n.details[0]) == swofty::live::DriverStatus::out_lap, "2024 Lap Data: out lap");
    expect(swofty::live::safety_car_delta_s(n.details[0]) == 2.5f, "2024 Lap Data safetyCarDelta at entry+26");
}

static void test_sector_bests()
{
    udp::Source u;
    Bytes h = packet(2025, 11, 1460);
    h[29] = 1;
    h[30] = 3;
    h[33] = 2, h[34] = 3, h[35] = 0;
    uint8_t *lap2 = &h[36 + 1 * 14];
    lap2[4] = 0x30, lap2[5] = 0x75;
    uint8_t *lap3 = &h[36 + 2 * 14];
    lap3[7] = 0xa8, lap3[8] = 0x61, lap3[9] = 1;
    expect(feed(u, h), "a 2025 Session History packet is read");
    lv::Snapshot s = snapshot();
    merge(u, s);
    auto b = swofty::live::sector_bests(s.details[1]);
    expect(b && (*b)[0] == 30000 && (*b)[1] == 85000 && (*b)[2] == 0,
           "vehicle 1: best sector 1 30.000 on lap 2, sector 2 1:25.000 on lap 3, no sector 3 yet");
    expect(!swofty::live::sector_bests(s.details[0]), "a car with no history packet has no bests");
    h[35] = 9;
    feed(u, h);
    s = snapshot();
    merge(u, s);
    expect(swofty::live::sector_bests(s.details[1]).value()[2] == 0, "a best lap number past numLaps reads as none");
}

static void test_classification()
{
    udp::Source u;
    Bytes fc = packet(2025, 8, 1042);
    fc[29] = 2;
    uint8_t *a = &fc[30];
    a[0] = 2, a[1] = 5, a[2] = 1, a[3] = 18, a[4] = 1, a[5] = 3, a[6] = 0;
    put32(fc, 30 + 7, 91500);
    double race = 512.25;
    uint64_t bits;
    std::memcpy(&bits, &race, 8);
    put32(fc, 30 + 11, uint32_t(bits));
    put32(fc, 30 + 15, uint32_t(bits >> 32));
    fc[30 + 19] = 5;
    uint8_t *b = &fc[30 + 46];
    b[0] = 1, b[1] = 5, b[2] = 3, b[3] = 25, b[5] = 3;
    expect(feed(u, fc), "a 2025 Final Classification packet is read");
    u.end();
    udp::Moments m = u.take();
    expect(m.classifications.size() == 1 && m.classifications[0].cars == 2, "it survives the end of the live session");
    const rc::events::ClassifiedCar &c = m.classifications[0].entries[0];
    expect(c.car == 0 && c.position == 2 && c.laps == 5 && c.grid == 1 && c.points == 18 && c.pit_stops == 1 && c.status == 3 &&
               c.best_lap_ms == 91500 && c.race_ms == 512250 && c.penalties_s == 5,
           "vehicle 0: P2 from P1, 5 laps, 18 points, one stop, best 1:31.500, 8:32.250, 5 s of penalties");
    expect(m.classifications[0].entries[1].position == 1 && m.classifications[0].entries[1].points == 25, "vehicle 1 won");
    feed(u, fc);
    feed(u, fc);
    expect(u.take().classifications.empty(), "the game sends it again every few seconds: the same one fires once");
    b[3] = 26;
    feed(u, fc);
    m = u.take();
    expect(m.classifications.size() == 1 && m.classifications[0].entries[1].points == 26, "a changed one fires again");
}

static void test_sector_bests_2026()
{
    udp::Source u;
    Bytes h = packet(2026, 11, 1460);
    h[29] = 1;
    h[30] = 35;
    h[33] = 34, h[34] = 2, h[35] = 35;
    uint8_t *lap2 = &h[36 + 1 * 14];
    lap2[7] = 0xa8, lap2[8] = 0x61, lap2[9] = 1;
    uint8_t *lap34 = &h[36 + 33 * 14];
    lap34[4] = 0x30, lap34[5] = 0x75;
    expect(feed(u, h), "a 2026 Session History packet is read");
    lv::Snapshot s = snapshot();
    merge(u, s);
    auto b = swofty::live::sector_bests(s.details[1]);
    expect(b && (*b)[0] == 30000 && (*b)[1] == 85000 && (*b)[2] == 0,
           "2026: best sector 1 30.000 on lap 34, sector 2 1:25.000 on lap 2, sector 3 on a lap with no time yet");
    udp::Source last;
    h[29] = 23;
    expect(feed(last, h), "2026: car 23, the last of the 24, is read");
    h[29] = 24;
    expect(feed(last, h), "2026: a car index past the grid is dropped without a write");
    expect(!feed(u, packet(2026, 11, 1459)), "a 2026 Session History of another size is not read");
}

static void test_classification_2026()
{
    udp::Source u;
    Bytes fc = packet(2026, 8, 1134);
    fc[29] = 24;
    for (int i = 0; i < 24; i++) {
        uint8_t *r = &fc[30 + i * 46];
        r[0] = uint8_t(24 - i), r[1] = 34, r[2] = uint8_t(i + 1), r[4] = 2, r[5] = 3;
        put32(fc, 30 + i * 46 + 7, 43500 + i);
    }
    size_t won = 30 + 23 * 46;
    fc[won + 3] = 25;
    double race = 2140.5;
    uint64_t bits;
    std::memcpy(&bits, &race, 8);
    put32(fc, won + 11, uint32_t(bits));
    put32(fc, won + 15, uint32_t(bits >> 32));
    fc[won + 19] = 5;
    expect(feed(u, fc), "a 2026 Final Classification packet is read");
    udp::Moments m = u.take();
    expect(m.classifications.size() == 1 && m.classifications[0].cars == 24, "2026: all 24 cars are classified");
    const rc::events::ClassifiedCar &c = m.classifications[0].entries[23];
    expect(c.car == 23 && c.position == 1 && c.laps == 34 && c.grid == 24 && c.points == 25 && c.pit_stops == 2 &&
               c.status == 3 && c.best_lap_ms == 43523 && c.race_ms == 2140500 && c.penalties_s == 5,
           "2026: vehicle 23 won from P24, 34 laps, best 43.523, 35:40.500, 5 s of penalties");
    fc[29] = 30;
    fc[30] = 23;
    feed(u, fc);
    m = u.take();
    expect(m.classifications.size() == 1 && m.classifications[0].cars == 24, "2026: a car count past 24 is cut");
    expect(!feed(u, packet(2026, 8, 1042)), "a 2026 Final Classification of the 2025 size is not read");
}

static void test_messages()
{
    udp::Source u;
    feed(u, event("PENA", {4, 17, 3, 255, 5, 12, 0}));
    feed(u, event("PENA", {5, 7, 1, 2, 0, 13, 0}));
    feed(u, event("SGSV", {3, 0, 0, 0x20, 0x41}));
    feed(u, event("DTSV", {1}));
    feed(u, event("PENA", {4, 17, 40, 255, 5, 12, 0}));
    udp::Moments m = u.take();
    expect(m.penalties.size() == 2 && m.penalties[0].car == 3 && m.penalties[0].penalty_type == 4 &&
               m.penalties[0].infringement == 17 && m.penalties[0].seconds == 5 && m.penalties[0].lap == 12 &&
               m.penalties[0].other_car == SWOFTY_LIVE_NO_CAR,
           "PENA: vehicle 3, a 5 s time penalty for pit lane speeding on lap 12, no other car");
    expect(m.penalties[1].other_car == 2 && std::string(rc::penalty_name(m.penalties[1].penalty_type)) == "warning" &&
               std::string(rc::infringement_name(m.penalties[1].infringement)) == "corner cutting gained time",
           "a warning for corner cutting names the other car and reads its names");
    expect(m.penalties[0].size == sizeof(rc::events::Penalty) && m.penalties[0].payload_version == 1,
           "the payload carries its size and version");
    expect(m.served.size() == 2 && m.served[0].kind == rc::Served::stop_go && m.served[0].stop_s == 10.f &&
               m.served[1].kind == rc::Served::drive_through && m.served[1].car == 1,
           "SGSV with a 10 s stop, then DTSV");
    expect(u.take().empty(), "take empties the queue");

    feed(u, event("PENA", {4, 17, 3, 255, 5, 12, 0}), 2000);
    Bytes other = event("DRSE");
    put32(other, 7, 99);
    feed(u, other);
    expect(u.take().empty(), "a new session uid drops what the old session queued");
}

static lv::Snapshot step_with(udp::Source &u, rcl::Tracker &t, rcl::Moments &out, uint64_t now = 1000)
{
    lv::Snapshot s = snapshot();
    merge(u, s, now);
    out = t.step(&s);
    return s;
}

static void test_broadcast_moments()
{
    udp::Source u;
    rcl::Tracker t;
    rcl::Moments m;
    step_with(u, t, m);
    expect(m.empty(), "the first read fires nothing");

    feed(u, event("STLG", {1}));
    step_with(u, t, m);
    expect(m.lights.size() == 1 && m.lights[0].lights == 1 && !m.lights[0].out, "the first start light fires");
    for (uint8_t n = 2; n <= 5; n++)
        feed(u, event("STLG", {n}));
    step_with(u, t, m);
    expect(m.lights.size() == 1 && m.lights[0].lights == 5, "lights 2 to 5 between two reads fire the last one");
    feed(u, event("LGOT"));
    step_with(u, t, m);
    expect(m.lights.size() == 1 && m.lights[0].out && m.lights[0].lights == 0, "lights out");

    feed(u, event("DRSE"));
    step_with(u, t, m);
    expect(m.drs.size() == 1 && m.drs[0].enabled == 1 && m.drs[0].lap == 6, "DRS enabled on the leader's lap");
    feed(u, event("DRSD", {1}));
    step_with(u, t, m);
    expect(m.drs.size() == 1 && m.drs[0].enabled == 0 && m.drs[0].reason == 1, "DRS disabled for the safety car");
    feed(u, event("DRSD", {1}));
    step_with(u, t, m);
    expect(m.drs.empty(), "the same DRS state again fires nothing");

    feed(u, event("SCAR", {1, 0}));
    lv::Snapshot s = snapshot();
    s.ses.safety_car = 1;
    merge(u, s);
    m = t.step(&s);
    expect(m.phases.size() == 1 && m.phases[0].phase == SWOFTY_LIVE_SC_DEPLOYED && m.phases[0].previous == 0xff &&
               m.phases[0].deployment == rc::Deployment::safety_car,
           "SCAR deployed fires the phase with the deployment memory reads");
    feed(u, event("SCAR", {1, 1}));
    s = snapshot();
    s.ses.safety_car = 1;
    merge(u, s);
    m = t.step(&s);
    expect(m.phases.size() == 1 && m.phases[0].phase == SWOFTY_LIVE_SC_RETURNING &&
               std::string(rc::phase_name(m.phases[0].phase)) == "returning",
           "safety car in this lap");

    Bytes ft = event("FTLP", {2});
    putf(ft, 34, 91.234f);
    feed(u, ft);
    step_with(u, t, m);
    expect(m.fastest.size() == 1 && m.fastest[0].car == 2 && m.fastest[0].lap_ms == 91234 &&
               m.fastest[0].previous_car == SWOFTY_LIVE_NO_CAR && m.fastest[0].lap == 6,
           "FTLP: vehicle 2 sets 1:31.234 on lap 6");
    step_with(u, t, m);
    expect(m.fastest.empty(), "the same fastest lap again fires nothing");
}

static void test_start_reaction()
{
    rcl::Tracker t;
    lv::Snapshot s = snapshot();
    for (uint32_t id = 0; id < 3; id++)
        s.cars[id].have |= SWOFTY_LIVE_HAVE_SPEED;
    t.step(&s, 1000);
    s.ses.have |= SWOFTY_LIVE_SHAVE_START_LIGHTS;
    s.ses.start_lights = 3;
    expect(t.step(&s, 2000).reactions.empty(), "lights lit, nobody moving: no reaction");
    s.cars[2].speed = 1.0f;
    expect(t.step(&s, 2500).reactions.empty(), "a car creeping while the lights are lit fires nothing yet");
    s.ses.start_lights = 0;
    s.cars[2].speed = 0;
    expect(t.step(&s, 4000).reactions.empty(), "lights out at 4000: nobody over 0.5 m/s yet");
    s.cars[0].speed = 0.4f;
    expect(t.step(&s, 4150).reactions.empty(), "0.4 m/s is not moving off");
    s.cars[0].speed = 1.0f;
    s.cars[2].speed = 2.0f;
    expect(t.step(&s, 4300).reactions.empty(), "the first reading over 0.5 m/s waits for a second one");
    expect(t.step(&s, 4306).reactions.empty(), "the same reading on the next frame is not a second one");
    s.cars[0].speed = 3.0f;
    s.cars[2].speed = 4.0f;
    rcl::Moments m = t.step(&s, 4400);
    expect(m.reactions.size() == 2 && m.reactions[0].car == 0 && m.reactions[0].reaction_ms == 250 && !m.reactions[0].jumped,
           "1 m/s at 4300 and 3 m/s at 4400: 20 m/s2, moved off at 4250, 250 ms after lights out");
    expect(m.reactions[1].car == 2 && m.reactions[1].reaction_ms == 200 && m.reactions[1].jumped,
           "vehicle 2 extrapolates back to 4200 and is flagged as a jump start");
    s.cars[1].speed = 5.0f;
    expect(t.step(&s, 4500).reactions.empty(), "vehicle 1's first reading");
    s.cars[1].speed = 6.0f;
    m = t.step(&s, 4600);
    expect(m.reactions.size() == 1 && m.reactions[0].car == 1 && m.reactions[0].reaction_ms == 0,
           "a move-off extrapolated to before lights out clamps to lights out");
    expect(t.step(&s, 4700).reactions.empty(), "each car fires once");
    s.ses.start_lights = 1;
    t.step(&s, 20000);
    s.ses.start_lights = 0;
    s.cars[0].speed = s.cars[1].speed = s.cars[2].speed = 0;
    t.step(&s, 21000);
    s.cars[1].speed = 2;
    t.step(&s, 21300);
    m = t.step(&s, 21900);
    expect(m.reactions.size() == 1 && m.reactions[0].car == 1 && m.reactions[0].reaction_ms == 300,
           "a restarted start times again; a reading that never changes reports its own time after 500 ms");
    s.cars[0].speed = 2;
    t.step(&s, 31500);
    expect(t.step(&s, 32100).reactions.empty(), "past ten seconds after lights out nothing fires");
}

static void test_fastest_from_memory()
{
    udp::Source u;
    Bytes ft = event("FTLP", {3});
    putf(ft, 34, 80.f);
    feed(u, ft);
    lv::Snapshot s = snapshot();
    for (unsigned i = 0; i < 4; i++) {
        s.cars[i].have |= SWOFTY_LIVE_HAVE_LAP_TIMES;
        s.details[i].have |= SWOFTY_LIVE_HAVE_LAP_TIMES;
    }
    s.details[0].best_lap_ms = 92000;
    s.details[1].best_lap_ms = 90500;
    merge(u, s);
    auto f = swofty::live::fastest_lap(s.ses);
    expect(f && f->vehicle == 1 && f->lap_ms == 90500, "with lap times in memory the fastest lap is memory's best lap");
    lv::Snapshot n = snapshot();
    merge(u, n);
    f = swofty::live::fastest_lap(n.ses);
    expect(f && f->vehicle == 3 && f->lap_ms == 80000, "without them it is FTLP's");
}

static void test_points()
{
    expect(rcl::fires("session.penalty") && rcl::fires("session.penalty.served") && rcl::fires("session.drs") &&
               rcl::fires("session.start_lights") && rcl::fires("session.safety_car.phase") &&
               rcl::fires("session.fastest_lap") && rcl::fires("session.classification") && rcl::fires("session.start_reaction"),
           "the broadcast points read the live state");
}

static void test_pause_clock()
{
    udp::Clock c;
    expect(c.step(1000, false) == 1000 && c.step(2000, false) == 2000, "the clock runs with the wall clock");
    c.step(2016, true);
    expect(c.step(62016, true) == 2000 && c.at(62016) == 2000, "a pause stops it: a minute of pause does not age the packets");
    expect(c.step(63016, false) == 3000, "it runs again from the resume");
}

static void test_hud()
{
    namespace fv = frontend::view;
    namespace hud = swofty_core::live::hud;
    SwoftyLiveSession s{};
    auto at = [&](bool seen, uint32_t flags, uint32_t pause) {
        hud::apply(s, hud::from_view(seen, flags, pause));
        return swofty::live::hud_visible(s);
    };
    expect(!at(false, fv::MENU, 0) && !(s.have & SWOFTY_LIVE_SHAVE_HUD), "no flow state seen: the bit stays clear");
    expect(at(true, fv::MENU, 0) == false && swofty::live::hud_hidden_by(s) == SWOFTY_LIVE_HUD_MENU,
           "the track intro and the grid (no driving view) hide it");
    expect(at(true, fv::CUTSCENE, 0) == false && swofty::live::hud_hidden_by(s) == SWOFTY_LIVE_HUD_CUTSCENE,
           "a cutscene hides it");
    expect(at(true, 0, 0) == true && swofty::live::hud_hidden_by(s) == 0, "driving shows it");
    expect(at(true, 0, 1u << 3) == false && swofty::live::hud_hidden_by(s) == SWOFTY_LIVE_HUD_PAUSED, "a pause reason hides it");
    expect(at(true, fv::REPLAY | fv::PHOTO, 0) == false &&
               swofty::live::hud_hidden_by(s) == (SWOFTY_LIVE_HUD_REPLAY | SWOFTY_LIVE_HUD_PHOTO),
           "replay and photo mode hide it");
    expect(at(true, fv::SPECTATING, 0) == true, "spectating shows the spectator HUD");
    expect(!at(false, 0, 0) && s.hud_visible == 0 && s.hud_hidden_by == 0, "losing the flow clears the fields");

    auto camera_at = [&](uint32_t kind, bool valid) {
        fv::State v;
        v.kind = kind;
        v.valid = valid;
        hud::apply_camera(s, v);
        return swofty::live::camera(s);
    };
    expect(!camera_at(fv::UNKNOWN, false) && !(s.have & SWOFTY_LIVE_SHAVE_CAMERA), "no view state: the camera bit stays clear");
    expect(camera_at(fv::COCKPIT, true) == uint8_t(SWOFTY_LIVE_CAMERA_COCKPIT) && swofty::live::camera_in_cockpit(s),
           "the cockpit camera");
    expect(camera_at(fv::CHASE_FAR, true) == uint8_t(SWOFTY_LIVE_CAMERA_CHASE_FAR) && !swofty::live::camera_in_cockpit(s),
           "the far chase camera is not the cockpit");
    expect(camera_at(fv::NOSE_ALT, true) == uint8_t(SWOFTY_LIVE_CAMERA_NOSE_ALT), "the alternative nose camera");
    expect(!camera_at(fv::UNKNOWN, true) && s.camera == SWOFTY_LIVE_CAMERA_UNKNOWN, "a menu names no camera");
    expect(!camera_at(fv::WING, false) && !swofty::live::camera_in_cockpit(s), "an invalid state clears it");

    hud::Bridge b;
    auto step = [&](uint32_t flags, uint32_t pause, uint64_t now) {
        hud::apply(s, b.step(hud::from_view(true, flags, pause), now));
        return swofty::live::hud_visible(s) == true;
    };
    expect(!step(fv::MENU, 0, 0), "the grid: hidden");
    expect(step(0, 0, 1000), "the start lights: shown");
    expect(step(fv::MENU, 0, 1006) && step(fv::MENU, 0, 1012), "lights out's unnamed flow nodes stay shown");
    expect(step(0, 0, 1018), "InGame: shown");
    expect(!step(0, 1u << 3, 1024), "a pause hides it at once");
    expect(step(0, 0, 2000) && !step(fv::CUTSCENE | fv::MENU, 0, 2006), "a cutscene hides it at once");
    expect(step(0, 0, 3000) && step(fv::MENU, 0, 3100) && !step(fv::MENU, 0, 3101), "a menu that stays past 100 ms hides it");
}

namespace fake_db {

using Row = std::map<std::string, std::string>;
std::vector<Row> rows;
std::map<std::string, std::string> texts;

int available() { return 1; }
int open(const char *table, SwoftyDbCursor *c)
{
    if (std::string(table) != "entrants.drivers")
        return SWOFTY_ASSET_INVALID;
    c->index = 0;
    c->count = rows.size();
    return rows.empty() ? SWOFTY_ASSET_LATE : SWOFTY_ASSET_OK;
}
int step(SwoftyDbCursor *c) { return ++c->index < c->count ? SWOFTY_ASSET_OK : SWOFTY_ASSET_LATE; }
int cell(const SwoftyDbCursor *c, const char *field, SwoftyDbValue *out)
{
    const Row &r = rows[c->index];
    auto it = r.find(field);
    if (it == r.end())
        return SWOFTY_ASSET_INVALID;
    out->s = it->second.c_str();
    out->i = std::atoll(it->second.c_str());
    out->tag = SWOFTY_DB_STRING;
    return SWOFTY_ASSET_OK;
}
const char *row_name(const SwoftyDbCursor *c) { return rows[c->index].at("_metadata_").c_str(); }
int text(const char *key, char *out, size_t cap, size_t *len)
{
    auto it = texts.find(key);
    if (it == texts.end())
        return SWOFTY_ASSET_INVALID;
    *len = it->second.size();
    if (cap <= *len)
        return SWOFTY_TOO_SMALL;
    std::memcpy(out, it->second.c_str(), *len + 1);
    return SWOFTY_ASSET_OK;
}

}

static void test_identity()
{
    SwoftyDb db{};
    db.available = fake_db::available;
    db.open = fake_db::open;
    db.step = fake_db::step;
    db.cell = fake_db::cell;
    db.row_name = fake_db::row_name;
    SwoftyLang lang{};
    lang.available = fake_db::available;
    lang.text = fake_db::text;
    SwoftyApi api{};
    api.version = 8;
    api.db = &db;
    api.lang = &lang;
    swofty::api = &api;
    swofty::lang::detail::set_version(2);
    fake_db::rows = {
        {{"_metadata_", "carlos_sainz-jr"},
         {"stat_id", "0"},
         {"initials", "SAI"},
         {"first_name", "lng_carlos"},
         {"last_name", "lng_sainz"},
         {"is_name_reversed", "0"}},
        {{"_metadata_", "zhou_guanyu"},
         {"stat_id", "58"},
         {"initials", "ZHO"},
         {"first_name", "lng_guanyu"},
         {"last_name", "lng_zhou"},
         {"is_name_reversed", "1"}},
        {{"_metadata_", "added_driver"},
         {"stat_id", "300"},
         {"initials", "ADD"},
         {"first_name", "Ada"},
         {"last_name", "default"}},
    };
    fake_db::texts = {{"lng_carlos", "Carlos"}, {"lng_sainz", "Sainz"}, {"lng_guanyu", "Guanyu"}, {"lng_zhou", "Zhou"}};
    SwoftyLiveCarDetail d{};
    d.have = SWOFTY_LIVE_HAVE_IDENTITY;
    auto sai = swofty::live::driver_identity(d);
    expect(sai && sai->code == "SAI" && sai->first_name == "Carlos" && sai->last_name == "Sainz" &&
               sai->label == "carlos_sainz-jr" && !sai->name_reversed,
           "driver id 0: SAI, Carlos Sainz, from the lng texts");
    d.driver_id = 58;
    auto zho = swofty::live::driver_identity(d);
    expect(zho && zho->code == "ZHO" && zho->last_name == "Zhou" && zho->name_reversed, "driver id 58: family name first");
    d.driver_id = 300;
    auto add = swofty::live::driver_identity(d);
    expect(add && add->code == "ADD" && add->first_name == "Ada" && add->last_name.empty(),
           "a 2026 id above 254 names its row; a stored string reads as is, \"default\" as empty");
    d.driver_id = 300 & 0xff;
    fake_db::rows.push_back({{"_metadata_", "stock_44"}, {"stat_id", "44"}, {"initials", "HAM"}});
    expect(!swofty::live::driver_identity(d), "a one-byte id two rows share is ambiguous");
    d.driver_id = 255;
    expect(!swofty::live::driver_identity(d), "255 (a network human, no stock ancestor) names no one");
    d.driver_id = 0;
    d.have = 0;
    expect(!swofty::live::driver_identity(d), "no identity bit, no driver");
    swofty::api = nullptr;
}

// Damage, temperatures, brake bias, differential and straight mode in every format, for the car in slot 2.
static void test_wheel_values()
{
    constexpr uint64_t NEW = SWOFTY_LIVE_HAVE_PART_DAMAGE | SWOFTY_LIVE_HAVE_BRAKE_DAMAGE | SWOFTY_LIVE_HAVE_TYRE_INNER_TEMP |
                             SWOFTY_LIVE_HAVE_BRAKE_BIAS | SWOFTY_LIVE_HAVE_DIFF_ON_THROTTLE | SWOFTY_LIVE_HAVE_STRAIGHT_MODE |
                             SWOFTY_LIVE_HAVE_ENGINE_TEMP;
    for (int format : {2024, 2025, 2026}) {
        const bool wide = format == 2026;
        const std::string f = std::to_string(format) + ": ";
        Bytes damage = packet(format, 10, format == 2024 ? 953 : wide ? 1133 : 1041);
        uint8_t *d = &damage[29 + 2 * (format == 2024 ? 42 : 46)];
        const size_t wings = format == 2024 ? 24 : 28;
        for (int i = 0; i < 4; i++)
            d[20 + i] = uint8_t(10 + i);
        for (int i = 0; i < 6; i++)
            d[wings + i] = uint8_t(31 + i);
        d[wings + 8] = 50;
        Bytes telemetry = packet(format, 6, wide ? 1448 : 1352);
        uint8_t *t = &telemetry[29 + 2 * (wide ? 59 : 60)];
        for (int i = 0; i < 4; i++)
            t[34 + i] = uint8_t(90 + i);
        t[38] = wide ? 118 : 0x2c;
        if (!wide)
            t[39] = 1;
        Bytes status = packet(format, 7, wide ? 1445 : 1239);
        status[29 + 2 * (wide ? 59 : 55) + 3] = 56;
        status[29 + 2 * (wide ? 59 : 55) + 4] = 1;
        Bytes setups = packet(format, 5, wide ? 1233 : 1133);
        setups[29 + 2 * 50 + 2] = 65;
        Bytes aero = packet(2026, 16, 269);
        uint8_t *a = &aero[29 + 2 * 10];
        a[0] = 1, a[1] = 1, a[8] = 1;
        put16(aero, 29 + 2 * 10 + 2, 412);

        udp::Source u;
        expect(feed(u, damage) && feed(u, telemetry) && feed(u, status) && feed(u, setups), f + "the four packets are read");
        if (wide)
            expect(feed(u, aero), "a Car Telemetry 2 packet is read");
        lv::Snapshot s = snapshot();
        merge(u, s);
        const SwoftyLiveCarDetail &out = s.details[2];
        const uint64_t want = wide ? NEW : NEW & ~SWOFTY_LIVE_HAVE_STRAIGHT_MODE;
        expect((out.have & NEW) == want && (s.cars[2].have & NEW) == want, f + "a have bit for each value the packets give");
        expect(out.front_wing_damage[0] == 31 && out.front_wing_damage[1] == 32 && out.rear_wing_damage == 33 &&
                   out.floor_damage == 34 && out.diffuser_damage == 35 && out.sidepod_damage == 36 && out.gearbox_damage == 50,
               f + "part damage");
        expect(out.brake_damage[0] == 10 && out.brake_damage[3] == 13, f + "brake damage per wheel");
        expect(out.tyre_inner_temp[0] == 90 && out.tyre_inner_temp[3] == 93, f + "tyre inner temperatures at entry+34");
        expect(out.engine_temp_c == (wide ? 118 : 300), f + "engine temperature, u8 in 2026 and u16 before");
        expect(out.brake_bias == 56 && out.diff_on_throttle == 65 && out.pit_limiter == 1,
               f + "brake bias, on-throttle differential and the pit limiter");
        if (wide)
            expect(out.straight_mode_active == 1 && out.straight_mode_available == 1 && out.straight_mode_distance_m == 412,
                   "2026: straight mode on, available, 412 m to the next zone");
        expect(!(s.details[1].have &
                 (SWOFTY_LIVE_HAVE_TYRE_INNER_TEMP | SWOFTY_LIVE_HAVE_BRAKE_BIAS | SWOFTY_LIVE_HAVE_DIFF_ON_THROTTLE |
                  SWOFTY_LIVE_HAVE_STRAIGHT_MODE | SWOFTY_LIVE_HAVE_ENGINE_TEMP)),
               f + "a car the game sends zeros for stays empty");

        lv::Snapshot late = snapshot();
        merge(u, late, 1000 + udp::STALE_MS + 1);
        expect(!(late.details[2].have & NEW), f + "packets older than five seconds leave the bits clear");

        udp::Source bad;
        for (const Bytes *b : {&damage, &telemetry, &status, &setups, &aero}) {
            Bytes shorter(b->begin(), b->end() - 1), longer = *b;
            longer.push_back(0);
            expect(!feed(bad, shorter) && !feed(bad, longer), f + "a packet of another size is not read");
        }
        lv::Snapshot none = snapshot();
        merge(bad, none);
        expect(!(none.details[2].have & NEW), f + "and fills nothing");
    }
    expect(!feed(*std::make_unique<udp::Source>(), packet(2025, 16, 269)), "Car Telemetry 2 is a 2026 packet only");

    udp::Source u;
    Bytes aero = packet(2026, 16, 269);
    aero[29 + 0] = 1;
    feed(u, aero);
    lv::Snapshot s = snapshot();
    merge(u, s);
    expect(!(s.details[0].have & SWOFTY_LIVE_HAVE_STRAIGHT_MODE), "a car without 2026 active aero has no straight mode");
}

static void test_forecast_and_overtake()
{
    for (int format : {2024, 2025, 2026}) {
        const std::string f = std::to_string(format) + ": ";
        udp::Source u;
        Bytes p = packet(format, 1, format == 2026 ? 926 : 753);
        p[155] = 2;
        const uint8_t samples[16] = {15, 0, 1, 30, 0, 22, 0, 5, 15, 10, 3, 28, 0, 21, 0, 60};
        std::memcpy(&p[156], samples, sizeof samples);
        feed(u, p);
        SwoftyLiveForecast out{};
        u.forecast(out, 1000);
        expect(out.size == sizeof out && out.version == SWOFTY_LIVE_VERSION && out.count == 2 && out.samples[0].minutes == 0 &&
                   out.samples[0].weather == 1 && out.samples[0].rain_percent == 5 && out.samples[1].session_type == 15 &&
                   out.samples[1].minutes == 10 && out.samples[1].weather == 3 && out.samples[1].rain_percent == 60,
               f + "two forecast samples: minutes, weather and rain");
        p[155] = 200;
        feed(u, p);
        u.forecast(out, 1000);
        expect(out.count == SWOFTY_LIVE_FORECAST_SAMPLES, f + "a sample count past 64 is cut");
        u.forecast(out, 1000 + udp::STALE_MS + 1);
        expect(!out.size && !out.count, f + "a stale Session packet gives no forecast");
    }

    udp::Source u;
    lv::Snapshot s = snapshot();
    merge(u, s);
    expect(!(s.ses.have & SWOFTY_LIVE_SHAVE_OVERTAKE), "no overtake state before race control says one");
    feed(u, event("OVEN", {}, 2026));
    merge(u, s);
    expect(swofty::live::overtake_enabled(s.ses) == true, "OVEN enables overtake mode");
    feed(u, event("OVDI", {}, 2026));
    s = snapshot();
    merge(u, s);
    expect((s.ses.have & SWOFTY_LIVE_SHAVE_OVERTAKE) && s.ses.overtake_enabled == 0, "OVDI disables it");
}

static void test_sdk_fake()
{
    swofty::fake::Live fake;
    SwoftyLiveSession &ses = fake.session();
    ses.have |= SWOFTY_LIVE_SHAVE_TOTAL_LAPS | SWOFTY_LIVE_SHAVE_TIME_LEFT;
    ses.total_laps = 44;
    ses.time_left_s = 61.5f;
    fake.install();
    auto s = swofty::live::session();
    expect(s && swofty::live::total_laps(*s) == 44u && swofty::live::time_left_s(*s) == 61.5f && !swofty::live::fastest_lap(*s) &&
               !swofty::live::drs_enabled(*s),
           "the fake live session gives total laps and time left, and nothing it does not set");
    fake.uninstall();
}

int main()
{
    test_session();
    test_mfd();
    test_suggested_gear();
    test_hud_inputs_from_memory();
    test_agreement();
    test_hud_guard();
    test_cars();
    test_wheel_values();
    test_forecast_and_overtake();
    test_sector_bests();
    test_classification();
    test_sector_bests_2026();
    test_classification_2026();
    test_messages();
    test_broadcast_moments();
    test_fastest_from_memory();
    test_start_reaction();
    test_points();
    test_hud();
    test_pause_clock();
    test_identity();
    test_sdk_fake();
    printf("%s\n", fails ? "FAILED" : "all passed");
    return fails ? 1 : 0;
}
