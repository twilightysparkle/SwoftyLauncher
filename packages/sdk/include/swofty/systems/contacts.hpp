// SPDX-License-Identifier: MIT
#pragma once
#include <atomic>
#include <cstdint>
#include <string>
#include <string_view>
#include <swofty_api.h>

#if defined(_WIN32)
#include <windows.h>
#endif

// Contacts: every contact between a car's body or wheel and anything that is
// not a car, read where the game's contact modifier passes it to the solver,
// impulses an addon adds to a car, applied once the running physics step ends,
// and a scale for the impulse each damage system takes from a car-vs-world hit
// (swofty_api.h, SwoftyContactOps). Handlers run on the game's physics threads:
// keep them leaf code, with no locks, allocations, logging or settings reads.
// Experimental.

namespace swofty::contacts {

enum class Result { ok, late, unavailable, invalid, refused };

// A physics material by its four-character code: material("SCON"),
// material("TYRW"), material("DRUB").
constexpr uint32_t material(const char (&code)[5]) {
  return SWOFTY_MATERIAL(code[0], code[1], code[2], code[3]);
}

using WorldContact = SwoftyWorldContact;
using DamageHit = SwoftyDamageHit;

enum class Part : uint32_t {
  contacts = SWOFTY_CONTACT_PART_CONTACTS,
  impulses = SWOFTY_CONTACT_PART_IMPULSES,
  damage = SWOFTY_CONTACT_PART_DAMAGE,
  suspension_damage = SWOFTY_CONTACT_PART_SUSPENSION_DAMAGE
};

enum class DamageSystem : uint32_t {
  front_wing = SWOFTY_DAMAGE_FRONT_WING,
  suspension = SWOFTY_DAMAGE_SUSPENSION,
  body = SWOFTY_DAMAGE_BODY
};

namespace detail {

inline Result result(int r) {
  return r == SWOFTY_ASSET_OK            ? Result::ok
         : r == SWOFTY_ASSET_LATE        ? Result::late
         : r == SWOFTY_ASSET_UNAVAILABLE ? Result::unavailable
         : r == SWOFTY_REFUSED           ? Result::refused
                                         : Result::invalid;
}

inline std::atomic<const SwoftyContactOps *> &override_table() {
  static std::atomic<const SwoftyContactOps *> t{nullptr};
  return t;
}

inline const SwoftyContactOps *table() {
  if (auto t = override_table().load())
    return t;
#if defined(_WIN32)
  static std::atomic<const SwoftyContactOps *> found{nullptr};
  if (auto t = found.load())
    return t;
  HMODULE core = GetModuleHandleW(L"swofty_core.dll");
  auto get = core ? reinterpret_cast<SwoftyCoreContactOpsFn>(
                        GetProcAddress(core, "SwoftyCoreContactOps"))
                  : nullptr;
  const SwoftyContactOps *t = get ? get() : nullptr;
  found = t;
  return t;
#else
  return nullptr;
#endif
}

inline const SwoftyContactOps *live() {
  auto t = table();
  return t && t->version >= 1 && t->available && t->available() ? t : nullptr;
}

} // namespace detail

inline void set_table(const SwoftyContactOps *t) {
  detail::override_table() = t;
}

inline bool available() { return detail::live() != nullptr; }

// Result::ok when the part works, Result::unavailable when it is off in this
// core (its rows are not verified yet, or a binding does not resolve, or there
// is no core at all).
inline Result state(Part p) {
  auto t = detail::table();
  return t && t->version >= 2 && t->state
             ? detail::result(t->state(uint32_t(p)))
             : Result::unavailable;
}

// Holds a subscription; destroying it unsubscribes.
class Subscription {
public:
  Subscription() = default;
  explicit Subscription(uint32_t token) : token_(token) {}
  Subscription(const Subscription &) = delete;
  Subscription &operator=(const Subscription &) = delete;
  Subscription(Subscription &&o) noexcept : token_(o.token_) { o.token_ = 0; }
  Subscription &operator=(Subscription &&o) noexcept {
    if (this != &o) {
      reset();
      token_ = o.token_;
      o.token_ = 0;
    }
    return *this;
  }
  ~Subscription() { reset(); }
  explicit operator bool() const { return token_ != 0; }
  void reset() {
    if (auto t = detail::table(); t && token_)
      t->unsubscribe(token_);
    token_ = 0;
  }

private:
  uint32_t token_ = 0;
};

// Holds a damage handler; destroying it removes the handler.
class DamageSubscription {
public:
  DamageSubscription() = default;
  explicit DamageSubscription(uint32_t token) : token_(token) {}
  DamageSubscription(const DamageSubscription &) = delete;
  DamageSubscription &operator=(const DamageSubscription &) = delete;
  DamageSubscription(DamageSubscription &&o) noexcept : token_(o.token_) {
    o.token_ = 0;
  }
  DamageSubscription &operator=(DamageSubscription &&o) noexcept {
    if (this != &o) {
      reset();
      token_ = o.token_;
      o.token_ = 0;
    }
    return *this;
  }
  ~DamageSubscription() { reset(); }
  explicit operator bool() const { return token_ != 0; }
  void reset() {
    if (auto t = detail::table(); t && token_ && t->version >= 2)
      t->off_damage(token_);
    token_ = 0;
  }

private:
  uint32_t token_ = 0;
};

// fn(ctx, contact) for every car-vs-world contact. An empty Subscription when
// the operations are unavailable or the eight slots are taken; result, when
// given, says which.
inline Subscription on_world_contact(std::string_view owner,
                                     SwoftyWorldContactFn fn,
                                     void *ctx = nullptr,
                                     Result *result = nullptr) {
  auto t = detail::live();
  uint32_t token = 0;
  Result r = t ? detail::result(
                     t->subscribe(std::string(owner).c_str(), fn, ctx, &token))
               : Result::unavailable;
  if (result)
    *result = r;
  return Subscription(r == Result::ok ? token : 0);
}

// Queues an impulse (N s, world space) at a world point of the car; applied
// when the running physics step ends.
inline Result add_impulse(uint32_t car, const void *handle,
                          const float (&impulse)[3], const float (&point)[3]) {
  auto t = detail::live();
  if (!t)
    return Result::unavailable;
  alignas(16) float j[4] = {impulse[0], impulse[1], impulse[2], 0};
  alignas(16) float p[4] = {point[0], point[1], point[2], 0};
  return detail::result(t->add_impulse(car, handle, j, p));
}

// fn(ctx, hit) for each car-vs-world hit as each damage system takes it; its
// return scales the impulse that system sees (1 leaves it). An empty
// DamageSubscription when the part is off or the eight slots are taken.
inline DamageSubscription on_damage(std::string_view owner,
                                    SwoftyDamageScaleFn fn, void *ctx = nullptr,
                                    Result *result = nullptr) {
  auto t = detail::live();
  uint32_t token = 0;
  Result r = t && t->version >= 2 && t->on_damage
                 ? detail::result(t->on_damage(std::string(owner).c_str(), fn,
                                               ctx, &token))
                 : Result::unavailable;
  if (result)
    *result = r;
  return DamageSubscription(r == Result::ok ? token : 0);
}

} // namespace swofty::contacts
