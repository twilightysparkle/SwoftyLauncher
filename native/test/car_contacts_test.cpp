// Host-native unit test for the core's car contacts (native/src/core/hooks/car_contacts_logic.hpp) and the SDK's
// contacts header. Built and run by native/test/run_tests.sh car_contacts.

#include "core/hooks/car_contacts_logic.hpp"

#include <swofty/systems/contacts.hpp>

#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <thread>
#include <vector>

namespace cc = swofty_core::hooks::car_contacts;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static_assert(offsetof(SwoftyWorldContact, handle) == 8 && offsetof(SwoftyWorldContact, material) == 16 &&
              offsetof(SwoftyWorldContact, point) == 24 && offsetof(SwoftyWorldContact, normal) == 40 &&
              offsetof(SwoftyWorldContact, velocity) == 56 && offsetof(SwoftyWorldContact, centre) == 72 &&
              offsetof(SwoftyWorldContact, arm) == 88 && offsetof(SwoftyWorldContact, inverse_inertia) == 104 &&
              offsetof(SwoftyWorldContact, inverse_mass) == 152 && offsetof(SwoftyWorldContact, effective_mass) == 156 &&
              sizeof(SwoftyWorldContact) == 160);
static_assert(offsetof(SwoftyDamageHit, impulse) == 20 && offsetof(SwoftyDamageHit, point) == 24 &&
              offsetof(SwoftyDamageHit, normal) == 40 && offsetof(SwoftyDamageHit, velocity) == 56 &&
              sizeof(SwoftyDamageHit) == 72);
static_assert(offsetof(SwoftyContactOps, add_impulse) == 32 && offsetof(SwoftyContactOps, state) == 40 &&
              offsetof(SwoftyContactOps, on_damage) == 48 && offsetof(SwoftyContactOps, off_damage) == 56 &&
              sizeof(SwoftyContactOps) == 64);
static_assert(cc::material("SCON") == SWOFTY_MATERIAL('S', 'C', 'O', 'N') && cc::material("CARB") == 0x42524143u);
static_assert(swofty::contacts::material("TYRW") == cc::material("TYRW"));

// A fake address space: addresses BASE.. map onto one buffer.
struct Memory {
    static constexpr uintptr_t BASE = 0x10000;
    std::vector<uint8_t> bytes = std::vector<uint8_t>(0x8000);
    uintptr_t next = BASE;

    uintptr_t alloc(size_t n)
    {
        uintptr_t at = (next + 15) & ~uintptr_t(15);
        next = at + n;
        return at;
    }
    template <class T> void put(uintptr_t at, T v) { std::memcpy(&bytes[at - BASE], &v, sizeof v); }
    template <class T> T get(uintptr_t at) const
    {
        T v;
        std::memcpy(&v, &bytes[at - BASE], sizeof v);
        return v;
    }
    void put3(uintptr_t at, float x, float y, float z) { put(at, x), put(at + 4, y), put(at + 8, z); }
    // A rigid body as Ne_PhysWorld_CreateRigidBody leaves it: the centre at +0x180 and +0x378 pointing at it.
    void centre(uintptr_t body, float x, float y, float z)
    {
        put3(body + cc::BODY_CENTRE, x, y, z);
        put(body + cc::BODY_CENTRE_PTR, body + cc::BODY_CENTRE);
    }
    // An 800 kg body with a diagonal world inverse inertia.
    void mass(uintptr_t body, float ix, float iy, float iz)
    {
        put(body + cc::BODY_INVERSE_MASS, 1 / 800.0f);
        put(body + cc::BODY_INVERSE_INERTIA, ix);
        put(body + cc::BODY_INVERSE_INERTIA + 0x14, iy);
        put(body + cc::BODY_INVERSE_INERTIA + 0x28, iz);
    }
    bool read(uintptr_t at, void *out, size_t n) const
    {
        if (at < BASE || at + n > BASE + bytes.size())
            return false;
        std::memcpy(out, &bytes[at - BASE], n);
        return true;
    }
    auto reader() const
    {
        return [this](uintptr_t at, void *out, size_t n) { return read(at, out, n); };
    }
};

