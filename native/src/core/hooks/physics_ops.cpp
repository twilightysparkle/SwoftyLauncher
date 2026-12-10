#include "core/capacity/vehicle_table.hpp"
#include "core/hooks/hooks.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/loader/core_sets.hpp"
#include "core/runtime/runtime.hpp"
#include "core/runtime/stage.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <initializer_list>
#include <mutex>
#include <string>
#include <vector>

#include "core/hooks/car_contacts_logic.hpp"
#include "core/hooks/physics_tuning_logic.hpp"
#include "core/live/live_car_logic.hpp"

// Car contacts, impulses and per-hit damage scales (SwoftyCoreContactOps), and physics tuning (SwoftyCorePhysicsOps;
// car_contacts_logic.hpp, physics_tuning_logic.hpp). One core set, offered once the code is ready, holds only the
// mixins of the parts whose KB rows are all ready; every other part answers SWOFTY_ASSET_UNAVAILABLE and logs once
// what it needs.

namespace {

namespace mem = swofty::mem;
namespace cc = swofty_core::hooks::car_contacts;
namespace pt = swofty_core::hooks::physics_tuning;

constexpr const char *SET = "physics operations";
constexpr uint32_t MAX_CARS = 64;

// A row is ready once it has an independent agree verify row (re/PROTOCOL.md section 5); `partial` is not ready.
// Flip one here after the verify agent has recorded it.
struct Row {
    const char *name;
    bool ready;
};

constexpr Row ROWS[] = {
    {"site_Car_ContactModify_Exit", true},
    {"g_Car_Contact_LastRecord", true},
    {"CarContactRecord.flags", true},
    {"CarContactRecord.objects", true},
    {"CarContactRecord.tags", true},
    {"CarContactRecord.point", true},
    {"CarContactRecord.normal", true},
    {"CarCollisionObject.body", true},
    {"CarCollisionObject.owner", true},
    {"NePhysBody.linear_velocity", true},
    {"NePhysBody.angular_velocity", true},
    {"NePhysBody.com_ptr", true},
    {"NePhysBody.centre", true},
    {"NePhysBody.inverse_mass", true},
    {"NePhysBody.handle", true},
    {"Ne_PhysUpdateStage_FinishStepNotifyBodies", true},
    {"Ne_PhysBody_ApplyImpulse", true},
    {"Car_Collision_Dispatch", true},
    {"Car_BodyDamage_OnCollision", true},
    {"Car_FrontWing_OnCollision", true},
    {"Car_SuspensionDamage_OnCollision", true},
    {"CarCollisionInfo.normal", true},
    {"CarCollisionInfo.impulse", true},
    {"CarDamageSuspension.rear_left_damage", true},
    {"CarDamageSuspension.rear_right_damage", true},
    {"CarDamageSuspension.front_left_damage", true},
    {"CarDamageSuspension.front_right_damage", true},
    {"CarDamageSuspension.damage_multiplier", true},
    {"Ne_PhysMaterial_CombinePair", true},
    {"GameRacingVehicles.material_library", true},
    {"GameRacingVehicles.mechanics_ext", true},
    {"GameRacingVehicles.collision_vfx", false},
    {"NePhysMaterialLibrary.world", true},
    {"NePhysMaterialLibrary.ext_entries", true},
    {"NePhysMaterialArray.base", true},
    {"NePhysMaterialArray.count", true},
    {"NePhysMaterialArray.stride", true},
    {"NePhysInnerWorld.materials", true},
    {"NePhysInnerWorld.workers", true},
    {"NePhysInnerWorld.worker_count", true},
    {"NePhysSolverWorkerCtx.cache_mat", true},
    {"Car_Parse_SurfaceMaterial", true},
    {"site_Game_Breakable_RopeJointCreate_A", true},
    {"site_Game_Breakable_RopeJointCreate_B", true},
    {"site_Game_Breakable_ChainJointCreate", true},
    {"PhysJointDesc.rest_length", true},
    {"PhysJointDesc.rope", true},
    {"PhysJointDesc.linear_limit_min", true},
    {"PhysJointDesc.linear_limit_max", true},
    {"PhysJointDesc.rotation_limit_angle", true},
    {"PhysJointDesc.rotation_spring_k", true},
    {"PhysJointDesc.twist_limit_angle", true},
    {"PhysJointDesc.twist_spring_k", true},
    {"Game_Breakable_ParseActivation", true},
    {"Game_Breakable_OnContact", true},
    {"Game_Breakable_ActivateCore", true},
    {"Game_Read_PhysicsWorldConfig", true},
    {"PhysicsTemplateLibrary.templates", false},
    {"Ne_RigidBodyPT_ReadProperties", true},
    {"Game_ConstraintPT_Parse", true},
    {"Ne_PhysDeform_BuildTyreWallSoftBody", true},
    {"Game_RacingVehicles_Initialise", true},
    {"Car_CollisionVfx_OnContact", true},
    {"CarCollisionVfx.scrape_threshold", true},
    {"CarCollisionVfx.scrape_cooldown", true},
};

// The inverse inertia rows (body +0xd0..+0xf0) have no field row; Ne_PhysBody_ApplyImpulse's agree (V210004) reads
// them as the world inverse inertia it applies, which is what the contact passes on.
constexpr const char *CONTACT_ROWS[] = {
    "site_Car_ContactModify_Exit", "g_Car_Contact_LastRecord", "CarContactRecord.flags",     "CarContactRecord.objects",
    "CarContactRecord.tags",       "CarContactRecord.point",   "CarContactRecord.normal",    "CarCollisionObject.body",
    "CarCollisionObject.owner",    "NePhysBody.handle",        "NePhysBody.linear_velocity", "NePhysBody.angular_velocity",
    "NePhysBody.com_ptr",          "NePhysBody.centre",        "NePhysBody.inverse_mass",    "Ne_PhysBody_ApplyImpulse"};
constexpr const char *IMPULSE_ROWS[] = {"Ne_PhysUpdateStage_FinishStepNotifyBodies", "Ne_PhysBody_ApplyImpulse",
                                        "NePhysBody.com_ptr", "NePhysBody.centre", "NePhysBody.handle"};
constexpr const char *DAMAGE_HIT_ROWS[] = {
    "CarCollisionInfo.normal",     "CarCollisionInfo.impulse", "Car_Collision_Dispatch",  "Car_BodyDamage_OnCollision",
    "Car_FrontWing_OnCollision",   "NePhysBody.com_ptr",       "NePhysBody.centre",       "NePhysBody.linear_velocity",
    "NePhysBody.angular_velocity", "NePhysBody.inverse_mass",  "Ne_PhysBody_ApplyImpulse"};
// The suspension adds FrontDamageScale or RearDamageScale x the impulse x its multiplier x a speed ramp to one wheel's
// accumulator, so its damage scales with the impulse like the body's.
constexpr const char *SUSPENSION_DAMAGE_ROWS[] = {
    "Car_SuspensionDamage_OnCollision",      "CarDamageSuspension.rear_left_damage",   "CarDamageSuspension.rear_right_damage",
    "CarDamageSuspension.front_left_damage", "CarDamageSuspension.front_right_damage", "CarDamageSuspension.damage_multiplier"};
constexpr const char *MATERIAL_ROWS[] = {"Ne_PhysUpdateStage_FinishStepNotifyBodies",
                                         "Ne_PhysMaterial_CombinePair",
                                         "GameRacingVehicles.material_library",
                                         "NePhysMaterialLibrary.world",
                                         "NePhysMaterialArray.base",
                                         "NePhysMaterialArray.count",
                                         "NePhysMaterialArray.stride",
                                         "NePhysInnerWorld.workers",
                                         "NePhysInnerWorld.worker_count",
                                         "NePhysSolverWorkerCtx.cache_mat",
                                         "CarContactRecord.tags",
                                         "NePhysInnerWorld.materials"};
constexpr const char *DAMAGE_SCALE_ROWS[] = {"GameRacingVehicles.mechanics_ext", "NePhysMaterialLibrary.ext_entries",
                                             "Car_Parse_SurfaceMaterial", "Car_BodyDamage_OnCollision"};
constexpr const char *ROPE_ROWS[] = {"site_Game_Breakable_RopeJointCreate_A", "site_Game_Breakable_RopeJointCreate_B",
                                     "PhysJointDesc.rest_length", "PhysJointDesc.rope"};
constexpr const char *CHAIN_ROWS[] = {"site_Game_Breakable_ChainJointCreate", "PhysJointDesc.linear_limit_min",
                                      "PhysJointDesc.linear_limit_max",       "PhysJointDesc.rotation_limit_angle",
                                      "PhysJointDesc.rotation_spring_k",      "PhysJointDesc.twist_limit_angle",
                                      "PhysJointDesc.twist_spring_k"};
constexpr const char *ACTIVATION_ROWS[] = {"Game_Breakable_ParseActivation"};
constexpr const char *WOKEN_ROWS[] = {"Game_Breakable_OnContact", "Game_Breakable_ActivateCore"};
// The library's Template * vector at [module+0x38]+0x38 and the name at +8 (R1 round 2, the lookup in
// Game_PhysicsObjects_LoadResource at 0x1444559f0..0x144455a8c) have no verify row yet.
constexpr const char *TEMPLATE_ROWS[] = {"Game_Read_PhysicsWorldConfig", "PhysicsTemplateLibrary.templates",
                                         "Ne_RigidBodyPT_ReadProperties", "Game_ConstraintPT_Parse",
                                         "Ne_PhysDeform_BuildTyreWallSoftBody"};
// The manager is Initialise's own store at param_1+0xe0 (V210040), not a read of [CarLive+0xd8]+0xe0, which is the
// partial GameRacingVehicles.collision_vfx.
constexpr const char *VFX_ROWS[] = {"Game_RacingVehicles_Initialise", "Car_CollisionVfx_OnContact",
                                    "CarCollisionVfx.scrape_threshold", "CarCollisionVfx.scrape_cooldown"};

bool ready(const char *name)
{
    for (const Row &r : ROWS)
        if (!std::strcmp(r.name, name))
            return r.ready;
    return false;
}

// Whether every row of a part is ready and every binding it calls or hooks resolves; logs what is missing once.
template <size_t N> bool part(const char *what, const char *const (&rows)[N], std::initializer_list<const char *> binds = {})
{
    std::string missing;
    for (const char *r : rows)
        if (!ready(r))
            missing += missing.empty() ? r : std::string(", ") + r;
    for (const char *b : binds)
        if (!swofty::api->resolve(b))
            missing += (missing.empty() ? "" : ", ") + std::string(b) + " (does not resolve)";
    if (!missing.empty())
        swofty::log("[physics] %s off: needs %s", what, missing.c_str());
    return missing.empty();
}

auto reader()
{
    return [](uintptr_t at, void *out, size_t n) {
        if (!mem::readable(at, n))
            return false;
        std::memcpy(out, reinterpret_cast<const void *>(at), n);
        return true;
    };
}

std::atomic<bool> g_contacts{false}, g_impulses{false}, g_damage_hits{false}, g_suspension_hits{false}, g_materials{false},
    g_damage_scale{false}, g_ropes{false}, g_chain{false}, g_activation{false}, g_vfx{false}, g_woken_on{false},
    g_templates_on{false};
uintptr_t g_last_slot = 0, g_vehicle_table = 0, g_vehicle_count = 0;
std::atomic<uintptr_t> g_module{0};

constinit cc::Sinks g_sinks;
constinit cc::DamageHandlers g_damage;
constinit cc::ImpulseQueue<cc::QUEUE_SLOTS> g_queue;
constinit pt::Breakables g_breakables;

using ApplyImpulse = void(void *, const float *, const float *);
ApplyImpulse *g_apply = nullptr;

const cc::Layout &contact_layout()
{
    static const cc::Layout layout = [] {
        cc::Layout l;
        l.body.hops[0] = 0x108;
        l.body.count = 1;
        const uintptr_t car[] = {0x150, 0x18, 0x108, 0x458, 0x8};
        for (uintptr_t h : car)
            l.car.hops[l.car.count++] = h;
        return l;
    }();
    return layout;
}

void contact_exit(SwoftyContext *c)
{
    if (!g_sinks.any())
        return;
    uintptr_t last = 0;
    if (!mem::read(g_last_slot, last))
        return;
    uintptr_t record = cc::exit_record(c->rsi, c->rcx, last);
    if (!record)
        return;
    SwoftyWorldContact contact;
    if (cc::decode(record, contact_layout(), reader(), contact))
        g_sinks.fire(contact);
}

uintptr_t car_in_slot(uint32_t car)
{
    uint32_t n = 0;
    uintptr_t live = 0;
    if (!g_vehicle_table || !g_vehicle_count || !mem::read(g_vehicle_count, n) || car >= n ||
        !mem::read(g_vehicle_table + 8 * uintptr_t(car), live))
        return 0;
    return live;
}

void write_float(uintptr_t at, float v)
{
    if (at)
        *reinterpret_cast<float *>(at) = v;
}

using DamageCallback = void(void *, void *);
DamageCallback *g_body_damage = nullptr, *g_suspension_damage = nullptr;

void body_damage(void *ctx, void *info)
{
    cc::scaled_damage(g_damage, reinterpret_cast<uintptr_t>(info), SWOFTY_DAMAGE_BODY, reader(), write_float,
                      [&] { g_body_damage(ctx, info); });
}

void suspension_damage(void *ctx, void *info)
{
    cc::scaled_damage(g_damage, reinterpret_cast<uintptr_t>(info), SWOFTY_DAMAGE_SUSPENSION, reader(), write_float,
                      [&] { g_suspension_damage(ctx, info); });
}

void wing_damage(void *wing, void *info, void (*game)(void *, void *))
{
    cc::scaled_damage(g_damage, reinterpret_cast<uintptr_t>(info), SWOFTY_DAMAGE_FRONT_WING, reader(), write_float,
                      [&] { game(wing, info); });
}

std::atomic<bool> g_soft_written{false}, g_forget_pairs{false};
std::atomic<uintptr_t> g_inner_world{0};
constinit pt::PairOverrides g_pairs;

using FinishStep = void(void *);
FinishStep *g_finish_step = nullptr;

void finish_step(void *stage)
{
    g_finish_step(stage);
    if (g_impulses.load(std::memory_order_relaxed))
        g_queue.drain([](const cc::Impulse &v) { cc::apply(v, reader(), car_in_slot, g_apply); });
    if (g_pairs.publish())
        g_forget_pairs.store(true, std::memory_order_relaxed);
    if (g_forget_pairs.exchange(false, std::memory_order_acq_rel))
        pt::forget_pairs(g_inner_world.load(std::memory_order_relaxed), reader(), [](uintptr_t at) {
            if (!mem::readable(at, sizeof(uintptr_t)))
                return false;
            *reinterpret_cast<uintptr_t *>(at) = 0;
            return true;
        });
}

using CombinePair = const void *(const void *, const void *, void *);
CombinePair *g_combine = nullptr;

const void *combine_pair(const void *a, const void *b, void *cache)
{
    const void *pair = g_combine(a, b, cache);
    if (!a || !b || !pair || pair == a || pair == b)
        return pair;
    auto fields = [](const void *rec) { return reinterpret_cast<uintptr_t>(rec) + pt::MATERIAL_FIELDS; };
    if (g_soft_written.load(std::memory_order_relaxed))
        pt::fix_pair_softness(reinterpret_cast<const float *>(fields(a)), reinterpret_cast<const float *>(fields(b)),
                              reinterpret_cast<float *>(fields(pair)));
    if (const pt::PairEntry *o = g_pairs.find(reinterpret_cast<uintptr_t>(a), reinterpret_cast<uintptr_t>(b)))
        pt::apply_pair(*o, reinterpret_cast<float *>(fields(pair)));
    return pair;
}

thread_local pt::RopeMemo t_rope;
constinit pt::JointTally g_rope_tally, g_chain_tally;

void rope_joint(SwoftyContext *c)
{
    if (c->rdx)
        g_rope_tally.add(pt::apply_rope(g_breakables, c->rdx, t_rope));
}

void chain_joint(SwoftyContext *c)
{
    if (c->rdx)
        g_chain_tally.add(pt::apply_chain(g_breakables, c->rdx));
}

using ParseActivation = int(void *, void *);
ParseActivation *g_parse_activation = nullptr;
thread_local char t_name[128];

// The session's parsed barrier components. Parsing runs as a track loads and sets come from addon threads, never a
// physics thread, so a lock is fine here.
std::mutex g_parsed_lock;
constinit pt::ParsedProps g_parsed;

// The prop's name, copied while it reads.
const char *prop_name(uintptr_t at)
{
    if (!at)
        return nullptr;
    size_t n = 0;
    for (; n + 1 < sizeof t_name && mem::readable(at + n, 1); n++)
        if (!(t_name[n] = *reinterpret_cast<const char *>(at + n)))
            return t_name;
    t_name[n] = 0;
    return t_name;
}

int parse_activation(void *comp, void *props)
{
    int r = g_parse_activation(comp, props);
    if (g_activation.load(std::memory_order_relaxed)) {
        std::lock_guard<std::mutex> g(g_parsed_lock);
        pt::parsed_activation(g_breakables, g_parsed, r, reinterpret_cast<uintptr_t>(comp), reader(), prop_name);
    }
    return r;
}

using OnContact = uintptr_t(void *, void *, void *, void *);
using ActivateCore = uintptr_t(void *, uintptr_t, uintptr_t);
OnContact *g_on_contact = nullptr;
ActivateCore *g_activate_core = nullptr;
thread_local uintptr_t t_report;
constinit pt::Touches g_touches;
constinit pt::WokenLog g_woken;
std::mutex g_woken_lock;

// Physics threads: the contact on a barrier component, inside which ActivateCore runs when the contact wakes it.
uintptr_t on_contact(void *report, void *a, void *b, void *comp)
{
    if (report && comp)
        g_touches.add(*reinterpret_cast<const float *>(reinterpret_cast<uintptr_t>(report) + pt::REPORT_IMPULSE),
                      *reinterpret_cast<const float *>(reinterpret_cast<uintptr_t>(comp) + pt::BREAKABLE_ACTIVATION));
    t_report = reinterpret_cast<uintptr_t>(report);
    uintptr_t r = g_on_contact(report, a, b, comp);
    t_report = 0;
    return r;
}

uintptr_t activate_core(void *comp, uintptr_t mode, uintptr_t arg)
{
    auto at = reinterpret_cast<uintptr_t>(comp);
    bool was = *reinterpret_cast<const uint8_t *>(at + pt::BREAKABLE_ACTIVE);
    uintptr_t r = g_activate_core(comp, mode, arg);
    if (!was)
        g_woken.add(pt::woken(at, mode, *reinterpret_cast<const uint8_t *>(at + pt::BREAKABLE_ACTIVE) != 0, t_report));
    return r;
}

const char *const KIND[pt::PROP_KINDS] = {"TecPro", "tyre wall", "other"};
constexpr uint32_t LOGGED_PIECES = 40;

std::string impulses(const pt::Tally &t)
{
    char b[48];
    if (!t.count)
        return "-";
    if (t.lo == t.hi)
        snprintf(b, sizeof b, "%g", t.lo);
    else
        snprintf(b, sizeof b, "%g to %g", t.lo, t.hi);
    return b;
}

struct Code {
    char s[5] = {};
};

Code code_text(uint32_t c)
{
    Code t;
    if (!c) {
        t.s[0] = '-';
        return t;
    }
    std::memcpy(t.s, &c, 4);
    for (int i = 0; i < 4; i++)
        if (t.s[i] < 0x20 || t.s[i] > 0x7e)
            t.s[i] = '?';
    return t;
}

const char *name_at(uintptr_t comp)
{
    uintptr_t name = 0;
    const char *s = pt::read_ptr(comp + pt::BREAKABLE_NAME, reader(), name) ? prop_name(name) : nullptr;
    return s ? s : "?";
}

// Under g_parsed_lock, once the session's track is built: what Game_Breakable_ParseActivation saw, the first TecPro
// and tyre wall pieces with their positions, and one line per other name.
void log_parsed()
{
    auto read = reader();
    const pt::Tally tecpro = g_parsed.in_force(SWOFTY_PROP_TECPRO, read), tyres = g_parsed.in_force(SWOFTY_PROP_TYRE_WALL, read);
    swofty::log("[physics] breakable props parsed for this session: %u TecPro (activation impulse now %s), %u tyre wall (%s), "
                "%u other (%s); %u parses refused, %u past the %u kept",
                g_parsed.seen(SWOFTY_PROP_TECPRO).count, impulses(tecpro).c_str(), g_parsed.seen(SWOFTY_PROP_TYRE_WALL).count,
                impulses(tyres).c_str(), g_parsed.seen(pt::PROP_OTHER).count, impulses(g_parsed.seen(pt::PROP_OTHER)).c_str(),
                g_parsed.refusals(), g_parsed.dropped(), pt::MAX_PARSED_PROPS);
    uint32_t nth = 0;
    g_parsed.pieces(LOGGED_PIECES, read, [&](const pt::ParsedProp &p, bool placed, const float *pos, float impulse) {
        const char *name = prop_name(p.name);
        if (placed)
            swofty::log("[physics] breakable %u: %s \"%s\" at (%.1f, %.1f, %.1f), activation impulse %g", ++nth, KIND[p.prop],
                        name ? name : "?", pos[0], pos[1], pos[2], impulse);
        else
            swofty::log("[physics] breakable %u: %s \"%s\", position unreadable, activation impulse %g", ++nth, KIND[p.prop],
                        name ? name : "?", impulse);
    });
    for (uint32_t i = 0; i < g_parsed.others(); i++) {
        const pt::OtherName &o = g_parsed.other(i);
        float pos[3] = {}, impulse = 0;
        if (!pt::ParsedProps::holds(o.comp, o.name, read) || !read(o.comp + pt::BREAKABLE_ACTIVATION, &impulse, sizeof impulse))
            continue;
        bool placed = pt::position_of(o.comp, read, pos);
        const char *name = prop_name(o.name);
        swofty::log("[physics] breakable other \"%s\": %u parsed, the first %s (%.1f, %.1f, %.1f), activation impulse %g",
                    name ? name : "?", o.count, placed ? "at" : "unreadable", pos[0], pos[1], pos[2], impulse);
    }
}

// Under g_woken_lock, on a frame or flow thread.
void log_woken()
{
    g_woken.drain([](const pt::Woken &w, uint32_t nth) {
        float pos[3] = {}, needed = 0;
        auto read = reader();
        bool placed = pt::position_of(w.comp, read, pos);
        read(w.comp + pt::BREAKABLE_ACTIVATION, &needed, sizeof needed);
        char how[96];
        if (std::isnan(w.impulse))
            snprintf(how, sizeof how, "not from a contact");
        else
            snprintf(how, sizeof how, "contact impulse %g on %s/%s%s", w.impulse, code_text(w.material_a).s,
                     code_text(w.material_b).s, w.forced ? " without the impulse test (group 0x17)" : "");
        swofty::log("[physics] breakable woken %u: \"%s\" at %s(%.1f, %.1f, %.1f), needs %g, %s%s", nth, name_at(w.comp),
                    placed ? "" : "unreadable ", pos[0], pos[1], pos[2], needed, how, w.took ? "" : ", no loose copy bound");
    });
}

// At the session's end: contacts, woken components and the joints made and rewritten since it began.
void log_session_end()
{
    std::string line;
    char b[192];
    if (g_woken_on.load(std::memory_order_relaxed)) {
        uint32_t woken;
        {
            std::lock_guard<std::mutex> g(g_woken_lock);
            log_woken();
            woken = g_woken.reset();
        }
        pt::Touches::Taken t = g_touches.take();
        snprintf(b, sizeof b, "%u contacts on barrier props (hardest impulse %g, its prop needs %g), %u woken (%u logged)",
                 t.count, t.hardest, t.needed, woken, std::min(woken, pt::WOKEN_LOGGED));
        line += b;
    }
    auto joints = [&](const std::atomic<bool> &on, pt::JointTally &tally, const char *what) {
        if (!on.load(std::memory_order_relaxed))
            return;
        auto [made, rewrote] = tally.take();
        snprintf(b, sizeof b, "%s%u %s joints made, %u rewritten", line.empty() ? "" : "; ", made, what, rewrote);
        line += b;
    };
    joints(g_ropes, g_rope_tally, "rope");
    joints(g_chain, g_chain_tally, "chain");
    if (!line.empty())
        swofty::log("[physics] breakables this session: %s", line.c_str());
}

using ReadWorldConfig = uintptr_t(void *);
ReadWorldConfig *g_read_world_config = nullptr;
std::atomic<uintptr_t> g_physics_module{0};

// Addon threads and the flow hook; the track builder reads the templates, never a physics thread.
std::mutex g_template_lock;
constinit pt::TemplateSets g_templates;

uintptr_t read_world_config(void *module)
{
    uintptr_t r = g_read_world_config(module);
    g_physics_module.store(reinterpret_cast<uintptr_t>(module), std::memory_order_release);
    return r;
}

auto writer()
{
    return [](uintptr_t at, float v) {
        if (mem::readable(at, sizeof v))
            *reinterpret_cast<float *>(at) = v;
    };
}

constexpr auto quiet = [](const pt::TemplateSets::Entry &, int) {};

int template_get(uint32_t kind, const char *name, uint32_t field, float *value)
{
    if (!g_templates_on.load(std::memory_order_relaxed))
        return SWOFTY_ASSET_UNAVAILABLE;
    const pt::TemplateField *f = pt::template_field(kind, field);
    if (!f || !value || !pt::template_name_ok(name))
        return SWOFTY_ASSET_INVALID;
    std::lock_guard<std::mutex> g(g_template_lock);
    if (g_templates.get(kind, name, field, *value))
        return SWOFTY_ASSET_OK;
    uintptr_t at = 0;
    int r = pt::find_template(g_physics_module.load(std::memory_order_acquire), kind, name, reader(), at);
    if (r != SWOFTY_ASSET_OK)
        return r;
    return mem::read(at + f->at, *value) ? SWOFTY_ASSET_OK : SWOFTY_ASSET_LATE;
}

int template_set(uint32_t kind, const char *name, uint32_t field, float value)
{
    if (!g_templates_on.load(std::memory_order_relaxed))
        return SWOFTY_ASSET_UNAVAILABLE;
    if (!pt::template_name_ok(name) || !pt::template_value_ok(kind, field, value))
        return SWOFTY_ASSET_INVALID;
    std::lock_guard<std::mutex> g(g_template_lock);
    uintptr_t module = g_physics_module.load(std::memory_order_acquire), at = 0;
    int found = pt::find_template(module, kind, name, reader(), at);
    if (found == SWOFTY_ASSET_INVALID)
        return found;
    if (int r = g_templates.set(kind, name, field, value); r != SWOFTY_ASSET_OK)
        return r;
    if (found == SWOFTY_ASSET_OK)
        g_templates.apply(module, reader(), writer(), quiet);
    return found;
}

int template_reset(uint32_t kind, const char *name, uint32_t field)
{
    if (!g_templates_on.load(std::memory_order_relaxed))
        return SWOFTY_ASSET_UNAVAILABLE;
    std::lock_guard<std::mutex> g(g_template_lock);
    return g_templates.reset(g_physics_module.load(std::memory_order_acquire), kind, name, field, reader(), writer());
}

int template_reset_all()
{
    if (!g_templates_on.load(std::memory_order_relaxed))
        return SWOFTY_ASSET_UNAVAILABLE;
    std::lock_guard<std::mutex> g(g_template_lock);
    g_templates.reset_all(g_physics_module.load(std::memory_order_acquire), reader(), writer());
    return SWOFTY_ASSET_OK;
}

// As a session load starts, before its track's props are built: every set template field again, with one line on
// what the props of this load get.
void apply_templates()
{
    if (!g_templates_on.load(std::memory_order_relaxed))
        return;
    std::lock_guard<std::mutex> g(g_template_lock);
    if (!g_templates.count())
        return;
    std::string missing;
    g_templates.apply(g_physics_module.load(std::memory_order_acquire), reader(), writer(),
                      [&](const pt::TemplateSets::Entry &e, int why) {
                          missing += std::string(missing.empty() ? "" : ", ") + e.name +
                                     (why == SWOFTY_ASSET_LATE ? " (templates not parsed yet)" : " (no such template)");
                      });
    std::string line;
    char b[128];
    for (uint32_t i = 0; i < g_templates.count(); i++) {
        const pt::TemplateSets::Entry &e = g_templates.entry(i);
        for (uint32_t f = 0; f < pt::TEMPLATE_FIELD_COUNT[e.kind]; f++)
            if (e.mask & e.saved & 1u << f) {
                snprintf(b, sizeof b, "%s%s %s %g (stock %g)", line.empty() ? "" : ", ", e.name,
                         pt::template_field(e.kind, f)->name, e.value[f], e.stock[f]);
                line += b;
            }
    }
    swofty::log("[physics] templates for this session load: %s%s%s", line.empty() ? "none written" : line.c_str(),
                missing.empty() ? "" : "; not written: ", missing.c_str());
}

using Initialise = uintptr_t(void *);
Initialise *g_initialise = nullptr;

// What addons set, NaN for stock: Initialise builds a new manager with the stock values, so the set ones go back in.
std::atomic<float> g_vfx_set[SWOFTY_COLLISION_VFX_FIELD_COUNT] = {NAN, NAN};

uintptr_t initialise(void *module)
{
    uintptr_t r = g_initialise(module);
    uintptr_t at = reinterpret_cast<uintptr_t>(module);
    g_module.store(at, std::memory_order_release);
    if (uintptr_t mgr = pt::vfx_manager(at, reader()))
        for (uint32_t f = 0; f < SWOFTY_COLLISION_VFX_FIELD_COUNT; f++) {
            float v = g_vfx_set[f].load(std::memory_order_relaxed);
            if (!std::isnan(v) && mem::readable(mgr + pt::VFX_FIELDS[f], sizeof v))
                *reinterpret_cast<float *>(mgr + pt::VFX_FIELDS[f]) = v;
        }
    return r;
}

pt::Stock g_stock;
std::atomic<int> g_material_writer{0};

// The racing vehicles module: the one Initialise built, else any car's [CarLive +0xd8].
uintptr_t racing_module()
{
    if (uintptr_t m = g_module.load(std::memory_order_acquire))
        return m;
    uint32_t n = 0;
    if (!g_vehicle_count || !mem::read(g_vehicle_count, n))
        return 0;
    for (uint32_t i = 0; i < n && i < MAX_CARS; i++) {
        uintptr_t live = car_in_slot(i), module = 0;
        if (live && pt::read_ptr(live + pt::CAR_MODULE, reader(), module))
            return module;
    }
    return 0;
}

int material_record(uint32_t code, uint32_t field, pt::Library &lib, uintptr_t &rec)
{
    if (!g_materials.load(std::memory_order_relaxed) ||
        (field == SWOFTY_MATERIAL_DAMAGE_SCALE && !g_damage_scale.load(std::memory_order_relaxed)))
        return SWOFTY_ASSET_UNAVAILABLE;
    uintptr_t module = racing_module();
    if (!module || !pt::library_of(module, reader(), lib))
        return SWOFTY_ASSET_LATE;
    if (field < pt::MATERIAL_FIELD_COUNT && !pt::material_field_at(lib, lib.records, field))
        return SWOFTY_ASSET_LATE;
    g_inner_world.store(pt::inner_world(module, reader()), std::memory_order_relaxed);
    rec = pt::find(lib, code, reader());
    return rec ? SWOFTY_ASSET_OK : SWOFTY_ASSET_INVALID;
}

// One writer at a time keeps the stock copy whole; a contended call answers late rather than wait.
struct Writer {
    bool held = false;
    Writer()
    {
        int free = 0;
        held = g_material_writer.compare_exchange_strong(free, 1, std::memory_order_acquire);
    }
    ~Writer()
    {
        if (held)
            g_material_writer.store(0, std::memory_order_release);
    }
};

int material_get(uint32_t code, uint32_t field, float *value)
{
    if (field >= pt::MATERIAL_FIELD_COUNT || !value)
        return SWOFTY_ASSET_INVALID;
    pt::Library lib;
    uintptr_t rec = 0;
    if (int r = material_record(code, field, lib, rec))
        return r;
    pt::Material m;
    if (!pt::read_material(lib, rec, reader(), m))
        return SWOFTY_ASSET_INVALID;
    *value = m.f[field];
    return SWOFTY_ASSET_OK;
}

int material_set(uint32_t code, uint32_t field, float value)
{
    if (field >= pt::MATERIAL_FIELD_COUNT)
        return SWOFTY_ASSET_INVALID;
    pt::Library lib;
    uintptr_t rec = 0;
    if (int r = material_record(code, field, lib, rec))
        return r;
    Writer w;
    if (!w.held)
        return SWOFTY_ASSET_LATE;
    pt::Material now, next;
    if (!pt::read_material(lib, rec, reader(), now))
        return SWOFTY_ASSET_INVALID;
    if (int r = pt::check_write(now, field, value, next))
        return r;
    if (!g_stock.keep(now))
        return SWOFTY_REFUSED;
    if (pt::soft(next))
        g_soft_written.store(true, std::memory_order_relaxed);
    write_float(pt::material_field_at(lib, rec, field), value);
    g_forget_pairs.store(true, std::memory_order_release);
    return SWOFTY_ASSET_OK;
}

int material_reset(uint32_t code)
{
    pt::Library lib;
    uintptr_t rec = 0;
    if (int r = material_record(code, 0, lib, rec))
        return r;
    Writer w;
    if (!w.held)
        return SWOFTY_ASSET_LATE;
    if (const pt::Material *stock = g_stock.get(code)) {
        for (uint32_t f = 0; f < pt::MATERIAL_FIELD_COUNT; f++)
            if (std::isfinite(stock->f[f]))
                write_float(pt::material_field_at(lib, rec, f), stock->f[f]);
        g_forget_pairs.store(true, std::memory_order_release);
    }
    return SWOFTY_ASSET_OK;
}

int pair_set(uint32_t code_a, uint32_t code_b, const SwoftyMaterialPair *p)
{
    if (!g_materials.load(std::memory_order_relaxed))
        return SWOFTY_ASSET_UNAVAILABLE;
    if (!p || p->size < sizeof(SwoftyMaterialPair) || !pt::pair_valid(*p) || code_a == code_b)
        return SWOFTY_ASSET_INVALID;
    pt::Library lib;
    uintptr_t rec_a = 0, rec_b = 0;
    if (int r = material_record(code_a, 0, lib, rec_a))
        return r;
    if (int r = material_record(code_b, 0, lib, rec_b))
        return r;
    if (p->mask & pt::PAIR_SOFTNESS)
        g_soft_written.store(true, std::memory_order_relaxed);
    return g_pairs.set(rec_a, code_a, rec_b, code_b, *p);
}

int pair_reset(uint32_t code_a, uint32_t code_b)
{
    if (!g_materials.load(std::memory_order_relaxed))
        return SWOFTY_ASSET_UNAVAILABLE;
    return g_pairs.reset(code_a, code_b);
}

void forget_pair_overrides()
{
    if (g_pairs.clear())
        g_forget_pairs.store(true, std::memory_order_release);
}

int pair_reset_all()
{
    if (!g_materials.load(std::memory_order_relaxed))
        return SWOFTY_ASSET_UNAVAILABLE;
    forget_pair_overrides();
    return SWOFTY_ASSET_OK;
}

bool breakable_part_on(uint32_t field)
{
    if (field == SWOFTY_BREAKABLE_ACTIVATION_IMPULSE)
        return g_activation.load(std::memory_order_relaxed);
    if (field == SWOFTY_BREAKABLE_ROPE_LENGTH)
        return g_ropes.load(std::memory_order_relaxed);
    return g_chain.load(std::memory_order_relaxed);
}

int breakable_get(uint32_t prop, uint32_t field, float *value)
{
    if (prop >= SWOFTY_PROP_COUNT || field >= SWOFTY_BREAKABLE_FIELD_COUNT || !value)
        return SWOFTY_ASSET_INVALID;
    if (!breakable_part_on(field))
        return SWOFTY_ASSET_UNAVAILABLE;
    *value = g_breakables.get(prop, field);
    return SWOFTY_ASSET_OK;
}

int breakable_set(uint32_t prop, uint32_t field, float value)
{
    if (field < SWOFTY_BREAKABLE_FIELD_COUNT && !breakable_part_on(field))
        return SWOFTY_ASSET_UNAVAILABLE;
    int r = g_breakables.set(prop, field, value);
    if (r == SWOFTY_ASSET_OK && field == SWOFTY_BREAKABLE_ACTIVATION_IMPULSE) {
        std::lock_guard<std::mutex> g(g_parsed_lock);
        g_parsed.rewrite(prop, value, reader());
    }
    return r;
}

uintptr_t vfx_manager()
{
    uintptr_t module = g_module.load(std::memory_order_acquire);
    return module ? pt::vfx_manager(module, reader()) : 0;
}

int collision_vfx_get(uint32_t field, float *value)
{
    if (!g_vfx.load(std::memory_order_relaxed))
        return SWOFTY_ASSET_UNAVAILABLE;
    if (field >= SWOFTY_COLLISION_VFX_FIELD_COUNT || !value)
        return SWOFTY_ASSET_INVALID;
    uintptr_t mgr = vfx_manager();
    if (!mgr)
        return SWOFTY_ASSET_LATE;
    return mem::read(mgr + pt::VFX_FIELDS[field], *value) ? SWOFTY_ASSET_OK : SWOFTY_ASSET_LATE;
}

int collision_vfx_set(uint32_t field, float value)
{
    if (!g_vfx.load(std::memory_order_relaxed))
        return SWOFTY_ASSET_UNAVAILABLE;
    if (!pt::vfx_valid(field, value))
        return SWOFTY_ASSET_INVALID;
    g_vfx_set[field].store(value, std::memory_order_relaxed);
    uintptr_t mgr = vfx_manager();
    if (!mgr || !mem::readable(mgr + pt::VFX_FIELDS[field], sizeof value))
        return SWOFTY_ASSET_LATE;
    *reinterpret_cast<float *>(mgr + pt::VFX_FIELDS[field]) = value;
    return SWOFTY_ASSET_OK;
}

int on_or_off(const std::atomic<bool> &on)
{
    return on.load(std::memory_order_relaxed) ? SWOFTY_ASSET_OK : SWOFTY_ASSET_UNAVAILABLE;
}

int physics_state(uint32_t part)
{
    switch (part) {
    case SWOFTY_PHYSICS_PART_MATERIALS:
    case SWOFTY_PHYSICS_PART_PAIRS:
    case SWOFTY_PHYSICS_PART_DAMAGE_SCALE: {
        uint32_t field = part == SWOFTY_PHYSICS_PART_DAMAGE_SCALE ? SWOFTY_MATERIAL_DAMAGE_SCALE : 0;
        if (!g_materials.load(std::memory_order_relaxed) ||
            (field == SWOFTY_MATERIAL_DAMAGE_SCALE && !g_damage_scale.load(std::memory_order_relaxed)))
            return SWOFTY_ASSET_UNAVAILABLE;
        pt::Library lib;
        uintptr_t module = racing_module();
        return module && pt::library_of(module, reader(), lib) && pt::material_field_at(lib, lib.records, field)
                   ? SWOFTY_ASSET_OK
                   : SWOFTY_ASSET_LATE;
    }
    case SWOFTY_PHYSICS_PART_ROPES:
        return on_or_off(g_ropes);
    case SWOFTY_PHYSICS_PART_CHAINS:
        return on_or_off(g_chain);
    case SWOFTY_PHYSICS_PART_ACTIVATION:
        return on_or_off(g_activation);
    case SWOFTY_PHYSICS_PART_COLLISION_VFX:
        if (!g_vfx.load(std::memory_order_relaxed))
            return SWOFTY_ASSET_UNAVAILABLE;
        return vfx_manager() ? SWOFTY_ASSET_OK : SWOFTY_ASSET_LATE;
    case SWOFTY_PHYSICS_PART_TEMPLATES: {
        if (!g_templates_on.load(std::memory_order_relaxed))
            return SWOFTY_ASSET_UNAVAILABLE;
        uintptr_t at = 0;
        return pt::find_template(g_physics_module.load(std::memory_order_acquire), 0, "", reader(), at) == SWOFTY_ASSET_LATE
                   ? SWOFTY_ASSET_LATE
                   : SWOFTY_ASSET_OK;
    }
    }
    return SWOFTY_ASSET_INVALID;
}

int contact_state(uint32_t part)
{
    switch (part) {
    case SWOFTY_CONTACT_PART_CONTACTS:
        return on_or_off(g_contacts);
    case SWOFTY_CONTACT_PART_IMPULSES:
        return on_or_off(g_impulses);
    case SWOFTY_CONTACT_PART_DAMAGE:
        return on_or_off(g_damage_hits);
    case SWOFTY_CONTACT_PART_SUSPENSION_DAMAGE:
        return on_or_off(g_suspension_hits);
    }
    return SWOFTY_ASSET_INVALID;
}

int contacts_available()
{
    return g_contacts.load(std::memory_order_relaxed) || g_impulses.load(std::memory_order_relaxed) ||
           g_damage_hits.load(std::memory_order_relaxed);
}

int subscribe(const char *owner, SwoftyWorldContactFn fn, void *ctx, uint32_t *token)
{
    if (!g_contacts.load(std::memory_order_relaxed))
        return SWOFTY_ASSET_UNAVAILABLE;
    int r = g_sinks.add(fn, ctx, token);
    swofty::log("[physics] %s %s world contacts", owner ? owner : "?",
                r == SWOFTY_ASSET_OK ? "subscribed to" : "was refused (8 subscribers already) for");
    return r;
}

int unsubscribe(uint32_t token) { return g_sinks.remove(token); }

int add_impulse(uint32_t car, const void *handle, const float *impulse, const float *point)
{
    if (!g_impulses.load(std::memory_order_relaxed))
        return SWOFTY_ASSET_UNAVAILABLE;
    if (!impulse || !point || !cc::sane(impulse, point))
        return SWOFTY_ASSET_INVALID;
    cc::Impulse v;
    std::memcpy(v.j, impulse, 3 * sizeof(float));
    std::memcpy(v.p, point, 3 * sizeof(float));
    v.car = car;
    v.handle = const_cast<void *>(handle);
    return g_queue.push(v) ? int(SWOFTY_ASSET_OK) : int(SWOFTY_REFUSED);
}

int on_damage(const char *owner, SwoftyDamageScaleFn fn, void *ctx, uint32_t *token)
{
    if (!g_damage_hits.load(std::memory_order_relaxed))
        return SWOFTY_ASSET_UNAVAILABLE;
    int r = g_damage.add(fn, ctx, token);
    swofty::log("[physics] %s %s damage hits", owner ? owner : "?",
                r == SWOFTY_ASSET_OK ? "scales" : "was refused (8 handlers already) for");
    return r;
}

int off_damage(uint32_t token) { return g_damage.remove(token); }

int physics_available()
{
    return g_materials.load(std::memory_order_relaxed) || g_ropes.load(std::memory_order_relaxed) ||
           g_chain.load(std::memory_order_relaxed) || g_activation.load(std::memory_order_relaxed) ||
           g_vfx.load(std::memory_order_relaxed) || g_templates_on.load(std::memory_order_relaxed);
}

const SwoftyContactOps g_contact_ops{
    SWOFTY_CONTACT_OPS_VERSION, contacts_available, subscribe, unsubscribe, add_impulse, contact_state, on_damage, off_damage};
const SwoftyPhysicsOps g_physics_ops{SWOFTY_PHYSICS_OPS_VERSION,
                                     physics_available,
                                     material_get,
                                     material_set,
                                     material_reset,
                                     breakable_get,
                                     breakable_set,
                                     collision_vfx_get,
                                     collision_vfx_set,
                                     physics_state,
                                     pair_set,
                                     pair_reset,
                                     pair_reset_all,
                                     template_get,
                                     template_set,
                                     template_reset,
                                     template_reset_all};

bool g_offered = false;
std::vector<std::atomic<bool> *> g_pending;

}

