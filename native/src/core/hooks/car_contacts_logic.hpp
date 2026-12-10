#pragma once

#include <atomic>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>

#include <swofty_api.h>

// Car-vs-world contacts and deferred impulses (SwoftyContactOps). The game hands every contact that has a car body or
// wheel on one side to Car_Contact_ModifyVehicle before its solver runs; the core reads the record at that function's
// exit (site_Car_ContactModify_Exit, physics job threads) and hands it to each subscriber. An impulse an addon adds is
// queued and applied with Ne_PhysBody_ApplyImpulse after Ne_PhysUpdateStage_FinishStepNotifyBodies, once the world's
// step is done, so no body is written while a step integrates it. Everything here runs on physics threads: fixed
// arrays, atomics, no locks, no allocations.

namespace swofty_core::hooks::car_contacts {

constexpr uintptr_t CONTACT_FLAGS = 0x32, CONTACT_OBJECT_A = 0x38, CONTACT_OBJECT_B = 0x40, CONTACT_TAG_A = 0x48,
                    CONTACT_TAG_B = 0x50, CONTACT_POINT = 0x70, CONTACT_NORMAL = 0x80;
// body+0x378 is a pointer to the world centre of mass (body+0x180 on every body Ne_PhysWorld_CreateRigidBody makes),
// not the vector itself.
constexpr uintptr_t BODY_INVERSE_INERTIA = 0xd0, BODY_CENTRE = 0x180, BODY_ANGULAR = 0x210, BODY_LINEAR = 0x220,
                    BODY_CENTRE_PTR = 0x378, BODY_INVERSE_MASS = 0x438;
constexpr uintptr_t CAR_VEHICLE_ID = 0xe8, CAR_CHASSIS = 0x558, CHASSIS_BODY_HANDLE = 0x340, HANDLE_BODY = 0x18;

constexpr uint32_t MAX_SINKS = 8, MAX_HOPS = 6, QUEUE_SLOTS = 512;
constexpr float MAX_IMPULSE = 2.0e5f, MAX_ARM = 10.0f;

constexpr uint32_t material(const char (&code)[5])
{
    return uint32_t(uint8_t(code[0])) | uint32_t(uint8_t(code[1])) << 8 | uint32_t(uint8_t(code[2])) << 16 |
           uint32_t(uint8_t(code[3])) << 24;
}

constexpr uint32_t CAR_BODY = material("CARB"), CAR_WHEEL = material("CARW");

constexpr bool is_car(uint32_t tag) { return tag == CAR_BODY || tag == CAR_WHEEL; }

// A pointer chain from a collider object: each hop reads the pointer at base + offset.
struct Chain {
    uintptr_t hops[MAX_HOPS] = {};
    uint32_t count = 0;
};

// Where a collider leads: its rigid body (null for static track geometry) and, for a car's own collider, its CarLive.
struct Layout {
    Chain body, car;
};

template <class Read> uintptr_t follow(uintptr_t base, const Chain &c, Read &&read)
{
    if (!c.count)
        return 0;
    for (uint32_t i = 0; i < c.count && base; i++) {
        uintptr_t next = 0;
        if (!read(base + c.hops[i], &next, sizeof next))
            return 0;
        base = next;
    }
    return base;
}

struct Vec {
    float x = 0, y = 0, z = 0;
};

inline Vec sub(Vec a, Vec b) { return {a.x - b.x, a.y - b.y, a.z - b.z}; }
inline float dot(Vec a, Vec b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
inline Vec cross(Vec a, Vec b) { return {a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x}; }
inline bool finite(Vec v) { return std::isfinite(v.x) && std::isfinite(v.y) && std::isfinite(v.z); }
inline float length(Vec v) { return std::sqrt(v.x * v.x + v.y * v.y + v.z * v.z); }

template <class Read> bool read_vec(uintptr_t at, Read &&read, Vec &out)
{
    float f[3];
    if (!read(at, f, sizeof f))
        return false;
    out = {f[0], f[1], f[2]};
    return finite(out);
}

template <class Read> bool centre_of(uintptr_t body, Read &&read, Vec &out)
{
    uintptr_t at = 0;
    return body && read(body + BODY_CENTRE_PTR, &at, sizeof at) && at && read_vec(at, read, out);
}

// What the game's own impulse function (Ne_PhysBody_ApplyImpulse) reads of a body: the inverse mass (+0x438), the
// world inverse inertia rows (+0xd0, +0xe0, +0xf0) and the centre through +0x378.
struct Body {
    Vec centre, linear, angular;
    float inverse_mass = 0;
    float inverse_inertia[3][4] = {};
};

template <class Read> bool read_body(uintptr_t body, Read &&read, Body &out)
{
    if (!body || !centre_of(body, read, out.centre) || !read_vec(body + BODY_LINEAR, read, out.linear) ||
        !read_vec(body + BODY_ANGULAR, read, out.angular) ||
        !read(body + BODY_INVERSE_MASS, &out.inverse_mass, sizeof out.inverse_mass) || !std::isfinite(out.inverse_mass) ||
        out.inverse_mass < 0)
        return false;
    for (uintptr_t r = 0; r < 3; r++) {
        Vec row;
        if (!read_vec(body + BODY_INVERSE_INERTIA + 0x10 * r, read, row))
            return false;
        out.inverse_inertia[r][0] = row.x, out.inverse_inertia[r][1] = row.y, out.inverse_inertia[r][2] = row.z;
    }
    return true;
}

inline Vec point_velocity(const Body &b, Vec p)
{
    Vec r = cross(b.angular, sub(p, b.centre));
    return {b.linear.x + r.x, b.linear.y + r.y, b.linear.z + r.z};
}

// The mass a body presents at arm r along the unit normal n: 1 / (1/m + (r x n) . I^-1 (r x n)); 0 for none.
inline float effective_mass(const Body &b, Vec r, Vec n)
{
    Vec a = cross(r, n);
    const float (*I)[4] = b.inverse_inertia;
    Vec ia{I[0][0] * a.x + I[0][1] * a.y + I[0][2] * a.z, I[1][0] * a.x + I[1][1] * a.y + I[1][2] * a.z,
           I[2][0] * a.x + I[2][1] * a.y + I[2][2] * a.z};
    float k = b.inverse_mass + dot(a, ia);
    return k > 0 && std::isfinite(k) ? 1 / k : 0;
}

// A record's normal points from side B (+0x40) into side A (+0x38): the solver pushes A along +n and B along -n
// (Ne_Phys_BuildContactRows, research round 4). Toward the car, it is n with the car on side A and -n on side B.
inline Vec toward_side(Vec n, int car_side) { return car_side == 0 ? n : Vec{-n.x, -n.y, -n.z}; }

// The velocity of a body's material point at p: v + w x (p - centre of mass). A body that does not read moves not.
template <class Read> Vec velocity_at(uintptr_t body, Vec p, Read &&read)
{
    Vec v, w, c;
    if (!body || !read_vec(body + BODY_LINEAR, read, v) || !read_vec(body + BODY_ANGULAR, read, w) || !centre_of(body, read, c))
        return {};
    Vec r = cross(w, sub(p, c));
    return {v.x + r.x, v.y + r.y, v.z + r.z};
}

// The record at site_Car_ContactModify_Exit. rsi holds it on every path that ran the modifier, which also stores it
// in the one-slot cache. The early out (record == slot) jumps straight to the exit with rsi still the caller's world
// object and rcx the record. Nothing clears the slot and records are reused every step, so for a car-vs-world record
// the early out only means a stale slot (only car materials carry this callback, so a world contact is seen once):
// that record is taken from rcx. A car-vs-car record seen twice is refused by decode either way.
inline uintptr_t exit_record(uintptr_t rsi, uintptr_t rcx, uintptr_t slot)
{
    if (!slot)
        return 0;
    if (rsi == slot)
        return rsi;
    return rcx == slot ? rcx : 0;
}

// Reads one contact record into a world contact: one side a car body or wheel, the other anything else. A car-vs-car
// record, one the game drops (flags bit 0, not solved) or one whose fields do not read gives false.
template <class Read> bool decode(uintptr_t record, const Layout &layout, Read &&read, SwoftyWorldContact &out)
{
    uintptr_t tag_ptr[2] = {}, object[2] = {};
    uint32_t tag[2] = {};
    uint8_t flags = 0;
    if (!record || !read(record + CONTACT_FLAGS, &flags, 1) || (flags & 1))
        return false;
    if (!read(record + CONTACT_TAG_A, &tag_ptr[0], 8) || !read(record + CONTACT_TAG_B, &tag_ptr[1], 8) || !tag_ptr[0] ||
        !tag_ptr[1] || !read(tag_ptr[0], &tag[0], 4) || !read(tag_ptr[1], &tag[1], 4))
        return false;
    if (is_car(tag[0]) == is_car(tag[1]))
        return false;
    int car = is_car(tag[0]) ? 0 : 1, other = 1 - car;
    if (!read(record + CONTACT_OBJECT_A, &object[0], 8) || !read(record + CONTACT_OBJECT_B, &object[1], 8))
        return false;
    uintptr_t live = follow(object[car], layout.car, read);
    uint8_t id = 0xff;
    if (!live || !read(live + CAR_VEHICLE_ID, &id, 1))
        return false;
    Vec p, n;
    Body body;
    if (!read_vec(record + CONTACT_POINT, read, p) || !read_vec(record + CONTACT_NORMAL, read, n) ||
        !read_body(follow(object[car], layout.body, read), read, body))
        return false;
    float nl = length(n);
    if (!(nl > 1e-6f))
        return false;
    n = toward_side({n.x / nl, n.y / nl, n.z / nl}, car);
    Vec arm = sub(p, body.centre);
    Vec rel = sub(point_velocity(body, p), velocity_at(follow(object[other], layout.body, read), p, read));
    out = {};
    out.size = sizeof out;
    out.car = id;
    out.handle = reinterpret_cast<void *>(live);
    out.material = tag[other];
    out.part = tag[car];
    out.point[0] = p.x, out.point[1] = p.y, out.point[2] = p.z;
    out.normal[0] = n.x, out.normal[1] = n.y, out.normal[2] = n.z;
    out.velocity[0] = rel.x, out.velocity[1] = rel.y, out.velocity[2] = rel.z;
    out.centre[0] = body.centre.x, out.centre[1] = body.centre.y, out.centre[2] = body.centre.z;
    out.arm[0] = arm.x, out.arm[1] = arm.y, out.arm[2] = arm.z;
    std::memcpy(out.inverse_inertia, body.inverse_inertia, sizeof out.inverse_inertia);
    out.inverse_mass = body.inverse_mass;
    out.effective_mass = effective_mass(body, arm, n);
    return true;
}

// The subscribers. A slot's context is stored before its function and the function cleared first, so a physics thread
// that loads a function always sees its context.
class Sinks {
public:
    int add(SwoftyWorldContactFn fn, void *ctx, uint32_t *token)
    {
        if (!fn)
            return SWOFTY_ASSET_INVALID;
        for (uint32_t i = 0; i < MAX_SINKS; i++) {
            Slot &s = slots_[i];
            if (s.used.exchange(true, std::memory_order_acq_rel))
                continue;
            s.ctx.store(ctx, std::memory_order_relaxed);
            s.fn.store(fn, std::memory_order_release);
            uint32_t gen = ++s.gen;
            live_.fetch_add(1, std::memory_order_relaxed);
            if (token)
                *token = (gen << 8) | (i + 1);
            return SWOFTY_ASSET_OK;
        }
        return SWOFTY_REFUSED;
    }

    int remove(uint32_t token)
    {
        uint32_t i = (token & 0xff) - 1;
        if (!token || i >= MAX_SINKS || slots_[i].gen != token >> 8 || !slots_[i].used.load(std::memory_order_acquire))
            return SWOFTY_ASSET_INVALID;
        Slot &s = slots_[i];
        s.fn.store(nullptr, std::memory_order_release);
        s.ctx.store(nullptr, std::memory_order_relaxed);
        live_.fetch_sub(1, std::memory_order_relaxed);
        s.used.store(false, std::memory_order_release);
        return SWOFTY_ASSET_OK;
    }

    bool any() const { return live_.load(std::memory_order_relaxed) != 0; }

    void fire(const SwoftyWorldContact &c) const
    {
        for (const Slot &s : slots_)
            if (auto fn = s.fn.load(std::memory_order_acquire))
                fn(s.ctx.load(std::memory_order_relaxed), &c);
    }

private:
    struct Slot {
        std::atomic<SwoftyWorldContactFn> fn{nullptr};
        std::atomic<void *> ctx{nullptr};
        std::atomic<bool> used{false};
        uint32_t gen = 0;
    };
    Slot slots_[MAX_SINKS];
    std::atomic<uint32_t> live_{0};
};

struct alignas(16) Impulse {
    float j[4] = {};
    float p[4] = {};
    void *handle = nullptr;
    uint32_t car = 0;
};

// An impulse is applied only when it and its point are finite, it is at most MAX_IMPULSE N s and its point is within
// MAX_ARM m of the body's centre (checked at the drain, where the body is known).
inline bool sane(const float *j, const float *p)
{
    Vec J{j[0], j[1], j[2]}, P{p[0], p[1], p[2]};
    return finite(J) && finite(P) && length(J) <= MAX_IMPULSE;
}

// Bounded multi-producer queue (contact handlers on any physics thread, the flow thread) with one consumer at a time
// (the safe point). A full queue drops the impulse and counts it. A slot's sequence is stored less its index, so a
// zeroed queue is a ready one and the core's queue needs no constructor.
template <uint32_t N> class ImpulseQueue {
    static_assert(N && (N & (N - 1)) == 0, "a power of two");

public:
    constexpr ImpulseQueue() = default;

    bool push(const Impulse &v)
    {
        uint32_t pos = tail_.load(std::memory_order_relaxed);
        for (;;) {
            uint32_t i = pos & (N - 1);
            Slot &s = slots_[i];
            int32_t d = int32_t(s.seq.load(std::memory_order_acquire) + i - pos);
            if (d == 0) {
                if (tail_.compare_exchange_weak(pos, pos + 1, std::memory_order_relaxed)) {
                    s.value = v;
                    s.seq.store(pos + 1 - i, std::memory_order_release);
                    return true;
                }
            } else if (d < 0) {
                dropped_.fetch_add(1, std::memory_order_relaxed);
                return false;
            } else
                pos = tail_.load(std::memory_order_relaxed);
        }
    }

    template <class F> uint32_t drain(F &&apply)
    {
        if (draining_.exchange(true, std::memory_order_acquire))
            return 0;
        uint32_t n = 0;
        for (;;) {
            uint32_t i = head_ & (N - 1);
            Slot &s = slots_[i];
            if (int32_t(s.seq.load(std::memory_order_acquire) + i - (head_ + 1)) < 0)
                break;
            Impulse v = s.value;
            s.seq.store(head_ + N - i, std::memory_order_release);
            head_++;
            apply(v);
            n++;
        }
        draining_.store(false, std::memory_order_release);
        return n;
    }

    uint32_t dropped() const { return dropped_.load(std::memory_order_relaxed); }

private:
    struct Slot {
        std::atomic<uint32_t> seq{0};
        Impulse value;
    };
    Slot slots_[N];
    std::atomic<uint32_t> tail_{0};
    std::atomic<bool> draining_{false};
    uint32_t head_ = 0;
    std::atomic<uint32_t> dropped_{0};
};

// The rigid body of a car: [[CarLive +0x558] +0x340] +0x18, the chassis' body handle and the handle's body.
template <class Read> uintptr_t car_body(uintptr_t live, Read &&read)
{
    Chain c;
    c.hops[0] = CAR_CHASSIS, c.hops[1] = CHASSIS_BODY_HANDLE, c.hops[2] = HANDLE_BODY;
    c.count = 3;
    return follow(live, c, read);
}

// Applies one queued impulse when its car still holds that slot: the vehicle table's entry for the car is the handle
// the impulse was queued for, and the point is within reach of the body. Answers whether it applied.
template <class Read, class Slot, class Apply> bool apply(const Impulse &v, Read &&read, Slot &&slot, Apply &&apply_impulse)
{
    uintptr_t live = slot(v.car);
    if (!live || reinterpret_cast<void *>(live) != v.handle)
        return false;
    uintptr_t body = car_body(live, read);
    Vec c;
    if (!body || !centre_of(body, read, c) || length(sub({v.p[0], v.p[1], v.p[2]}, c)) > MAX_ARM)
        return false;
    apply_impulse(reinterpret_cast<void *>(body), v.j, v.p);
    return true;
}

// The record Car_Collision_Dispatch hands each of a car's 15 collision listeners, the damage systems among them
// (CarCollisionInfo, V210006): +0 CarLive, +8/+0x10 own/other proxy, +0x18 point*, +0x20 normal* (unit, from the
// other collider toward this car, V210080), +0x28/+0x30 own/other material, +0x38 the normal impulse, +0x3c p4,
// +0x40 the other car's id (0xff when the other side is not a car). The front wing, suspension and body damage
// systems each add damage linear in +0x38.
constexpr uintptr_t INFO_CAR = 0x0, INFO_POINT = 0x18, INFO_NORMAL = 0x20, INFO_OWN_MATERIAL = 0x28, INFO_OTHER_MATERIAL = 0x30,
                    INFO_IMPULSE = 0x38, INFO_OTHER_CAR = 0x40;
constexpr uint8_t NO_CAR = 0xff;
constexpr float MAX_DAMAGE_SCALE = 10.0f;

// A car-vs-world hit as one damage system takes it; false for a car-vs-car hit or one that does not read.
template <class Read> bool decode_hit(uintptr_t info, uint32_t system, Read &&read, SwoftyDamageHit &out)
{
    uintptr_t live = 0, point_at = 0, normal_at = 0, own = 0, other = 0;
    uint8_t other_car = 0, id = 0xff;
    float impulse = 0;
    if (!info || !read(info + INFO_OTHER_CAR, &other_car, 1) || other_car != NO_CAR ||
        !read(info + INFO_CAR, &live, sizeof live) || !live || !read(live + CAR_VEHICLE_ID, &id, 1) ||
        !read(info + INFO_POINT, &point_at, sizeof point_at) || !read(info + INFO_NORMAL, &normal_at, sizeof normal_at) ||
        !read(info + INFO_IMPULSE, &impulse, sizeof impulse) || !std::isfinite(impulse) ||
        !read(info + INFO_OWN_MATERIAL, &own, sizeof own) || !read(info + INFO_OTHER_MATERIAL, &other, sizeof other))
        return false;
    Vec p, n;
    Body body;
    if (!point_at || !normal_at || !read_vec(point_at, read, p) || !read_vec(normal_at, read, n) ||
        !read_body(car_body(live, read), read, body))
        return false;
    float nl = length(n);
    if (!(nl > 1e-6f))
        return false;
    n = {n.x / nl, n.y / nl, n.z / nl};
    Vec v = point_velocity(body, p);
    out = {};
    out.size = sizeof out;
    out.car = id;
    out.system = system;
    if (other)
        read(other, &out.material, sizeof out.material);
    if (own)
        read(own, &out.part, sizeof out.part);
    out.impulse = impulse;
    out.point[0] = p.x, out.point[1] = p.y, out.point[2] = p.z;
    out.normal[0] = n.x, out.normal[1] = n.y, out.normal[2] = n.z;
    out.velocity[0] = v.x, out.velocity[1] = v.y, out.velocity[2] = v.z;
    return true;
}

// The damage scale handlers: like Sinks, a slot's context is stored before its function.
class DamageHandlers {
public:
    int add(SwoftyDamageScaleFn fn, void *ctx, uint32_t *token)
    {
        if (!fn)
            return SWOFTY_ASSET_INVALID;
        for (uint32_t i = 0; i < MAX_SINKS; i++) {
            Slot &s = slots_[i];
            if (s.used.exchange(true, std::memory_order_acq_rel))
                continue;
            s.ctx.store(ctx, std::memory_order_relaxed);
            s.fn.store(fn, std::memory_order_release);
            uint32_t gen = ++s.gen;
            live_.fetch_add(1, std::memory_order_relaxed);
            if (token)
                *token = (gen << 8) | (i + 1);
            return SWOFTY_ASSET_OK;
        }
        return SWOFTY_REFUSED;
    }

    int remove(uint32_t token)
    {
        uint32_t i = (token & 0xff) - 1;
        if (!token || i >= MAX_SINKS || slots_[i].gen != token >> 8 || !slots_[i].used.load(std::memory_order_acquire))
            return SWOFTY_ASSET_INVALID;
        Slot &s = slots_[i];
        s.fn.store(nullptr, std::memory_order_release);
        s.ctx.store(nullptr, std::memory_order_relaxed);
        live_.fetch_sub(1, std::memory_order_relaxed);
        s.used.store(false, std::memory_order_release);
        return SWOFTY_ASSET_OK;
    }

    bool any() const { return live_.load(std::memory_order_relaxed) != 0; }

    // The handlers' scales multiplied, each and the product held to 0..MAX_DAMAGE_SCALE; one that is not finite
    // leaves the impulse as it is.
    float scale(const SwoftyDamageHit &hit) const
    {
        float k = 1;
        for (const Slot &s : slots_)
            if (auto fn = s.fn.load(std::memory_order_acquire)) {
                float r = fn(s.ctx.load(std::memory_order_relaxed), &hit);
                k *= std::isfinite(r) ? clamp(r) : 1;
            }
        return clamp(k);
    }

private:
    static float clamp(float r) { return r < 0 ? 0 : r > MAX_DAMAGE_SCALE ? MAX_DAMAGE_SCALE : r; }

    struct Slot {
        std::atomic<SwoftyDamageScaleFn> fn{nullptr};
        std::atomic<void *> ctx{nullptr};
        std::atomic<bool> used{false};
        uint32_t gen = 0;
    };
    Slot slots_[MAX_SINKS];
    std::atomic<uint32_t> live_{0};
};

// Runs one damage system's callback with the impulse scaled for it, then puts the game's value back for the
// listeners after it (the effects, force feedback and camera keep the game's impulse).
template <class Read, class Write, class Call>
void scaled_damage(const DamageHandlers &h, uintptr_t info, uint32_t system, Read &&read, Write &&write, Call &&call)
{
    SwoftyDamageHit hit;
    if (!h.any() || !decode_hit(info, system, read, hit)) {
        call();
        return;
    }
    float k = h.scale(hit);
    if (k == 1) {
        call();
        return;
    }
    write(info + INFO_IMPULSE, hit.impulse * k);
    call();
    write(info + INFO_IMPULSE, hit.impulse);
}

}