struct Scene {
    Memory m;
    uintptr_t record, car_object, wall_object, car_live, car_body, prop_body, tag_carb, tag_scon, tag_carw;
    cc::Layout layout;

    Scene()
    {
        record = m.alloc(0x100);
        car_object = m.alloc(0x40);
        wall_object = m.alloc(0x40);
        car_live = m.alloc(0x600);
        car_body = m.alloc(0x480);
        prop_body = m.alloc(0x480);
        tag_carb = m.alloc(4), tag_scon = m.alloc(4), tag_carw = m.alloc(4);
        m.put(tag_carb, cc::material("CARB"));
        m.put(tag_scon, cc::material("SCON"));
        m.put(tag_carw, cc::material("CARW"));
        layout.body.hops[0] = 0x10, layout.body.count = 1;
        layout.car.hops[0] = 0x18, layout.car.count = 1;
        m.put(car_object + 0x10, car_body);
        m.put(car_object + 0x18, car_live);
        m.put(car_live + cc::CAR_VEHICLE_ID, uint8_t(7));
        m.put(record + cc::CONTACT_OBJECT_A, wall_object);
        m.put(record + cc::CONTACT_OBJECT_B, car_object);
        m.put(record + cc::CONTACT_TAG_A, tag_scon);
        m.put(record + cc::CONTACT_TAG_B, tag_carb);
        m.put3(record + cc::CONTACT_POINT, 10, 0.5f, 3);
        m.put3(record + cc::CONTACT_NORMAL, -1, 0, 0);
        m.put3(car_body + cc::BODY_LINEAR, 40, 0, 2);
        m.put3(car_body + cc::BODY_ANGULAR, 0, 1, 0);
        m.centre(car_body, 10, 0.5f, 2);
        m.mass(car_body, 1 / 1000.0f, 1 / 400.0f, 1 / 2000.0f);
        m.put3(prop_body + cc::BODY_LINEAR, 5, 0, 0);
        m.centre(prop_body, 11, 0.5f, 3);
    }
};

static bool near(float a, float b) { return std::fabs(a - b) < 1e-4f; }