namespace runtime {

static std::vector<CoreMixins> physics_mixins()
{
    std::vector<CoreMixins> out;
    if (g_offered || !code_ready())
        return out;
    g_offered = true;
    bool cars = build_proof::proven_on(live_car::CAR_TABLE, running_build());
    if (cars) {
        swofty_core::capacity::VehicleTable t = swofty_core::capacity::live_vehicle_table();
        g_vehicle_table = t.table;
        g_vehicle_count = t.count;
    } else
        swofty::log("[physics] contacts, impulses, damage hits and materials off: the vehicle table is not proven on this build");
    std::vector<SwoftyMixin> mixins;
    if (cars && part("world contacts", CONTACT_ROWS, {"site_Car_ContactModify_Exit", "g_Car_Contact_LastRecord"})) {
        g_last_slot = swofty::api->resolve("g_Car_Contact_LastRecord");
        mixins.push_back({"site_Car_ContactModify_Exit", SWOFTY_MIXIN_SITE, 100, (void *)&contact_exit, nullptr});
        g_pending.push_back(&g_contacts);
    }
    bool impulses =
        cars && part("car impulses", IMPULSE_ROWS, {"Ne_PhysUpdateStage_FinishStepNotifyBodies", "Ne_PhysBody_ApplyImpulse"});
    bool materials = cars && part("physics materials", MATERIAL_ROWS,
                                  {"Ne_PhysUpdateStage_FinishStepNotifyBodies", "Ne_PhysMaterial_CombinePair"});
    if (impulses) {
        g_apply = reinterpret_cast<ApplyImpulse *>(swofty::api->resolve("Ne_PhysBody_ApplyImpulse"));
        g_pending.push_back(&g_impulses);
    }
    if (materials) {
        mixins.push_back({"Ne_PhysMaterial_CombinePair", SWOFTY_MIXIN_WRAP, 100, (void *)&combine_pair, (void **)&g_combine});
        g_pending.push_back(&g_materials);
        if (part("material damage scale", DAMAGE_SCALE_ROWS))
            g_pending.push_back(&g_damage_scale);
    }
    if (impulses || materials)
        mixins.push_back(
            {"Ne_PhysUpdateStage_FinishStepNotifyBodies", SWOFTY_MIXIN_WRAP, 90, (void *)&finish_step, (void **)&g_finish_step});
    if (cars && part("damage hits", DAMAGE_HIT_ROWS, {"Car_BodyDamage_OnCollision", "Car_FrontWing_OnCollision"})) {
        if (swofty_core::hooks::keep_front_wing_hits(&wing_damage)) {
            mixins.push_back(
                {"Car_BodyDamage_OnCollision", SWOFTY_MIXIN_WRAP, 100, (void *)&body_damage, (void **)&g_body_damage});
            g_pending.push_back(&g_damage_hits);
            if (part("suspension damage hits", SUSPENSION_DAMAGE_ROWS, {"Car_SuspensionDamage_OnCollision"})) {
                mixins.push_back({"Car_SuspensionDamage_OnCollision", SWOFTY_MIXIN_WRAP, 100, (void *)&suspension_damage,
                                  (void **)&g_suspension_damage});
                g_pending.push_back(&g_suspension_hits);
            }
        } else
            swofty::log("[physics] damage hits off: car.damage's front wing detour is not available");
    }
    if (part("breakable prop ropes", ROPE_ROWS,
             {"site_Game_Breakable_RopeJointCreate_A", "site_Game_Breakable_RopeJointCreate_B"})) {
        mixins.push_back({"site_Game_Breakable_RopeJointCreate_A", SWOFTY_MIXIN_SITE, 100, (void *)&rope_joint, nullptr});
        mixins.push_back({"site_Game_Breakable_RopeJointCreate_B", SWOFTY_MIXIN_SITE, 100, (void *)&rope_joint, nullptr});
        g_pending.push_back(&g_ropes);
    }
    if (part("breakable prop chains", CHAIN_ROWS, {"site_Game_Breakable_ChainJointCreate"})) {
        mixins.push_back({"site_Game_Breakable_ChainJointCreate", SWOFTY_MIXIN_SITE, 100, (void *)&chain_joint, nullptr});
        g_pending.push_back(&g_chain);
    }
    if (part("breakable prop activation impulse", ACTIVATION_ROWS, {"Game_Breakable_ParseActivation"})) {
        mixins.push_back(
            {"Game_Breakable_ParseActivation", SWOFTY_MIXIN_WRAP, 100, (void *)&parse_activation, (void **)&g_parse_activation});
        g_pending.push_back(&g_activation);
    }
    if (part("breakable activation log", WOKEN_ROWS, {"Game_Breakable_OnContact", "Game_Breakable_ActivateCore"})) {
        mixins.push_back({"Game_Breakable_OnContact", SWOFTY_MIXIN_WRAP, 100, (void *)&on_contact, (void **)&g_on_contact});
        mixins.push_back(
            {"Game_Breakable_ActivateCore", SWOFTY_MIXIN_WRAP, 100, (void *)&activate_core, (void **)&g_activate_core});
        g_pending.push_back(&g_woken_on);
    }
    if (part("physics templates", TEMPLATE_ROWS, {"Game_Read_PhysicsWorldConfig"})) {
        mixins.push_back(
            {"Game_Read_PhysicsWorldConfig", SWOFTY_MIXIN_WRAP, 100, (void *)&read_world_config, (void **)&g_read_world_config});
        g_pending.push_back(&g_templates_on);
    }
    if (part("collision effect thresholds", VFX_ROWS, {"Game_RacingVehicles_Initialise", "Car_CollisionVfx_OnContact"})) {
        mixins.push_back({"Game_RacingVehicles_Initialise", SWOFTY_MIXIN_WRAP, 100, (void *)&initialise, (void **)&g_initialise});
        g_pending.push_back(&g_vfx);
    }
    if (!mixins.empty())
        out.push_back({SET, std::move(mixins)});
    return out;
}

static void physics_commit()
{
    if (!g_offered || g_pending.empty())
        return;
    bool live = core_mixins_active(SET);
    for (std::atomic<bool> *on : g_pending)
        on->store(live, std::memory_order_relaxed);
    g_pending.clear();
    swofty::log("[physics] physics operations %s: contacts %d, impulses %d, damage hits %d, materials and pairs %d, damage scale "
                "%d, ropes %d, chains %d, activation %d, collision effects %d, suspension damage hits %d, activation log %d, "
                "templates %d",
                live ? "armed" : "did not install (see the [core] lines)", int(g_contacts.load()), int(g_impulses.load()),
                int(g_damage_hits.load()), int(g_materials.load()), int(g_damage_scale.load()), int(g_ropes.load()),
                int(g_chain.load()), int(g_activation.load()), int(g_vfx.load()), int(g_suspension_hits.load()),
                int(g_woken_on.load()), int(g_templates_on.load()));
}

static loader::FunctionSet physics_core_set{loader::CoreSetId::physics_ops, physics_mixins, physics_commit};

void physics_ops_flow(uint32_t to, const char *name)
{
    if (name && !std::strcmp(name, "StateSession")) {
        if (to == 1 && g_activation.load(std::memory_order_relaxed)) {
            std::lock_guard<std::mutex> g(g_parsed_lock);
            log_parsed();
        } else if (to == 3)
            log_session_end();
        return;
    }
    if (to != 1 || !name || (std::strcmp(name, "StateUnloadSession") && std::strcmp(name, "StateLoadSession")))
        return;
    if (!std::strcmp(name, "StateUnloadSession"))
        forget_pair_overrides();
    else
        apply_templates();
    std::lock_guard<std::mutex> g(g_parsed_lock);
    g_parsed.clear();
}

void physics_ops_tick()
{
    if (!g_woken_on.load(std::memory_order_relaxed) || !g_woken.pending())
        return;
    std::lock_guard<std::mutex> g(g_woken_lock);
    log_woken();
}

}

extern "C" __declspec(dllexport) const SwoftyContactOps *SwoftyCoreContactOps(void) { return &g_contact_ops; }
extern "C" __declspec(dllexport) const SwoftyPhysicsOps *SwoftyCorePhysicsOps(void) { return &g_physics_ops; }