static void test_decode()
{
    Scene s;
    SwoftyWorldContact c{};
    bool ok = cc::decode(s.record, s.layout, s.m.reader(), c);
    expect(ok && c.car == 7 && c.handle == reinterpret_cast<void *>(s.car_live), "decode: the car side's vehicle id and CarLive");
    expect(c.material == cc::material("SCON") && c.part == cc::material("CARB"), "decode: the wall's code and the car's own");
    expect(near(c.point[0], 10) && near(c.point[2], 3) && near(c.normal[0], 1),
           "decode: the point, and the normal turned toward the car on side B");
    // v + w x (p - c): (40,0,2) + (0,1,0) x (0,0,1) = (40,0,2) + (1,0,0)
    expect(near(c.velocity[0], 41) && near(c.velocity[1], 0) && near(c.velocity[2], 2),
           "decode: the car's velocity at the point against static track");
    expect(near(c.centre[0], 10) && near(c.centre[2], 2) && near(c.arm[0], 0) && near(c.arm[2], 1),
           "decode: the car's centre of mass and the point's arm from it");
    expect(near(c.inverse_mass, 1 / 800.0f) && near(c.inverse_inertia[1][1], 1 / 400.0f) && c.inverse_inertia[0][1] == 0,
           "decode: the car body's inverse mass and world inverse inertia");
    // r x n = (0,0,1) x (1,0,0) = (0,1,0): 1 / (1/800 + 1/400)
    expect(std::fabs(c.effective_mass - 800.0f / 3) < 1e-2f, "decode: the effective mass along the normal at the point");

    s.m.put3(s.record + cc::CONTACT_NORMAL, 0, 0, 2);
    expect(cc::decode(s.record, s.layout, s.m.reader(), c) && near(c.normal[2], -1) && near(c.normal[0], 0),
           "decode: the normal is made unit length and, with the car on side B, negated");
    s.m.put(s.record + cc::CONTACT_OBJECT_A, s.car_object);
    s.m.put(s.record + cc::CONTACT_OBJECT_B, s.wall_object);
    s.m.put(s.record + cc::CONTACT_TAG_A, s.tag_carb);
    s.m.put(s.record + cc::CONTACT_TAG_B, s.tag_scon);
    expect(cc::decode(s.record, s.layout, s.m.reader(), c) && near(c.normal[2], 1) && c.material == cc::material("SCON"),
           "decode: with the car on side A the normal is kept (it points from B into A)");
    s.m.put(s.record + cc::CONTACT_OBJECT_A, s.wall_object);
    s.m.put(s.record + cc::CONTACT_OBJECT_B, s.car_object);
    s.m.put(s.record + cc::CONTACT_TAG_A, s.tag_scon);
    s.m.put(s.record + cc::CONTACT_TAG_B, s.tag_carb);
    s.m.put3(s.record + cc::CONTACT_NORMAL, 0, 0, 0);
    expect(!cc::decode(s.record, s.layout, s.m.reader(), c), "decode: a zero normal is refused");
    s.m.put3(s.record + cc::CONTACT_NORMAL, -1, 0, 0);
    s.m.put(s.car_body + cc::BODY_INVERSE_MASS, -1.0f);
    expect(!cc::decode(s.record, s.layout, s.m.reader(), c), "decode: a negative inverse mass is refused");
    s.m.put(s.car_body + cc::BODY_INVERSE_MASS, 1 / 800.0f);

    s.m.put(s.wall_object + 0x10, s.prop_body);
    ok = cc::decode(s.record, s.layout, s.m.reader(), c);
    expect(ok && near(c.velocity[0], 36), "decode: a moving prop's velocity is taken off");

    s.m.put(s.record + cc::CONTACT_FLAGS, uint8_t(1));
    expect(!cc::decode(s.record, s.layout, s.m.reader(), c), "decode: a contact the game drops is not passed");
    s.m.put(s.record + cc::CONTACT_FLAGS, uint8_t(2));
    expect(cc::decode(s.record, s.layout, s.m.reader(), c), "decode: other flag bits do not drop it");
    s.m.put(s.record + cc::CONTACT_FLAGS, uint8_t(0));

    s.m.put(s.record + cc::CONTACT_TAG_A, s.tag_carw);
    expect(!cc::decode(s.record, s.layout, s.m.reader(), c), "decode: car against car is not a world contact");
    s.m.put(s.record + cc::CONTACT_TAG_A, s.tag_scon);
    s.m.put(s.record + cc::CONTACT_TAG_B, s.tag_scon);
    expect(!cc::decode(s.record, s.layout, s.m.reader(), c), "decode: no car side, no contact");
    s.m.put(s.record + cc::CONTACT_TAG_B, s.tag_carb);
    s.m.put3(s.record + cc::CONTACT_NORMAL, NAN, 0, 0);
    expect(!cc::decode(s.record, s.layout, s.m.reader(), c), "decode: a normal that is not finite is refused");
    s.m.put3(s.record + cc::CONTACT_NORMAL, -1, 0, 0);
    s.m.put(s.car_object + 0x18, uintptr_t(0x7fff0000));
    expect(!cc::decode(s.record, s.layout, s.m.reader(), c), "decode: a car chain that does not read is refused");
    cc::Layout none;
    expect(!cc::decode(s.record, none, s.m.reader(), c), "decode: no car chain, no contact");
}

// body+0x378 is a pointer to the centre (V1), not the vector: the centre is read through it, wherever it points.
static void test_centre()
{
    Memory m;
    uintptr_t body = m.alloc(0x480), elsewhere = m.alloc(0x10);
    m.centre(body, 100, 1, 50);
    cc::Vec c;
    expect(cc::centre_of(body, m.reader(), c) && near(c.x, 100) && near(c.y, 1) && near(c.z, 50),
           "centre: read through the pointer at +0x378");
    m.put3(elsewhere, -3, 4, 5);
    m.put(body + cc::BODY_CENTRE_PTR, elsewhere);
    expect(cc::centre_of(body, m.reader(), c) && near(c.x, -3) && near(c.z, 5), "centre: the pointer is followed, not assumed");
    m.put(body + cc::BODY_CENTRE_PTR, uintptr_t(0));
    expect(!cc::centre_of(body, m.reader(), c), "centre: a null pointer gives no centre");

    m.put(body + cc::BODY_CENTRE_PTR, body + cc::BODY_CENTRE);
    m.put3(body + cc::BODY_ANGULAR, 0, 1, 0);
    cc::Vec v = cc::velocity_at(body, {100, 1, 51}, m.reader());
    expect(near(v.x, 1) && near(v.y, 0) && near(v.z, 0), "centre: w x (p - c) uses the centre the pointer gives");
}

static void test_exit_record()
{
    const uintptr_t rec = 0x2000a0, world = 0x500000, other = 0x200140;
    expect(cc::exit_record(rec, 0x1234, rec) == rec, "exit: a record the modifier ran on comes from rsi");
    expect(cc::exit_record(world, rec, rec) == rec, "exit: the early out on a stale slot takes rcx");
    expect(!cc::exit_record(world, other, rec), "exit: neither register holds the slot's record, nothing");
    expect(!cc::exit_record(rec, rec, 0), "exit: an empty slot gives nothing");
}

static int seen = 0;
static void count_sink(void *ctx, const SwoftyWorldContact *c) { seen += *static_cast<int *>(ctx) * int(c->car); }

static void test_sinks()
{
    cc::Sinks sinks;
    int one = 1, ten = 10;
    uint32_t a = 0, b = 0, t = 0;
    expect(!sinks.any() && sinks.add(nullptr, nullptr, &t) == SWOFTY_ASSET_INVALID, "sinks: empty, and no function refused");
    expect(sinks.add(count_sink, &one, &a) == SWOFTY_ASSET_OK && sinks.add(count_sink, &ten, &b) == SWOFTY_ASSET_OK &&
               sinks.any(),
           "sinks: two subscribers");
    SwoftyWorldContact c{};
    c.car = 2;
    sinks.fire(c);
    expect(seen == 22, "sinks: both run with their own context");
    expect(sinks.remove(a) == SWOFTY_ASSET_OK && sinks.remove(a) == SWOFTY_ASSET_INVALID, "sinks: a token removes once");
    seen = 0;
    sinks.fire(c);
    expect(seen == 20, "sinks: a removed subscriber no longer runs");
    uint32_t again = 0;
    sinks.add(count_sink, &one, &again);
    expect(again != a && sinks.remove(a) == SWOFTY_ASSET_INVALID, "sinks: a reused slot does not answer the old token");
    int added = 0;
    for (int i = 0; i < 10; i++)
        added += sinks.add(count_sink, &one, &t) == SWOFTY_ASSET_OK;
    expect(added == 6 && sinks.add(count_sink, &one, &t) == SWOFTY_REFUSED, "sinks: eight slots, then refused");
}

static void test_queue()
{
    cc::ImpulseQueue<8> q;
    cc::Impulse v;
    for (uint32_t i = 0; i < 8; i++) {
        v.car = i;
        q.push(v);
    }
    v.car = 99;
    expect(!q.push(v) && q.dropped() == 1, "queue: a full queue drops and counts");
    std::vector<uint32_t> order;
    uint32_t n = q.drain([&](const cc::Impulse &i) { order.push_back(i.car); });
    expect(n == 8 && order.front() == 0 && order.back() == 7, "queue: drained in push order");
    expect(q.drain([](const cc::Impulse &) {}) == 0, "queue: empty after a drain");
    for (uint32_t i = 0; i < 20; i++) {
        v.car = i;
        q.push(v);
        q.drain([](const cc::Impulse &) {});
    }
    expect(q.dropped() == 1, "queue: slots are reused after a drain");

    cc::ImpulseQueue<512> big;
    std::atomic<uint32_t> taken{0};
    std::atomic<bool> done{false};
    std::thread consumer([&] {
        while (!done.load())
            taken += big.drain([](const cc::Impulse &) {});
        taken += big.drain([](const cc::Impulse &) {});
    });
    std::vector<std::thread> producers;
    for (int t = 0; t < 4; t++)
        producers.emplace_back([&] {
            cc::Impulse x;
            for (int i = 0; i < 20000; i++)
                big.push(x);
        });
    for (auto &p : producers)
        p.join();
    done = true;
    consumer.join();
    expect(taken.load() + big.dropped() == 80000, "queue: four producers and a consumer lose nothing uncounted");
}

static void test_apply()
{
    Memory m;
    uintptr_t live = m.alloc(0x600), chassis = m.alloc(0x400), handle = m.alloc(0x40), body = m.alloc(0x480);
    m.put(live + cc::CAR_CHASSIS, chassis);
    m.put(chassis + cc::CHASSIS_BODY_HANDLE, handle);
    m.put(handle + cc::HANDLE_BODY, body);
    m.centre(body, 100, 1, 50);
    auto slot = [&](uint32_t car) { return car == 3 ? live : uintptr_t(0); };
    void *applied_body = nullptr;
    bool aligned = false;
    float j0 = 0;
    auto apply = [&](void *b, const float *j, const float *p) {
        applied_body = b;
        aligned = (reinterpret_cast<uintptr_t>(j) & 15) == 0 && (reinterpret_cast<uintptr_t>(p) & 15) == 0;
        j0 = j[0];
    };
    cc::Impulse v;
    v.car = 3;
    v.handle = reinterpret_cast<void *>(live);
    v.j[0] = 500;
    v.p[0] = 101, v.p[1] = 1, v.p[2] = 50;
    expect(cc::apply(v, m.reader(), slot, apply) && applied_body == reinterpret_cast<void *>(body) && aligned && j0 == 500,
           "apply: the car's body gets the impulse, 16-byte aligned");
    applied_body = nullptr;
    v.handle = reinterpret_cast<void *>(live + 8);
    expect(!cc::apply(v, m.reader(), slot, apply) && !applied_body, "apply: a car that left its slot gets nothing");
    v.handle = reinterpret_cast<void *>(live);
    v.p[0] = 120;
    expect(!cc::apply(v, m.reader(), slot, apply) && !applied_body, "apply: a point 20 m from the car is dropped");
    float ok_j[3] = {1, 2, 3}, nan_j[3] = {NAN, 0, 0}, big_j[3] = {3e5f, 0, 0}, p[3] = {0, 0, 0};
    expect(cc::sane(ok_j, p) && !cc::sane(nan_j, p) && !cc::sane(big_j, p), "sane: finite and at most 2e5 N s");
}

struct HitScene {
    Memory m;
    uintptr_t info, live, chassis, handle, body, point, normal, own, other;

    HitScene()
    {
        info = m.alloc(0x48), live = m.alloc(0x600), chassis = m.alloc(0x400), handle = m.alloc(0x40);
        body = m.alloc(0x480), point = m.alloc(0x10), normal = m.alloc(0x10), own = m.alloc(0x60), other = m.alloc(0x60);
        m.put(live + cc::CAR_VEHICLE_ID, uint8_t(5));
        m.put(live + cc::CAR_CHASSIS, chassis);
        m.put(chassis + cc::CHASSIS_BODY_HANDLE, handle);
        m.put(handle + cc::HANDLE_BODY, body);
        m.centre(body, 0, 0.3f, 0);
        m.mass(body, 1 / 1000.0f, 1 / 400.0f, 1 / 2000.0f);
        m.put3(body + cc::BODY_LINEAR, 0, 0, 60);
        m.put3(point, 0.9f, 0.3f, 1);
        m.put3(normal, 1, 0, 0);
        m.put(own, cc::material("CARB"));
        m.put(other, cc::material("SCON"));
        m.put(info + cc::INFO_CAR, live);
        m.put(info + cc::INFO_POINT, point);
        m.put(info + cc::INFO_NORMAL, normal);
        m.put(info + cc::INFO_OWN_MATERIAL, own);
        m.put(info + cc::INFO_OTHER_MATERIAL, other);
        m.put(info + cc::INFO_IMPULSE, 4000.0f);
        m.put(info + cc::INFO_OTHER_CAR, cc::NO_CAR);
    }
    auto writer()
    {
        return [this](uintptr_t at, float v) { m.put(at, v); };
    }
};

static void test_decode_hit()
{
    HitScene s;
    SwoftyDamageHit h{};
    expect(cc::decode_hit(s.info, SWOFTY_DAMAGE_BODY, s.m.reader(), h) && h.car == 5 && h.system == SWOFTY_DAMAGE_BODY &&
               h.material == cc::material("SCON") && h.part == cc::material("CARB") && h.impulse == 4000,
           "hit: car, system, both materials and the game's impulse");
    expect(near(h.point[0], 0.9f) && near(h.normal[0], 1) && near(h.velocity[2], 60),
           "hit: the game's normal (from the other side toward the car) and the car's velocity at the point");
    s.m.put(s.info + cc::INFO_OTHER_CAR, uint8_t(3));
    expect(!cc::decode_hit(s.info, SWOFTY_DAMAGE_BODY, s.m.reader(), h), "hit: car against car is not a world hit");
    s.m.put(s.info + cc::INFO_OTHER_CAR, cc::NO_CAR);
    s.m.put3(s.normal, 0, 0, 2);
    expect(cc::decode_hit(s.info, SWOFTY_DAMAGE_BODY, s.m.reader(), h) && near(h.normal[2], 1) && near(h.normal[0], 0),
           "hit: the normal is made unit length, never turned");
    s.m.put3(s.normal, 0, 0, 0);
    expect(!cc::decode_hit(s.info, SWOFTY_DAMAGE_BODY, s.m.reader(), h), "hit: a zero normal is refused");
    s.m.put3(s.normal, 1, 0, 0);
    s.m.put(s.info + cc::INFO_IMPULSE, NAN);
    expect(!cc::decode_hit(s.info, SWOFTY_DAMAGE_BODY, s.m.reader(), h), "hit: an impulse that is not finite is refused");
    s.m.put(s.info + cc::INFO_IMPULSE, 4000.0f);
    s.m.put(s.chassis + cc::CHASSIS_BODY_HANDLE, uintptr_t(0));
    expect(!cc::decode_hit(s.info, SWOFTY_DAMAGE_BODY, s.m.reader(), h), "hit: a car whose body does not read is refused");
}

static float half(void *, const SwoftyDamageHit *h) { return h->system == SWOFTY_DAMAGE_BODY ? 0.5f : 1; }
static float times(void *ctx, const SwoftyDamageHit *) { return *static_cast<float *>(ctx); }

static void test_damage()
{
    HitScene s;
    cc::DamageHandlers h;
    uint32_t a = 0, b = 0, t = 0;
    float seen_by_game = 0;
    auto call = [&] { seen_by_game = s.m.get<float>(s.info + cc::INFO_IMPULSE); };
    cc::scaled_damage(h, s.info, SWOFTY_DAMAGE_BODY, s.m.reader(), s.writer(), call);
    expect(seen_by_game == 4000, "damage: no handler, the game's impulse");
    expect(h.add(nullptr, nullptr, &t) == SWOFTY_ASSET_INVALID && h.add(half, nullptr, &a) == SWOFTY_ASSET_OK,
           "damage: a handler is added, none without a function");
    cc::scaled_damage(h, s.info, SWOFTY_DAMAGE_BODY, s.m.reader(), s.writer(), call);
    expect(seen_by_game == 2000 && s.m.get<float>(s.info + cc::INFO_IMPULSE) == 4000,
           "damage: the system sees the scaled impulse and the listeners after it the game's");
    cc::scaled_damage(h, s.info, SWOFTY_DAMAGE_SUSPENSION, s.m.reader(), s.writer(), call);
    expect(seen_by_game == 4000, "damage: a handler can scale one system and leave another");
    float three = 3;
    h.add(times, &three, &b);
    cc::scaled_damage(h, s.info, SWOFTY_DAMAGE_BODY, s.m.reader(), s.writer(), call);
    expect(seen_by_game == 6000, "damage: the handlers' scales multiply");
    float big = 1e9f, nan = NAN, neg = -2;
    SwoftyDamageHit hit{};
    hit.system = SWOFTY_DAMAGE_FRONT_WING;
    three = big;
    expect(h.scale(hit) == cc::MAX_DAMAGE_SCALE, "damage: a scale is held to 10");
    three = nan;
    expect(h.scale(hit) == 1, "damage: a scale that is not finite leaves the impulse");
    three = neg;
    expect(h.scale(hit) == 0, "damage: a negative scale is 0");
    float ten = 10;
    uint32_t c = 0;
    three = 10;
    h.add(times, &ten, &c);
    expect(h.scale(hit) == cc::MAX_DAMAGE_SCALE, "damage: the product is held to 10 too");
    s.m.put(s.info + cc::INFO_OTHER_CAR, uint8_t(2));
    cc::scaled_damage(h, s.info, SWOFTY_DAMAGE_BODY, s.m.reader(), s.writer(), call);
    expect(seen_by_game == 4000, "damage: a car-vs-car hit is not scaled");
    expect(h.remove(a) == SWOFTY_ASSET_OK && h.remove(a) == SWOFTY_ASSET_INVALID && h.remove(b) == SWOFTY_ASSET_OK &&
               h.remove(c) == SWOFTY_ASSET_OK && !h.any(),
           "damage: a token removes once");
}

// Car_SuspensionDamage_OnCollision adds Front/RearDamageScale x info+0x38 x multiplier x ramp to one wheel's
// accumulator; this stand-in does the same, so the scaled impulse shows in what it adds.
static void test_suspension()
{
    HitScene s;
    uintptr_t susp = s.m.alloc(0x140);
    constexpr uintptr_t FRONT_LEFT = 0x138;
    s.m.put(susp + FRONT_LEFT, 0.25f);
    auto game = [&] {
        float added = 0.5f * s.m.get<float>(s.info + cc::INFO_IMPULSE) * 1e-4f;
        s.m.put(susp + FRONT_LEFT, s.m.get<float>(susp + FRONT_LEFT) + added);
    };
    cc::DamageHandlers h;
    uint32_t t = 0;
    float two = 2;
    h.add(times, &two, &t);
    cc::scaled_damage(h, s.info, SWOFTY_DAMAGE_SUSPENSION, s.m.reader(), s.writer(), game);
    expect(near(s.m.get<float>(susp + FRONT_LEFT), 0.25f + 0.4f) && s.m.get<float>(s.info + cc::INFO_IMPULSE) == 4000,
           "suspension: the system adds damage for twice the impulse, and the listeners after it see the game's");
    two = 0;
    cc::scaled_damage(h, s.info, SWOFTY_DAMAGE_SUSPENSION, s.m.reader(), s.writer(), game);
    expect(near(s.m.get<float>(susp + FRONT_LEFT), 0.65f), "suspension: a scale of 0 adds nothing");
    s.m.put(s.info + cc::INFO_OTHER_CAR, uint8_t(1));
    cc::scaled_damage(h, s.info, SWOFTY_DAMAGE_SUSPENSION, s.m.reader(), s.writer(), game);
    expect(near(s.m.get<float>(susp + FRONT_LEFT), 0.85f), "suspension: a car-vs-car hit is left as the game has it");
}

static int fake_available() { return 1; }
static uint32_t last_car = 0;
static float last_j[4], last_p[4];
static bool last_aligned = false;
static int fake_add(uint32_t car, const void *, const float *j, const float *p)
{
    last_car = car;
    std::memcpy(last_j, j, sizeof last_j);
    std::memcpy(last_p, p, sizeof last_p);
    last_aligned = (reinterpret_cast<uintptr_t>(j) & 15) == 0 && (reinterpret_cast<uintptr_t>(p) & 15) == 0;
    return SWOFTY_REFUSED;
}
static int fake_subscribe(const char *, SwoftyWorldContactFn, void *, uint32_t *token)
{
    *token = 0x105;
    return SWOFTY_ASSET_OK;
}
static uint32_t unsubscribed = 0;
static int fake_unsubscribe(uint32_t token)
{
    unsubscribed = token;
    return SWOFTY_ASSET_OK;
}
static int fake_state(uint32_t part) { return part == SWOFTY_CONTACT_PART_DAMAGE ? SWOFTY_ASSET_UNAVAILABLE : SWOFTY_ASSET_OK; }
static int fake_on_damage(const char *, SwoftyDamageScaleFn, void *, uint32_t *token)
{
    *token = 0x207;
    return SWOFTY_ASSET_OK;
}
static uint32_t off_damaged = 0;
static int fake_off_damage(uint32_t token)
{
    off_damaged = token;
    return SWOFTY_ASSET_OK;
}

static void test_sdk()
{
    namespace ct = swofty::contacts;
    expect(!ct::available() && ct::add_impulse(0, nullptr, {1, 0, 0}, {0, 0, 0}) == ct::Result::unavailable,
           "sdk: no core table, unavailable");
    expect(ct::state(ct::Part::contacts) == ct::Result::unavailable, "sdk: no core table, every part unavailable");
    SwoftyContactOps ops{SWOFTY_CONTACT_OPS_VERSION,
                         fake_available,
                         fake_subscribe,
                         fake_unsubscribe,
                         fake_add,
                         fake_state,
                         fake_on_damage,
                         fake_off_damage};
    ct::set_table(&ops);
    expect(ct::state(ct::Part::contacts) == ct::Result::ok && ct::state(ct::Part::damage) == ct::Result::unavailable,
           "sdk: state passes each part's answer");
    {
        ct::Result r = ct::Result::invalid;
        auto sub = ct::on_damage("test", half, nullptr, &r);
        expect(bool(sub) && r == ct::Result::ok, "sdk: on_damage holds the token");
    }
    expect(off_damaged == 0x207, "sdk: the damage subscription removes its handler when destroyed");
    SwoftyContactOps v1 = ops;
    v1.version = 1;
    ct::set_table(&v1);
    expect(ct::state(ct::Part::contacts) == ct::Result::unavailable && !ct::on_damage("test", half),
           "sdk: a version 1 core has no state or damage hits");
    ct::set_table(&ops);
    expect(ct::add_impulse(4, nullptr, {1, 2, 3}, {4, 5, 6}) == ct::Result::refused && last_car == 4 && last_j[2] == 3 &&
               last_p[0] == 4 && last_aligned,
           "sdk: add_impulse passes aligned vectors and maps SWOFTY_REFUSED");
    {
        ct::Result r = ct::Result::invalid;
        auto sub = ct::on_world_contact("test", count_sink, nullptr, &r);
        expect(bool(sub) && r == ct::Result::ok, "sdk: on_world_contact holds the token");
    }
    expect(unsubscribed == 0x105, "sdk: the subscription unsubscribes when destroyed");
    ct::set_table(nullptr);
}

int main()
{
    setvbuf(stdout, nullptr, _IONBF, 0);
    test_decode();
    test_centre();
    test_exit_record();
    test_sinks();
    test_queue();
    test_apply();
    test_decode_hit();
    test_damage();
    test_suspension();
    test_sdk();
    std::printf("%s: %d failure(s)\n", failed ? "FAIL" : "ok", failed);
    return failed ? 1 : 0;
}
