// Host unit test of career.looks (native/f1m/core/looks.cpp) over a fake game: a name pool, an object array, classes
// with their properties, class default objects, archetypes and instances in plain memory, and a ProcessEvent that
// answers Conv_StringToName and LoadAsset_Blocking. Covers the writes of a look set (soft paths, object pointers,
// class defaults and archetypes of a class and its subclasses, a class loaded on demand), the refusals (a path outside
// /Game/Swofty/Seasons, a live car), the failures that leave everything stock, and the restore that puts back exactly
// the stock bytes.
#include <algorithm>
#include <cstring>
#include <deque>
#include <functional>
#include <map>
#include <memory>
#include <set>
#include <string>
#include <vector>

#include <swofty/json.hpp>

#include "capabilities.hpp"
#include "looks.hpp"
#include "sites.hpp"
#include "ue.hpp"

#include "check.hpp"

using check::expect;
using check::has;
using namespace f1m;

namespace {

constexpr uintptr_t PE = 0x7000;

struct World final : Platform {
    std::deque<std::vector<uint8_t>> blobs;
    std::vector<std::pair<uintptr_t, size_t>> mem;
    std::map<std::string, uint32_t> names;
    std::vector<uintptr_t> items;
    std::vector<uint8_t> *pool = nullptr, *block = nullptr, *arr = nullptr, *chunk = nullptr, *chunks = nullptr;
    uint32_t cursor = 0;
    uintptr_t cls_class = 0, cls_function = 0, field_struct = 0, field_object = 0, field_str = 0, field_soft = 0;
    std::map<std::string, uintptr_t> assets;
    std::map<std::string, std::function<void()>> on_load;
    uintptr_t conv = 0, conv_cdo = 0, load = 0, load_cdo = 0;
    int fail_write_at = -1, writes = 0, calls = 0;
    std::vector<std::pair<uintptr_t, size_t>> written;
    bool break_load = false;

    bool call4(uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t *) override { return false; }
    bool call_float(uintptr_t, uintptr_t, float, uintptr_t *) override { return false; }
    bool call_float3(uintptr_t, uintptr_t, uintptr_t, float, uintptr_t, uintptr_t *) override { return false; }
    bool call6(uintptr_t, const std::array<uintptr_t, 6> &, uintptr_t *) override { return false; }
    uint32_t thread_id() override { return 0; }

    uintptr_t alloc(size_t n)
    {
        blobs.emplace_back(n, 0);
        auto at = reinterpret_cast<uintptr_t>(blobs.back().data());
        mem.emplace_back(at, n);
        return at;
    }
    bool mapped(uintptr_t at, size_t n) const
    {
        for (const auto &[lo, size] : mem)
            if (at >= lo && at - lo <= size && size - (at - lo) >= n)
                return true;
        return false;
    }
    bool read(uintptr_t at, void *out, size_t n) override
    {
        if (!mapped(at, n))
            return false;
        std::memcpy(out, reinterpret_cast<const void *>(at), n);
        return true;
    }
    bool write(uintptr_t at, const void *in, size_t n) override
    {
        if (!mapped(at, n) || writes++ == fail_write_at)
            return false;
        std::memcpy(reinterpret_cast<void *>(at), in, n);
        written.emplace_back(at, n);
        return true;
    }
    bool touched_instance() const
    {
        for (uintptr_t o : items) {
            uint32_t flags = 0;
            std::memcpy(&flags, reinterpret_cast<const void *>(o + ue::OBJ_FLAGS), 4);
            if (flags & (ue::RF_CLASS_DEFAULT | ue::RF_ARCHETYPE))
                continue;
            for (const auto &[at, n] : written)
                if (at < o + 0x200 && at + n > o)
                    return true;
        }
        return false;
    }
    bool call(uintptr_t fn, uintptr_t obj, uintptr_t func, uintptr_t parms, uintptr_t *ret) override;
    bool try_lock(uintptr_t) override { return true; }
    void unlock(uintptr_t) override {}
    std::string hook(Hook, uintptr_t, uintptr_t, bool) override { return {}; }

    template <class T> void set(uintptr_t at, T v) { std::memcpy(reinterpret_cast<void *>(at), &v, sizeof v); }
    template <class T> T get(uintptr_t at) const
    {
        T v;
        std::memcpy(&v, reinterpret_cast<const void *>(at), sizeof v);
        return v;
    }

    uint32_t name(const std::string &text)
    {
        auto it = names.find(text);
        if (it != names.end())
            return it->second;
        uint32_t off = cursor;
        set<uint16_t>(reinterpret_cast<uintptr_t>(block->data()) + off, static_cast<uint16_t>(text.size() << 6));
        std::memcpy(block->data() + off + 2, text.data(), text.size());
        cursor += static_cast<uint32_t>((2 + text.size() + 1) & ~size_t(1));
        return names[text] = off / 2;
    }

    World()
    {
        uintptr_t pool_at = alloc(0x100), block_at = alloc(0x20000), arr_at = alloc(0x40), chunk_at = alloc(0x18 * 4096),
                  chunks_at = alloc(8);
        (void)pool_at;
        (void)arr_at;
        pool = &blobs[0];
        block = &blobs[1];
        arr = &blobs[2];
        chunk = &blobs[3];
        chunks = &blobs[4];
        set<uintptr_t>(pool_at + ue::POOL_BLOCKS, block_at);
        set<uintptr_t>(chunks_at, chunk_at);
        set<uintptr_t>(arr_at + ue::ARRAY_OBJECTS, chunks_at);
        name("None");
        cls_class = object(0, "Class");
        set<uintptr_t>(cls_class + ue::OBJ_CLASS, cls_class);
        cls_function = object(0, "Function");
        uintptr_t fc_struct = alloc(0x20), fc_object = alloc(0x20), fc_str = alloc(0x20), fc_soft = alloc(0x20);
        set<uint32_t>(fc_struct, name("StructProperty"));
        set<uint32_t>(fc_object, name("ObjectProperty"));
        set<uint32_t>(fc_str, name("StrProperty"));
        set<uint32_t>(fc_soft, name("SoftObjectProperty"));
        field_struct = fc_struct;
        field_object = fc_object;
        field_str = fc_str;
        field_soft = fc_soft;
        conv_setup();
    }

    uintptr_t pool_addr() const { return reinterpret_cast<uintptr_t>(pool->data()); }
    uintptr_t array_addr() const { return reinterpret_cast<uintptr_t>(arr->data()); }

    uintptr_t object(uintptr_t cls, const std::string &nm, uint32_t flags = 0, uintptr_t outer = 0, uintptr_t super = 0)
    {
        uintptr_t o = alloc(0x200);
        set<uint32_t>(o + ue::OBJ_FLAGS, flags);
        set<uintptr_t>(o + ue::OBJ_CLASS, cls);
        set<uint32_t>(o + ue::OBJ_NAME, name(nm));
        set<uintptr_t>(o + ue::OBJ_OUTER, outer);
        set<uintptr_t>(o + ue::STRUCT_SUPER, super);
        auto n = static_cast<uint32_t>(items.size());
        set<int32_t>(o + ue::OBJ_INDEX, static_cast<int32_t>(n));
        set<int32_t>(reinterpret_cast<uintptr_t>(chunk->data()) + n * ue::ITEM_SIZE + ue::ITEM_SERIAL, 7);
        items.push_back(o);
        set<uintptr_t>(reinterpret_cast<uintptr_t>(chunk->data()) + n * ue::ITEM_SIZE, o);
        set<int32_t>(array_addr() + ue::ARRAY_COUNT, static_cast<int32_t>(items.size()));
        return o;
    }
    void item_cluster(uintptr_t o, int32_t v)
    {
        for (size_t i = 0; i < items.size(); i++)
            if (items[i] == o)
                set<int32_t>(reinterpret_cast<uintptr_t>(chunk->data()) + i * ue::ITEM_SIZE + ue::ITEM_CLUSTER, v);
    }
    void item_flags(uintptr_t o, uint32_t f)
    {
        for (size_t i = 0; i < items.size(); i++)
            if (items[i] == o)
                set<uint32_t>(reinterpret_cast<uintptr_t>(chunk->data()) + i * ue::ITEM_SIZE + ue::ITEM_FLAGS, f);
    }
    uintptr_t cls(const std::string &nm, uintptr_t super = 0) { return object(cls_class, nm, 0, 0, super); }
    uintptr_t prop(uintptr_t owner, const std::string &nm, uintptr_t fclass, uint32_t offset, uint32_t size, uintptr_t inner = 0)
    {
        uintptr_t f = alloc(0x80);
        set<uintptr_t>(f + ue::FIELD_CLASS, fclass);
        set<uint32_t>(f + ue::FIELD_NAME, name(nm));
        set<uint32_t>(f + ue::PROP_ELEMENT_SIZE, size);
        set<uint32_t>(f + ue::PROP_OFFSET, offset);
        set<uintptr_t>(f + ue::PROP_INNER, inner);
        set<uintptr_t>(f + ue::FIELD_NEXT, get<uintptr_t>(owner + ue::STRUCT_CHILD_PROPS));
        set<uintptr_t>(owner + ue::STRUCT_CHILD_PROPS, f);
        return f;
    }
    uintptr_t cdo(uintptr_t c, uint32_t flags = ue::RF_CLASS_DEFAULT)
    {
        return object(c, "Default__" + std::string(nm_of(c)), flags);
    }
    std::string nm_of(uintptr_t o) { return Reflection(*this, array_addr(), pool_addr()).object_name(o); }
    uintptr_t pkg_class = 0;
    uintptr_t asset(const std::string &path, const std::string &nm, uintptr_t c = 0)
    {
        if (!pkg_class)
            pkg_class = cls("Package");
        uintptr_t pkg = object(pkg_class, path.substr(0, path.find('.')));
        uintptr_t o = object(c, nm, 0, pkg);
        assets[path] = o;
        return o;
    }
    void free_object(uintptr_t o)
    {
        for (size_t i = 0; i < items.size(); i++)
            if (items[i] == o)
                set<uintptr_t>(reinterpret_cast<uintptr_t>(chunk->data()) + i * ue::ITEM_SIZE, uintptr_t(0));
    }

    struct Layout {
        uint32_t in_off = 0, rv_off = 16;
    };
    void conv_setup()
    {
        uintptr_t lib_s = cls("KismetStringLibrary"), lib_y = cls("KismetSystemLibrary");
        conv_cdo = object(lib_s, "Default__KismetStringLibrary", ue::RF_CLASS_DEFAULT);
        load_cdo = object(lib_y, "Default__KismetSystemLibrary", ue::RF_CLASS_DEFAULT);
        conv = object(cls_function, "Conv_StringToName", 0, lib_s);
        load = object(cls_function, "LoadAsset_Blocking", 0, lib_y);
        prop(conv, "InString", field_str, 0, 16);
        prop(conv, "ReturnValue", field_struct, 16, 8);
        set<uint32_t>(conv + ue::STRUCT_PROPS_SIZE, 24);
        prop(load, "Asset", field_soft, 0, 48);
        prop(load, "ReturnValue", field_object, 48, 8);
        set<uint32_t>(load + ue::STRUCT_PROPS_SIZE, 56);
    }
    std::string text_of(uint32_t index) { return Reflection(*this, array_addr(), pool_addr()).name(index); }
};

bool World::call(uintptr_t fn, uintptr_t, uintptr_t func, uintptr_t parms, uintptr_t *ret)
{
    if (fn != PE)
        return false;
    calls++;
    *ret = 0;
    if (func == conv) {
        auto data = get<uintptr_t>(parms);
        auto num = get<int32_t>(parms + 8);
        std::string s;
        for (int32_t i = 0; i + 1 < num; i++)
            s.push_back(static_cast<char>(get<char16_t>(data + i * 2)));
        set<uint32_t>(parms + 16, name(s));
        return true;
    }
    if (func == load) {
        if (break_load)
            return false;
        std::string path = text_of(get<uint32_t>(parms + 16)) + "." + text_of(get<uint32_t>(parms + 24));
        if (auto cb = on_load.find(path); cb != on_load.end()) {
            cb->second();
            on_load.erase(cb);
        }
        auto it = assets.find(path);
        set<uintptr_t>(parms + 48, it == assets.end() ? 0 : it->second);
        return true;
    }
    return false;
}

const char *CAR = "/Game/Swofty/Seasons/2021/Cars/DA_CarDataAsset.DA_CarDataAsset";
const char *MAT = "/Game/Swofty/Seasons/2021/Cars/DA_CarTeamMaterial.DA_CarTeamMaterial";
const char *WHEEL = "/Game/Swofty/Seasons/2021/Cars/DA_CarTeamMaterial_FrontRight.DA_CarTeamMaterial_FrontRight";

struct Scene {
    World w;
    uintptr_t car_actor, bp_car, ui_car, controller_bp, wheel_bp;
    uintptr_t cdo_car, cdo_bp, cdo_ui, tmpl_ctrl, cdo_ctrl, cdo_wheel, a_car, a_mat, a_wheel;
    uintptr_t cls_tm, cls_cda, stock_mat, stock_wheel, soft_struct;
    const char *STOCK_MAT = "/Game/Cars/TeamCars/DA_CarTeamMaterial.DA_CarTeamMaterial";
    const char *STOCK_WHEEL = "/Game/Cars/TeamCars/DA_CarTeamMaterial_FrontRight.DA_CarTeamMaterial_FrontRight";
    uint8_t stock_path[16], stock_ptr[8];

    Scene()
    {
        car_actor = w.cls("CarActor");
        bp_car = w.cls("BP_BaseCar2022_Actor_C", car_actor);
        ui_car = w.cls("UICar_C", car_actor);
        uintptr_t ctrl = w.cls("CarMaterialController");
        controller_bp = w.cls("BP_CarMaterialController_C", ctrl);
        wheel_bp = w.cls("BP_WheelFront_A_Right_C");
        cls_tm = w.cls("TeamMaterials");
        cls_cda = w.cls("CarDataAsset");
        soft_struct = w.object(w.cls_class, "SoftObjectPath");
        w.prop(car_actor, "CarDataAssetObject", w.field_struct, 0x100, 32, soft_struct);
        w.prop(car_actor, "CarDataAsset", w.field_object, 0x140, 8, cls_cda);
        w.prop(ctrl, "TeamMaterialData", w.field_object, 0x100, 8, cls_tm);
        w.prop(wheel_bp, "MaterialData", w.field_object, 0x100, 8, cls_tm);
        w.prop(wheel_bp, "Label", w.field_str, 0x120, 16);
        cdo_car = w.cdo(car_actor);
        cdo_bp = w.cdo(bp_car);
        cdo_ui = w.cdo(ui_car);
        cdo_ctrl = w.cdo(controller_bp);
        tmpl_ctrl = w.object(controller_bp, "BP_CarMaterialController_GEN_VARIABLE", ue::RF_ARCHETYPE);
        cdo_wheel = w.cdo(wheel_bp);
        a_car = w.asset(CAR, "DA_CarDataAsset", cls_cda);
        a_mat = w.asset(MAT, "DA_CarTeamMaterial", cls_tm);
        a_wheel = w.asset(WHEEL, "DA_CarTeamMaterial_FrontRight", cls_tm);
        stock_mat = w.asset(STOCK_MAT, "DA_CarTeamMaterial", cls_tm);
        stock_wheel = w.asset(STOCK_WHEEL, "DA_CarTeamMaterial_FrontRight", cls_tm);
        for (uintptr_t c : {cdo_car, cdo_bp, cdo_ui}) {
            w.set<uint32_t>(c + 0x100, w.name("/Game/Cars/DA_CarDataAsset"));
            w.set<uint32_t>(c + 0x108, w.name("DA_CarDataAsset"));
            w.set<uintptr_t>(c + 0x118, 0xdeadbeef);
        }
        for (uintptr_t c : {cdo_ctrl, tmpl_ctrl})
            w.set<uintptr_t>(c + 0x100, stock_mat);
        w.set<uintptr_t>(cdo_wheel + 0x100, stock_wheel);
    }
    std::string soft(uintptr_t o) { return w.text_of(w.get<uint32_t>(o + 0x100)) + "." + w.text_of(w.get<uint32_t>(o + 0x108)); }
    bool stock()
    {
        return soft(cdo_car) == "/Game/Cars/DA_CarDataAsset.DA_CarDataAsset" && soft(cdo_bp) == soft(cdo_car) &&
               soft(cdo_ui) == soft(cdo_car) && w.get<uintptr_t>(cdo_ctrl + 0x100) == stock_mat &&
               w.get<uintptr_t>(tmpl_ctrl + 0x100) == stock_mat && w.get<uintptr_t>(cdo_wheel + 0x100) == stock_wheel;
    }
    Looks make() { return Looks(w, Reflection(w, w.array_addr(), w.pool_addr()), PE); }
};

std::string set_json(const std::string &extra = {})
{
    return std::string("{\"set\":\"2021\",\"writes\":[") +
           "{\"class\":\"CarActor\",\"property\":\"CarDataAssetObject\",\"asset\":\"" + CAR + "\"}," +
           "{\"class\":\"CarMaterialController\",\"property\":\"TeamMaterialData\",\"asset\":\"" + MAT + "\"}," +
           "{\"class\":\"BP_WheelFront_A_Right_C\",\"property\":\"MaterialData\",\"asset\":\"" + WHEEL + "\"}" + extra + "]}";
}

std::string gated_json()
{
    std::string j = set_json();
    j.replace(1, 0, "\"gate\":\"cars\",");
    return j;
}

void writes_and_restore()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    Status st = l.apply(set_json(), &out);
    expect(st.ok() && l.applied(), "a look set applies: " + text(st) + " " + out);
    expect(has(out, "\"targets\":6"), "it wrote the class default of CarActor and of both subclasses, the controller's default "
                                      "and archetype, the wheel's default: " +
                                          out);
    expect(s.soft(s.cdo_car) == CAR && s.soft(s.cdo_bp) == CAR && s.soft(s.cdo_ui) == CAR,
           "the soft path on every CarActor class default is the season asset, a subclass's too");
    expect(s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.a_mat && s.w.get<uintptr_t>(s.tmpl_ctrl + 0x100) == s.a_mat,
           "an object pointer is the loaded asset, on the class default and the archetype");
    expect(s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.a_wheel, "the wheel blueprint's default is the season wheel asset");
    expect(s.w.get<uintptr_t>(s.cdo_car + 0x118) == 0xdeadbeef && s.w.get<uint32_t>(s.cdo_car + 0x110) == 0,
           "nothing else on the object changed (the sub path and its neighbours)");
    std::string status = l.status_json();
    expect(has(status, "\"applied\":true") && has(status, "\"stock\":false"), "status says applied and not stock: " + status);
    st = l.restore(&out);
    expect(st.ok() && s.stock() && !l.applied() && has(out, "\"stock\":true") && has(out, "\"was_applied\":true"),
           "restore puts every stock value back, byte for byte: " + out);
    expect(has(l.status_json(), "\"applied\":false"), "status says nothing applied after the restore");
    st = l.restore(&out);
    expect(st.ok() && has(out, "\"was_applied\":false") && s.stock(), "a second restore is a no-op");
}

void stock_object_freed()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    expect(l.apply(set_json(), &out).ok() && has(out, "DA_CarTeamMaterial") && has(out, "\"stock_log\""),
           "apply logs the stock next to the look: " + out);
    s.w.free_object(s.stock_mat);
    uintptr_t again = s.w.asset(s.STOCK_MAT, "DA_CarTeamMaterial", s.cls_tm);
    Status st = l.restore(&out);
    expect(st.ok() && s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == again && s.w.get<uintptr_t>(s.tmpl_ctrl + 0x100) == again &&
               s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) != s.stock_mat,
           "a stock object freed while the look was on is loaded again by its path and that pointer is written, not the dangling "
           "one: " +
               out);
    expect(s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel && !l.applied(),
           "a stock object still alive is written as it was");

    Scene u;
    Looks m = u.make();
    m.apply(set_json(), &out);
    u.w.free_object(u.stock_mat);
    u.w.assets.erase(u.STOCK_MAT);
    st = m.restore(&out);
    expect(st.code == Code::failed && has(st.reason, "gone and could not be loaded again") && m.applied() &&
               u.w.get<uintptr_t>(u.cdo_ctrl + 0x100) == u.a_mat && has(out, "\"stock\":false"),
           "a stock object that cannot be loaded again is never written: the season value stays and restore fails loudly: " +
               text(st));
    u.w.assets[u.STOCK_MAT] = u.w.asset(u.STOCK_MAT, "DA_CarTeamMaterial", u.cls_tm);
    st = m.restore(&out);
    expect(st.ok() && !m.applied() && u.w.get<uintptr_t>(u.cdo_ctrl + 0x100) == u.w.assets[u.STOCK_MAT],
           "and a later restore finishes it once the object loads");
}

void same_name_is_not_alive()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    l.apply(set_json(), &out);
    s.w.set<int32_t>(reinterpret_cast<uintptr_t>(s.w.chunk->data()) +
                         s.w.get<int32_t>(s.stock_wheel + ue::OBJ_INDEX) * ue::ITEM_SIZE + ue::ITEM_SERIAL,
                     99);
    uintptr_t again = s.w.asset(s.STOCK_WHEEL, "DA_CarTeamMaterial_FrontRight", s.cls_tm);
    Status st = l.restore(&out);
    expect(st.ok() && s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == again,
           "a slot whose serial changed is not the object: it is loaded again by path");
}

void type_checks()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    uintptr_t other = s.w.cls("SomethingElse");
    s.w.asset("/Game/Swofty/Seasons/2021/Cars/DA_Wrong.DA_Wrong", "DA_Wrong", other);
    Status st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"CarMaterialController\",\"property\":\"TeamMaterialData\","
                        "\"asset\":\"/Game/Swofty/Seasons/2021/Cars/DA_Wrong.DA_Wrong\"}]}",
                        &out);
    expect(st.code == Code::failed && has(st.reason, "refused") && s.stock() && !l.applied(),
           "an asset of another class than the stock value is refused: " + text(st));
    st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"CarActor\",\"property\":\"CarDataAsset\",\"asset\":\"" +
                     std::string(CAR) + "\"}]}",
                 &out);
    expect(st.ok(),
           "an empty stock pointer is checked against the property's class instead, and a car data asset passes: " + text(st));
    l.restore(&out);
    expect(s.w.get<uintptr_t>(s.cdo_car + 0x140) == 0, "and its empty stock comes back empty");
    st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"CarActor\",\"property\":\"CarDataAsset\",\"asset\":\"" +
                     std::string(MAT) + "\"}]}",
                 &out);
    expect(st.code == Code::failed && s.w.get<uintptr_t>(s.cdo_car + 0x140) == 0,
           "an empty stock pointer and an asset that is not of the property's class: refused");
    s.w.set<uintptr_t>(s.cdo_car + 0x140, 0);
    uintptr_t fake = s.w.object(s.w.cls_class, "NotAPath");
    s.w.prop(s.car_actor, "Odd", s.w.field_struct, 0x1a0, 32, fake);
    st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"CarActor\",\"property\":\"Odd\",\"asset\":\"" + std::string(CAR) +
                     "\"}]}",
                 &out);
    expect(st.code == Code::failed && has(st.reason, "StructProperty"),
           "a 32-byte struct that is not a SoftObjectPath is refused: " + text(st));
}

void soft_pointer_weak_part()
{
    Scene s;
    uintptr_t holder = s.w.cls("SoftHolder");
    s.w.prop(holder, "Ref", s.w.field_soft, 0x180, 48);
    uintptr_t cdo = s.w.cdo(holder);
    s.w.set<uint32_t>(cdo + 0x180, 5);
    s.w.set<uint32_t>(cdo + 0x184, 7);
    s.w.set<uint32_t>(cdo + 0x188, 0xabcd);
    s.w.set<uint32_t>(cdo + 0x18c, 0x1234);
    s.w.set<uint32_t>(cdo + 0x190, s.w.name("/Game/Cars/X"));
    s.w.set<uint32_t>(cdo + 0x198, s.w.name("X"));
    Looks l = s.make();
    std::string out;
    Status st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"SoftHolder\",\"property\":\"Ref\",\"asset\":\"" +
                            std::string(CAR) + "\"}]}",
                        &out);
    expect(st.ok() && s.w.get<uint32_t>(cdo + 0x180) == 0 &&
               s.w.text_of(s.w.get<uint32_t>(cdo + 0x190)) == "/Game/Swofty/Seasons/2021/Cars/DA_CarDataAsset",
           "a soft pointer (weak 8, tag 4, pad 4, then the names) gets the names at +16 and its weak pointer zeroed: " +
               text(st));
    expect(s.w.get<uint32_t>(cdo + 0x184) == 0 && s.w.get<uint32_t>(cdo + 0x188) == 0 && s.w.get<uint32_t>(cdo + 0x18c) == 0,
           "the weak pointer's serial and the Tag and padding bytes (+8 to +16) are written as 0");
    l.restore(&out);
    expect(s.w.get<uint32_t>(cdo + 0x180) == 5 && s.w.get<uint32_t>(cdo + 0x188) == 0xabcd &&
               s.w.get<uint32_t>(cdo + 0x18c) == 0x1234 && s.w.text_of(s.w.get<uint32_t>(cdo + 0x198)) == "X",
           "the weak part, the tag bytes and the names come back");
}

void late_class_default()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    l.apply(set_json(), &out);
    uintptr_t late_cls = s.w.cls("UICar_Late_C", s.car_actor);
    uintptr_t late = s.w.cdo(late_cls);
    s.w.set<uint32_t>(late + 0x100, s.w.get<uint32_t>(s.cdo_car + 0x100));
    s.w.set<uint32_t>(late + 0x108, s.w.get<uint32_t>(s.cdo_car + 0x108));
    expect(has(l.status_json(), "\"strays\":1"), "status counts a class default created while applied that copied the look");
    Status st = l.restore(&out);
    expect(st.ok() && has(out, "\"strays_fixed\":1") && s.soft(late) == "/Game/Cars/DA_CarDataAsset.DA_CarDataAsset" && s.stock(),
           "restore puts the stock path back on it too: " + out);
}

void probe_reads_only()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    int calls = s.w.calls, writes = s.w.writes;
    Status st = l.probe("{\"writes\":[{\"class\":\"CarActor\",\"property\":\"CarDataAssetObject\"},{\"class\":"
                        "\"CarMaterialController\",\"property\":\"TeamMaterialData\"}]}",
                        &out);
    expect(st.ok() && has(out, "\"cdo\":3") && has(out, "\"archetype\":0") && has(out, "\"instances\":0") &&
               has(out, "\"type\":\"StructProperty\"") && has(out, "\"offset\":256") && has(out, "\"archetype\":1") &&
               has(out, "item_bits") && has(out, "/Game/Cars/DA_CarDataAsset.DA_CarDataAsset") &&
               has(out, "TeamMaterials /Game/Cars/TeamCars/DA_CarTeamMaterial.DA_CarTeamMaterial"),
           "probe lists the class defaults, archetypes and instances with the property's type and offset: " + out);
    expect(s.w.calls == calls && s.w.writes == writes && !l.applied() && s.stock(),
           "probe calls nothing in the game and writes nothing");
    s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    st = l.probe("{\"writes\":[{\"class\":\"CarActor\",\"property\":\"CarDataAssetObject\"}]}", &out);
    expect(has(out, "\"instances\":1") && has(out, "BP_BaseCar2022_Actor_C_0"), "an instance is counted and named");
    expect(l.probe("{}", &out).code == Code::refused, "a probe with no writes is refused");
}

void exact_class()
{
    Scene s;
    uintptr_t base = s.w.cls("BP_WheelBase_C");
    s.w.set<uintptr_t>(s.wheel_bp + ue::STRUCT_SUPER, base);
    s.w.prop(base, "MaterialData", s.w.field_object, 0x100, 8);
    uintptr_t base_cdo = s.w.cdo(base);
    s.w.set<uintptr_t>(base_cdo + 0x100, s.stock_mat);
    Looks l = s.make();
    std::string out;
    Status st = l.apply(std::string("{\"set\":\"x\",\"writes\":[{\"class\":\"BP_WheelBase_C\",\"exact\":true,\"property\":"
                                    "\"MaterialData\",\"asset\":\"") +
                            MAT + "\"}]}",
                        &out);
    expect(st.ok() && has(out, "\"targets\":1") && s.w.get<uintptr_t>(base_cdo + 0x100) == s.a_mat &&
               s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel,
           "an exact write hits the parent's default only, not its subclasses': " + out);
    st = l.apply(
        std::string("{\"set\":\"x\",\"writes\":[{\"class\":\"BP_WheelBase_C\",\"property\":\"MaterialData\",\"asset\":\"") + MAT +
            "\"}]}",
        &out);
    expect(st.ok() && has(out, "\"targets\":2") && s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.a_mat,
           "without exact the subclass's default is written too");
    l.restore(&out);
    expect(s.w.get<uintptr_t>(base_cdo + 0x100) == s.stock_mat && s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel,
           "both restored");
}

void second_set_restores_first()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    l.apply(set_json(), &out);
    s.w.asset("/Game/Swofty/Seasons/2022/Cars/DA_CarTeamMaterial.DA_CarTeamMaterial", "DA_CarTeamMaterial", s.cls_tm);
    Status st = l.apply("{\"set\":\"2022\",\"writes\":[{\"class\":\"CarMaterialController\",\"property\":\"TeamMaterialData\","
                        "\"asset\":\"/Game/Swofty/Seasons/2022/Cars/DA_CarTeamMaterial.DA_CarTeamMaterial\"}]}",
                        &out);
    expect(st.ok() && s.soft(s.cdo_car) == "/Game/Cars/DA_CarDataAsset.DA_CarDataAsset" &&
               s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel,
           "a second set puts the first back before it writes, so what it does not name is stock");
    l.restore(&out);
    expect(s.stock(), "and restore after it is stock");
}

void refusals()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    auto one = [&](const std::string &asset) {
        return "{\"set\":\"x\",\"writes\":[{\"class\":\"CarActor\",\"property\":\"CarDataAssetObject\",\"asset\":\"" + asset +
               "\"}]}";
    };
    expect(l.apply(one("/Game/Cars/DA_CarDataAsset.DA_CarDataAsset"), &out).code == Code::refused && s.stock(),
           "a stock asset path is refused (only /Game/Swofty/Seasons/ paths)");
    expect(l.apply(one("/Game/Swofty/Seasons/../Cars/X.X"), &out).code == Code::refused, "a path with .. is refused");
    expect(l.apply(one("/Game/Swofty/Seasons/2021/X"), &out).code == Code::refused, "a path with no asset name is refused");
    expect(l.apply("{\"set\":\"x\",\"writes\":[]}", &out).code == Code::refused && l.apply("nope", &out).code == Code::refused,
           "an empty or malformed set is refused");
    expect(l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"Car Actor\",\"property\":\"P\",\"asset\":\"" + std::string(CAR) +
                       "\"}]}",
                   &out)
                   .code == Code::refused,
           "a class name with a space is refused");
    expect(s.stock() && !l.applied() && s.w.calls == 0, "refusals touch nothing and call nothing in the game");
}

void busy_with_a_live_car()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    Status st = l.apply(set_json(), &out);
    expect(st.ok() && l.pending() && !l.applied() && s.stock() && has(out, "\"pending\":true"),
           "a live car makes the set pending and nothing is written: " + text(st));
    s.w.item_flags(car, 1u << 23);
    st = l.apply(set_json(), &out);
    expect(st.ok() && l.pending() && s.stock(),
           "the clustered-reachable bit 23 a live car can carry does not hide it: " + text(st));
    s.w.item_flags(car, 0);
    uintptr_t comp = s.w.object(s.controller_bp, "BP_CarMaterialController_C_3");
    st = l.apply(set_json(), &out);
    expect(st.ok() && l.pending() && s.stock(), "a live material controller blocks it too");
    (void)comp;
}

struct Logged {
    std::vector<std::string> lines;
    size_t count(const std::string &what) const
    {
        size_t n = 0;
        for (const auto &l : lines)
            n += l.find(what) != std::string::npos;
        return n;
    }
};

void pending_applies_at_zero()
{
    Scene s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    uintptr_t comp = s.w.object(s.controller_bp, "BP_CarMaterialController_C_3");
    Status st = l.apply(set_json(), &out);
    expect(st.ok() && l.pending() && has(out, "\"pending\":true") && s.stock() && s.w.calls == 0,
           "set with cars alive loads nothing, writes nothing and is pending: " + out);
    expect(has(l.status_json(), "\"state\":\"pending\""), "status says pending");
    for (int64_t t = 1000; t < 4000; t += 100)
        l.tick(t);
    expect(l.pending() && s.stock() && s.w.calls == 0, "ticks with cars alive change nothing");
    expect(log.count("census") == 3, "one census line per second while pending (" + std::to_string(log.count("census")) + ")");
    s.w.free_object(car);
    l.tick(4100);
    expect(l.pending() && s.stock(), "one car left: still pending");
    s.w.free_object(comp);
    l.tick(4150);
    expect(l.pending() && s.stock(), "a tick inside the check interval does not count");
    l.tick(4300);
    expect(!l.pending() && l.applied() && !s.stock() && has(l.status_json(), "\"state\":\"applied\""),
           "the first tick with zero alive applies the set");
    expect(log.count("pending: applied") == 1, "one line says it applied");
    l.tick(9000);
    expect(log.count("pending: applied") == 1, "nothing more once applied");
    l.restore(&out);
    expect(s.stock() && has(l.status_json(), "\"state\":\"none\""), "restore puts stock back");
}

void pending_expires()
{
    Scene s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    expect(l.apply(set_json(), &out).ok() && l.pending(), "pending");
    for (int64_t t = 0; t < looks::PENDING_TIMEOUT_MS - 200; t += 100)
        l.tick(t);
    expect(l.pending(), "still pending before the timeout");
    l.tick(looks::PENDING_TIMEOUT_MS + 100);
    std::string status = l.status_json();
    expect(!l.pending() && !l.applied() && s.stock() && s.w.calls == 0, "expired: no writes, no game calls");
    expect(has(status, "\"state\":\"expired\"") && has(status, "cars never reached zero (min 2)"), "status says why: " + status);
    expect(log.count("pending: expired") == 1,
           "exactly one line says why it expired (" + std::to_string(log.count("pending: expired")) + ")");
    size_t lines = log.lines.size();
    l.tick(looks::PENDING_TIMEOUT_MS + 5000);
    expect(log.lines.size() == lines && s.stock(), "nothing more after it expired");
}

void pending_count_min_tracks()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    uintptr_t a = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    l.apply(set_json(), &out);
    s.w.free_object(a);
    l.tick(100);
    s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_2");
    s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_3");
    l.tick(300);
    l.tick(looks::PENDING_TIMEOUT_MS + 300);
    expect(has(l.status_json(), "(min 1)") && s.stock(), "the minimum alive count seen is reported: " + l.status_json());
}

void restore_clears_pending()
{
    Scene s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    l.apply(set_json(), &out);
    Status st = l.restore(&out);
    expect(st.ok() && !l.pending() && s.stock() && has(l.status_json(), "\"state\":\"cancelled\""),
           "restore (what the menu and unload call) drops the pending set");
    expect(log.count("pending: dropped") == 1, "exactly one line says why");
    s.w.free_object(car);
    l.tick(1000);
    l.tick(2000);
    expect(!l.applied() && s.stock() && s.w.calls == 0, "a dropped set never applies, even at zero cars");
    expect(log.count("pending:") == log.count("pending: set") + 1, "and logs nothing more");
}

void second_set_replaces_pending()
{
    Scene s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    l.apply(set_json(), &out);
    std::string second = set_json();
    second.replace(second.find("\"2021\""), 6, "\"2022\"");
    expect(l.apply(second, &out).ok() && l.pending() && has(l.status_json(), "\"pending_set\":\"2022\""),
           "the second set is the pending one");
    expect(log.count("pending: dropped set 2021") == 1 && has(log.lines.size() > 1 ? log.lines[1] : "", "replaced by set 2022"),
           "the first one is logged as replaced, once");
    s.w.free_object(car);
    l.tick(1000);
    std::string status = l.status_json();
    expect(l.applied() && has(status, "\"set\":\"2022\"") && log.count("pending: applied") == 1,
           "only the second applies, once: " + status);
    expect(log.count("pending: applied set 2021") == 0, "the first never applies");
}

void menu_return_drops_pending()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    l.apply(set_json(), &out);
    expect(l.pending(), "pending before the menu");
    s.w.free_object(car);
    Status st = l.restore(&out);
    l.tick(1000);
    expect(st.ok() && !l.pending() && !l.applied() && s.stock() && s.w.calls == 0,
           "the menu's restore drops the pending set and a later zero count writes nothing");
    expect(has(l.status_json(), "cancelled by restore"), "status says why");
    l.apply(set_json(), &out);
    expect(l.applied() && !l.pending(), "with no cars alive a set applies at once");
}

void destroyed_cars_do_not_count()
{
    for (int variant = 0; variant < 5; variant++) {
        Scene s;
        Looks l = s.make();
        Logged log;
        l.on_log([&](const std::string &x) { log.lines.push_back(x); });
        std::string out;
        std::vector<uintptr_t> cars;
        for (int i = 0; i < 7; i++)
            cars.push_back(s.w.object(s.bp_car, "CutsceneCar_C_" + std::to_string(i)));
        expect(l.apply(set_json(), &out).ok() && l.pending() && s.stock(), "7 cars alive: pending");
        l.tick(100);
        l.tick(300);
        expect(l.pending() && has(l.status_json(), "\"min_alive\":7"), "7 alive stays pending");
        const uint32_t item[] = {1u << 21, 1u << 28, 1u << 29, 0, 0};
        for (uintptr_t c : cars) {
            if (variant < 3)
                s.w.item_flags(c, item[variant]);
            else
                s.w.set<uint32_t>(c + 0x8, variant == 3 ? 0x8000u : 0x10000u);
        }
        l.tick(500);
        const char *what[] = {"Garbage", "Unreachable", "PendingKill", "RF_BeginDestroyed", "RF_FinishDestroyed"};
        expect(!l.pending() && l.applied() && !s.stock() && has(l.status_json(), "\"state\":\"applied\""),
               std::string("7 cars all flagged ") + what[variant] + ": count 0, the set applies");
        expect(log.count("pending: applied") == 1, "one applied line");
    }
    Scene s;
    Looks l = s.make();
    std::string out;
    std::vector<uintptr_t> cars;
    for (int i = 0; i < 3; i++)
        cars.push_back(s.w.object(s.bp_car, "Car_" + std::to_string(i)));
    s.w.item_flags(cars[0], 1u << 21);
    s.w.item_flags(cars[1], 1u << 23);
    l.apply(set_json(), &out);
    l.tick(100);
    expect(l.pending() && has(l.status_json(), "\"min_alive\":2"),
           "a garbage car is skipped, the others (also bit 23) still count");
    Scene d;
    Looks m = d.make();
    d.w.object(d.bp_car, "Car_0");
    d.w.item_flags(d.w.object(d.bp_car, "Car_1"), 1u << 21);
    m.apply(set_json(), &out);
    m.tick(100);
    expect(has(m.status_json(), "\"min_alive\":1"), "the count the guard reports and the count the tick uses agree");
}

void census_logs_pass_time()
{
    Scene s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    s.w.object(s.bp_car, "Car_0");
    l.apply(set_json(), &out);
    l.tick(100);
    l.tick(250);
    bool us = false;
    for (const auto &x : log.lines)
        us = us || (has(x, "census") && has(x, " us, check every 100 ms"));
    expect(us, "the census line logs the pass time in us and the check interval");
}

void failed_apply_at_zero_is_failed()
{
    Scene s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "Car_0");
    std::string bad = set_json();
    bad.replace(bad.find("DA_CarDataAsset"), 15, "DA_Missing");
    expect(l.apply(bad, &out).ok() && l.pending(), "a set with a missing asset still defers (nothing is loaded yet)");
    s.w.free_object(car);
    l.tick(100);
    std::string status = l.status_json();
    expect(!l.pending() && !l.applied() && s.stock() && has(status, "\"state\":\"failed\"") && !has(status, "expired"),
           "an apply that fails at the zero point reads failed, not expired: " + status);
    expect(log.count("pending: failed") == 1 && log.count("expired") == 0, "one line says it failed");
}

struct GateScene {
    Scene s;
    uintptr_t cutscene, mystery;
    GateScene()
    {
        cutscene = s.w.cls("CutsceneCar_C", s.car_actor);
        mystery = s.w.cls("MysteryCar_C", s.car_actor);
        uintptr_t c = s.w.cdo(cutscene);
        s.w.set<uint32_t>(c + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
        s.w.set<uint32_t>(c + 0x108, s.w.name("DA_CarDataAsset"));
    }
    void cutscenes(int n, const char *name = "CutsceneCar_0")
    {
        for (int i = 0; i < n; i++) {
            uintptr_t o = s.w.object(cutscene, name);
            s.w.set<uint32_t>(o + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
            s.w.set<uint32_t>(o + 0x108, s.w.name("DA_CarDataAsset"));
        }
    }
};

void gate_only_cutscene_cars()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    g.cutscenes(5);
    s.w.object(s.controller_bp, "BP_CarMaterialController_C_3");
    s.w.object(s.wheel_bp, "BP_WheelFront_A_Right_C_9");
    Status st = l.apply(gated_json(), &out);
    expect(st.ok() && l.applied() && !l.pending() && !s.stock(),
           "only CutsceneCar_C cars (and wheels, a controller) alive: the set applies at once: " + text(st));
    expect(!s.w.touched_instance(), "no write touched a live instance");
    expect(has(out, "\"gate\":\"cars\"") &&
               has(out, "CutsceneCar_0.CarDataAssetObject=/Game/Cars/DA_CarDataAsset.DA_CarDataAsset"),
           "the result reads back the live cutscene cars (still stock): " + out);
    expect(log.count("census before write: blocking 0, exempt 5") == 1 &&
               log.count("census after write: blocking 0, exempt 5") == 1,
           "a census before and after the write, five same-named cars counted as five");
    expect(log.count("BP_BaseCar2022_Actor_C=0") == 2 && log.count("CutsceneCar_C=5") == 2 && log.count("UICar_C=0") == 2,
           "per-class tallies with untruncated names, zero race cars");
    expect(has(l.status_json(), "\"gate\":\"cars\"") && has(l.status_json(), "\"state\":\"applied\""), "status shows the gate");
    l.restore(&out);
    std::string status = l.status_json();
    expect(s.stock() && has(status, "\"state\":\"none\"") && has(status, "\"gate\":\"\"") && has(status, "\"stock\":true"),
           "the restore leaves state none and stock: " + status);
}

void follow_set()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    uintptr_t cut = s.w.object(g.cutscene, "CutsceneCar_0");
    s.w.set<uint32_t>(cut + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(cut + 0x108, s.w.name("DA_CarDataAsset"));
    uintptr_t live_car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    s.w.set<uint32_t>(live_car + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(live_car + 0x108, s.w.name("DA_CarDataAsset"));
    uintptr_t live_ctrl = s.w.object(s.controller_bp, "BP_CarMaterialController_C_4");
    s.w.set<uintptr_t>(live_ctrl + 0x100, s.stock_mat);
    std::string j = gated_json();
    j.replace(1, 0, "\"follow\":true,\"live_hard\":true,");
    Status st = l.apply(j, &out);
    expect(st.ok() && l.applied() && !l.pending() && l.following() && has(out, "\"follow\":true"),
           "a following set applies at once even with a live race car: " + text(st) + " " + out);
    expect(s.soft(s.cdo_bp) == CAR && !s.w.touched_instance(), "the apply itself writes defaults only");
    l.tick(1000);
    expect(s.soft(live_car) != CAR && s.w.get<uintptr_t>(live_ctrl + 0x100) == s.stock_mat,
           "an instance seen for the first time is not written yet");
    l.tick(1100);
    expect(s.soft(live_car) == CAR && s.w.get<uintptr_t>(live_ctrl + 0x100) == s.a_mat,
           "an instance seen on two passes in a row gets the look, the live race car and the live controller");
    expect(s.soft(cut) != CAR, "a cutscene car is never written");
    expect(log.count("follow: wrote 2 new target(s) (2 live)") == 1, "the pass logs what it wrote");
    size_t before_logs = log.lines.size();
    l.tick(1200);
    expect(log.lines.size() == before_logs, "a pass with nothing to do is silent");
    uintptr_t later = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_2");
    s.w.set<uint32_t>(later + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(later + 0x108, s.w.name("DA_CarDataAsset"));
    l.tick(1220);
    l.tick(1300);
    expect(s.soft(later) != CAR, "a pass is not run before its interval, and a new car waits for a second sighting");
    l.tick(1400);
    expect(s.soft(later) == CAR, "a car spawned later gets the look once it was seen twice");
    s.w.set<uint32_t>(s.cdo_bp + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(s.cdo_bp + 0x108, s.w.name("DA_CarDataAsset"));
    l.tick(1500);
    expect(s.soft(s.cdo_bp) == CAR && has(l.status_json(), "\"follow_rewritten\":1"),
           "a class default the game set back is written again: " + l.status_json());
    uintptr_t reloaded = s.w.cdo(s.bp_car);
    s.w.set<uint32_t>(reloaded + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(reloaded + 0x108, s.w.name("DA_CarDataAsset"));
    l.tick(1600);
    expect(s.soft(reloaded) == CAR, "a class default created after the set (a reloaded blueprint class) gets the look");
    st = l.restore(&out);
    expect(st.ok() && !l.following() && s.soft(live_car) == "/Game/Cars/DA_CarDataAsset.DA_CarDataAsset" &&
               s.w.get<uintptr_t>(live_ctrl + 0x100) == s.stock_mat && s.soft(later) == s.soft(s.cdo_ui) &&
               s.soft(s.cdo_ui) != CAR,
           "restore puts the stock value back on live instances too and stops following: " + out);
    l.tick(2000);
    l.tick(2100);
    expect(s.soft(live_car) != CAR, "no pass after the restore");
}

void follow_waits_for_finished_objects()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    s.w.set<uint32_t>(car + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(car + 0x108, s.w.name("DA_CarDataAsset"));
    std::string j = gated_json();
    j.replace(1, 0, "\"follow\":true,");
    expect(l.apply(j, &out).ok(), "a following set applies: " + out);
    int64_t t = 1000;
    for (uint32_t flag : {ue::RF_NEED_INITIALIZATION, ue::RF_NEED_LOAD, ue::RF_NEED_POST_LOAD, ue::RF_NEED_POST_LOAD_SUBOBJECTS,
                          ue::RF_WILL_BE_LOADED, ue::RF_BEGIN_DESTROYED}) {
        s.w.set<uint32_t>(car + ue::OBJ_FLAGS, flag);
        for (int i = 0; i < 3; i++)
            l.tick(t += 100);
        expect(s.soft(car) != CAR, "an object with flag " + std::to_string(flag) + " is not written");
    }
    s.w.set<uint32_t>(car + ue::OBJ_FLAGS, ue::RF_WAS_LOADED);
    for (int i = 0; i < 3; i++)
        l.tick(t += 100);
    expect(s.soft(car) != CAR, "a loaded object that is not load-completed is not written");
    s.w.set<uint32_t>(car + ue::OBJ_FLAGS, ue::RF_WAS_LOADED | ue::RF_LOAD_COMPLETED);
    for (int i = 0; i < 3; i++)
        l.tick(t += 100);
    expect(s.soft(car) == CAR, "a finished object is written");
    uintptr_t dying_cdo = s.w.cdo(s.bp_car, ue::RF_CLASS_DEFAULT | ue::RF_BEGIN_DESTROYED);
    for (int i = 0; i < 3; i++)
        l.tick(t += 100);
    expect(s.soft(dying_cdo) != CAR, "a class default that is being destroyed is not written either");
}

void follow_restores_with_the_career()
{
    GateScene g;
    Scene &s = g.s;
    bool career = false;
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    s.w.set<uint32_t>(car + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(car + 0x108, s.w.name("DA_CarDataAsset"));
    {
        Looks l = s.make();
        l.on_career([&] { return career; });
        std::string j = gated_json();
        j.replace(1, 0, "\"follow\":true,");
        expect(l.apply(j, &out).ok(), "a following set applies at the menu: " + out);
        l.tick(1000);
        expect(l.following(), "no career yet: it keeps following");
        career = true;
        l.tick(1100);
        l.tick(1200);
        expect(l.following() && s.soft(car) == CAR, "a career loaded: it follows and writes the live car");
        career = false;
        l.tick(1300);
        l.tick(1400);
        expect(l.following() && s.soft(car) == CAR, "one null read of the event manager is not an unload");
        career = true;
        l.tick(1500);
        career = false;
        for (int64_t at = 1600; at < 2000; at += 100)
            l.tick(at);
        expect(l.following(), "a gap shorter than the debounce, after a read that saw the career, is not an unload");
        l.tick(2100);
        expect(!l.following() && !l.applied() && s.stock() && s.soft(car) != CAR,
               "the career gone for the debounce: the stock values are back, on the live car too, and it stopped");
        l.tick(2200);
        expect(s.soft(car) != CAR, "nothing is written after");
        career = true;
        std::string j2 = gated_json();
        j2.replace(1, 0, "\"follow\":true,");
        expect(l.apply(j2, &out).ok() && l.following(), "a second set applies");
    }
    expect(s.stock(), "destroying the Looks puts the stock values back");
}

void follow_leaves_live_hard_pointers()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    std::string out;
    uintptr_t live_car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    s.w.set<uint32_t>(live_car + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(live_car + 0x108, s.w.name("DA_CarDataAsset"));
    uintptr_t live_ctrl = s.w.object(s.controller_bp, "BP_CarMaterialController_C_4");
    s.w.set<uintptr_t>(live_ctrl + 0x100, s.stock_mat);
    std::string j = gated_json();
    j.replace(1, 0, "\"follow\":true,");
    expect(l.apply(j, &out).ok(), "a following set without live_hard applies: " + out);
    l.tick(1000);
    l.tick(1100);
    expect(s.soft(live_car) == CAR, "a live soft path is written");
    expect(s.w.get<uintptr_t>(live_ctrl + 0x100) == s.stock_mat,
           "a live object pointer is left alone unless live_hard is set; the class defaults are written");
    expect(s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.a_mat, "the controller's class default holds the look");
    uintptr_t reloaded = s.w.cdo(s.controller_bp);
    s.w.set<uintptr_t>(reloaded + 0x100, s.stock_mat);
    l.tick(1200);
    expect(s.w.get<uintptr_t>(reloaded + 0x100) == s.a_mat, "a reloaded controller class default is written on the next pass");
    l.restore(&out);
    expect(s.w.get<uintptr_t>(live_ctrl + 0x100) == s.stock_mat && s.soft(live_car) != CAR, "restore leaves stock");
}

void gate_refuses_other_cars()
{
    {
        GateScene g;
        Looks l = g.s.make();
        std::string out;
        g.cutscenes(5);
        g.s.w.object(g.s.bp_car, "BP_BaseCar2022_Actor_C_0");
        expect(l.apply(gated_json(), &out).ok() && l.pending() && g.s.stock() && g.s.w.writes == 0 && has(out, "\"alive\":1"),
               "one race car among the cutscene cars: pending, nothing written: " + out);
        for (int64_t t = 0; t < 4000; t += 500)
            l.tick(t);
        expect(l.pending() && g.s.stock() && g.s.w.writes == 0, "and it stays that way");
    }
    {
        GateScene g;
        Looks l = g.s.make();
        std::string out;
        g.s.w.object(g.s.ui_car, "UICar_C_1");
        expect(l.apply(gated_json(), &out).ok() && l.pending() && g.s.w.writes == 0, "a UICar race preview refuses");
    }
    {
        GateScene g;
        Looks l = g.s.make();
        std::string out;
        g.s.w.object(g.mystery, "MysteryCar_0");
        expect(l.apply(gated_json(), &out).ok() && l.pending() && g.s.w.writes == 0, "an unknown CarActor class refuses");
    }
    {
        GateScene g;
        Looks l = g.s.make();
        std::string out;
        g.s.w.object(g.s.w.cls("CutsceneCar_C_2", g.s.car_actor), "X_0");
        g.s.w.object(g.s.w.cls("XCutsceneCar_C", g.s.car_actor), "X_1");
        expect(l.apply(gated_json(), &out).ok() && l.pending() && has(out, "\"alive\":2"),
               "the exemption is an exact class name, no pattern: " + out);
    }
}

void gate_dying_and_counts()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    uintptr_t cut = s.w.object(g.cutscene, "CutsceneCar_0");
    for (int i = 0; i < 4; i++)
        s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    l.apply(gated_json(), &out);
    l.tick(500);
    expect(l.pending() && has(l.status_json(), "\"min_alive\":5"), "five same-named race cars count as five: " + l.status_json());
    s.w.item_flags(cut, 1u << 29);
    l.tick(1000);
    expect(l.pending() && has(l.status_json(), "\"min_alive\":5"), "a dying cutscene car changes nothing");
    for (uintptr_t o : s.w.items) {
        uint32_t f = 0;
        std::memcpy(&f, reinterpret_cast<void *>(o + ue::OBJ_FLAGS), 4);
        if (!(f & 0x30) && s.w.get<uintptr_t>(o + ue::OBJ_CLASS) == s.bp_car)
            s.w.set<uint32_t>(o + ue::OBJ_FLAGS, ue::RF_BEGIN_DESTROYED);
    }
    (void)car;
    l.tick(1500);
    expect(l.applied() && !s.w.touched_instance(), "every race car dying: the set applies at the tick, instances untouched");
}

void gate_default_unchanged_and_refusals()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    std::string out;
    g.cutscenes(2);
    s.w.object(s.wheel_bp, "BP_WheelFront_A_Right_C_9");
    expect(l.apply(set_json(), &out).ok() && l.pending() && has(out, "\"alive\":3") && s.w.writes == 0,
           "without the gate every live instance of a written class blocks, cutscene cars and wheels included: " + out);
    expect(l.apply("{\"set\":\"x\",\"gate\":\"pattern*\",\"writes\":[{\"class\":\"CarActor\",\"property\":\"CarDataAssetObject\","
                   "\"asset\":\"" +
                       std::string(CAR) + "\"}]}",
                   &out)
                   .code == Code::refused,
           "an unknown gate is refused");
}

void gate_session_and_failed_write()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    bool session = true;
    l.on_session([&] { return session; });
    std::string out;
    g.cutscenes(2);
    expect(l.apply(gated_json(), &out).ok() && l.pending() && s.w.writes == 0 && has(out, "\"session\":true"),
           "a loaded session world blocks: " + out);
    l.tick(500);
    expect(l.pending() && s.stock(), "still blocked at the tick");
    session = false;
    l.tick(1000);
    expect(l.applied() && !s.stock(), "applies at the first tick after the session is gone");
    l.restore(&out);
    GateScene f;
    Looks m = f.s.make();
    f.s.w.fail_write_at = 2;
    f.cutscenes(1);
    Status st = m.apply(gated_json(), &out);
    expect(st.code == Code::failed && f.s.stock() && !m.applied(), "a write that does not read back is rolled back: " + text(st));
}

std::string with_targets(const std::string &list, std::string json = set_json())
{
    json.replace(1, 0, "\"targets\":" + list + ",");
    return json;
}

void targets_select_the_writes()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    Status st = l.apply(with_targets("[\"CarActor.CarDataAssetObject\"]"), &out);
    expect(st.ok() && l.applied() && has(out, "\"writes\":1"), "targets keeps only the soft write: " + text(st) + " " + out);
    expect(s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.stock_mat && s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel &&
               s.soft(s.cdo_car) != "/Game/Cars/DA_CarDataAsset.DA_CarDataAsset",
           "no hard pointer is written, the soft path is");
    for (const auto &w : s.w.written)
        expect(w.second != 8, "no 8 byte (pointer) write happened");
    l.restore(&out);
    expect(s.stock(), "restore puts it back");
    Scene t;
    Looks m = t.make();
    expect(m.apply(with_targets("[\"CarActor.Nope\"]"), &out).code == Code::refused && t.w.writes == 0,
           "a target no write has is refused");
    expect(m.apply(with_targets("[]"), &out).code == Code::refused, "an empty targets is refused");
    expect(m.apply(with_targets("\"CarActor.CarDataAssetObject\""), &out).code == Code::refused, "targets must be a list");
    expect(m.apply(with_targets("[\"CarMaterialController.TeamMaterialData\"]"), &out).ok() && has(out, "\"writes\":1"),
           "a hard-pointer-only variant works too");
}

void hard_pointers_are_checked()
{
    std::string out;
    {
        Scene s;
        Looks l = s.make();
        Logged log;
        l.on_log([&](const std::string &x) { log.lines.push_back(x); });
        Status st = l.apply(set_json(), &out);
        expect(st.ok() && l.applied() && log.count("hard pointer") >= 3,
               "every hard pointer is logged: " + std::to_string(log.count("hard pointer")));
        bool full = false;
        for (const auto &x : log.lines)
            full = full || (has(x, "hard pointer Default__") && has(x, " at 0x") && has(x, "holder index") &&
                            has(x, "item flags 0x") && has(x, "cluster 0") && has(x, "index ") && has(x, "stock "));
        expect(full, "the line has the address, names, flags and InternalIndex");
    }
    {
        Scene s;
        Looks l = s.make();
        s.w.item_cluster(s.a_mat, 12);
        Status st = l.apply(set_json(), &out);
        expect(st.code == Code::failed && has(st.reason, "garbage collection cluster") && s.stock() && s.w.writes == 0 &&
                   !l.applied(),
               "a pointee in a cluster is refused, nothing written: " + text(st));
    }
    {
        Scene s;
        Looks l = s.make();
        s.w.item_cluster(s.cdo_ctrl, -3);
        Status st = l.apply(set_json(), &out);
        expect(st.code == Code::failed && has(st.reason, "holder") && s.stock() && s.w.writes == 0,
               "a holder in a cluster is refused: " + text(st));
    }
    for (uint32_t bit : {21u, 28u, 29u}) {
        Scene s;
        Looks l = s.make();
        s.w.item_flags(s.a_mat, 1u << bit);
        Status st = l.apply(set_json(), &out);
        expect(st.code == Code::failed && has(st.reason, "garbage, unreachable or pending kill") && s.stock() && s.w.writes == 0,
               "a pointee flagged " + std::to_string(bit) + " is refused: " + text(st));
    }
    {
        Scene s;
        Looks l = s.make();
        s.w.item_cluster(s.cdo_car, 5);
        Status st = l.apply(with_targets("[\"CarActor.CarDataAssetObject\"]"), &out);
        expect(st.ok() && l.applied(), "a clustered holder does not matter for a soft write: " + text(st));
    }
    {
        Scene s;
        Looks l = s.make();
        s.w.item_cluster(s.cdo_ctrl, 7);
        std::string probe = "{\"writes\":[{\"class\":\"CarMaterialController\",\"property\":\"TeamMaterialData\"}]}";
        Status st = l.probe(probe, &out);
        expect(st.ok() && has(out, "\"cluster\":7") && has(out, "\"value_cluster\":0") && has(out, "\"value_index\":") &&
                   s.w.writes == 0,
               "the probe prints the holder and value cluster and index, read only: " + out);
    }
}

void failures_leave_stock()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    s.w.assets.erase(WHEEL);
    Status st = l.apply(set_json(), &out);
    expect(st.code == Code::failed && has(st.reason, "did not load") && s.stock() && !l.applied(),
           "an asset that does not load fails with nothing written: " + text(st));
    s.w.assets[WHEEL] = s.a_wheel;
    st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"CarActor\",\"property\":\"Nope\",\"asset\":\"" + std::string(CAR) +
                     "\"}]}",
                 &out);
    expect(st.code == Code::failed && has(st.reason, "no property Nope") && s.stock(), "an unknown property fails: " + text(st));
    st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"BP_WheelFront_A_Right_C\",\"property\":\"Label\",\"asset\":\"" +
                     std::string(WHEEL) + "\"}]}",
                 &out);
    expect(st.code == Code::failed && has(st.reason, "StrProperty") && s.stock(),
           "a property that is not a soft path or an object pointer fails: " + text(st));
    st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"NoSuchClass\",\"property\":\"P\",\"asset\":\"" + std::string(CAR) +
                     "\"}]}",
                 &out);
    expect(st.code == Code::failed && has(st.reason, "not in memory") && s.stock(),
           "a class the game has not loaded fails, naming class_asset: " + text(st));
    s.w.break_load = true;
    st = l.apply(set_json(), &out);
    expect(st.code == Code::failed && has(st.reason, "faulted") && s.stock(), "a loader call that faults fails: " + text(st));
    s.w.break_load = false;
    s.w.writes = 0;
    s.w.fail_write_at = 3;
    st = l.apply(set_json(), &out);
    expect(st.code == Code::failed && has(st.reason, "put back") && !l.applied(),
           "a write that does not read back fails: " + text(st));
    s.w.fail_write_at = -1;
    expect(s.stock(), "and the writes before it were put back");
}

void class_loaded_on_demand()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    const char *bp = "/Game/Cars/Wheels/BP_WheelRear_A_Left.BP_WheelRear_A_Left_C";
    uintptr_t rear = 0, rear_cdo = 0;
    s.w.assets[bp] = s.w.object(0, "BP_WheelRear_A_Left_C");
    s.w.on_load[bp] = [&] {
        rear = s.w.cls("BP_WheelRear_A_Left_C");
        s.w.prop(rear, "MaterialData", s.w.field_object, 0x100, 8);
        rear_cdo = s.w.cdo(rear);
        s.w.set<uintptr_t>(rear_cdo + 0x100, s.stock_wheel);
    };
    Status st =
        l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"BP_WheelRear_A_Left_C\",\"property\":\"MaterialData\",\"asset\":\"" +
                    std::string(WHEEL) + "\",\"class_asset\":\"" + bp + "\"}]}",
                &out);
    expect(st.ok() && s.w.get<uintptr_t>(rear_cdo + 0x100) == s.a_wheel,
           "a class that is not in memory is loaded through class_asset first: " + text(st));
    l.restore(&out);
    expect(s.w.get<uintptr_t>(rear_cdo + 0x100) == s.stock_wheel, "and its default is restored");
}

void drift_and_gone()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    l.apply(set_json(), &out);
    s.w.set<uintptr_t>(s.cdo_wheel + 0x100, 0x9999);
    Status st = l.restore(&out);
    expect(st.ok() && has(out, "held another value") && s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel,
           "a value the game changed under us is reported as drift and still put back to stock: " + out);
    l.apply(set_json(), &out);
    s.w.set<uint32_t>(s.cdo_ui + ue::OBJ_NAME, s.w.name("Reused"));
    uintptr_t other = s.w.cls("Other");
    s.w.set<uintptr_t>(s.cdo_ui + ue::OBJ_CLASS, other);
    st = l.restore(&out);
    expect(has(out, "is gone") && s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel,
           "an object the game freed is skipped and reported, the rest restored: " + out);
}

void capability_gate()
{
    CapabilityTable t;
    TableInputs in;
    in.build = "Steam 1.11.0";
    Arm arm;
    arm.capabilities = {"game", "career.looks"};
    const std::string addon = "swofty.f1m-seasons-2021";
    arm.addons.push_back({addon, arm.capabilities});
    in.arm = arm;
    in.row_missing = [](const std::string &row) {
        for (const auto &r : SWOFTY_F1M_SITE_ROWS)
            if (row == r.id)
                return r.pattern ? std::string() : std::string("not found yet");
        return std::string("unknown");
    };
    t.compute(in);
    expect(t.status("career.looks").ok() && t.check_call("career.looks", "set", arm, &addon, nullptr).ok(),
           "career.looks is ok on the shipped rows for an addon that lists it, with no session grant: " +
               text(t.status("career.looks")));
    in.row_missing = [](const std::string &row) { return row == "ue.process_event" ? std::string("x") : std::string(); };
    t.compute(in);
    expect(t.status("career.looks").reason == "ue.process_event",
           "a build where its row does not resolve: unavailable: ue.process_event");
    in.build.clear();
    t.compute(in);
    expect(t.status("career.looks").reason == "build", "an unknown build: unavailable: build");
    in.build = "Steam 1.11.0";
    arm.capabilities = {"game"};
    arm.addons[0].second = {"game"};
    in.arm = arm;
    in.row_missing = [](const std::string &) { return std::string(); };
    t.compute(in);
    expect(!t.status("career.looks").ok() && has(t.status("career.looks").reason, "not armed"),
           "not armed unless an addon lists it");
    const CapabilityDef *d = capability_def("career.looks");
    expect(d && d->session == "-" && std::find(d->rows.begin(), d->rows.end(), "ue.process_event") != d->rows.end() &&
               std::find(d->rows.begin(), d->rows.end(), "race.manager_tick") == d->rows.end() &&
               std::find(d->rows.begin(), d->rows.end(), "career.looks.proven") == d->rows.end(),
           "it needs ue.process_event and no hook row and no proof row");
}

} // namespace

int main()
{
    writes_and_restore();
    stock_object_freed();
    same_name_is_not_alive();
    type_checks();
    soft_pointer_weak_part();
    late_class_default();
    probe_reads_only();
    exact_class();
    second_set_restores_first();
    refusals();
    busy_with_a_live_car();
    pending_applies_at_zero();
    pending_expires();
    pending_count_min_tracks();
    restore_clears_pending();
    second_set_replaces_pending();
    menu_return_drops_pending();
    destroyed_cars_do_not_count();
    census_logs_pass_time();
    failed_apply_at_zero_is_failed();
    gate_only_cutscene_cars();
    follow_set();
    follow_waits_for_finished_objects();
    follow_restores_with_the_career();
    follow_leaves_live_hard_pointers();
    gate_refuses_other_cars();
    gate_dying_and_counts();
    gate_default_unchanged_and_refusals();
    gate_session_and_failed_write();
    targets_select_the_writes();
    hard_pointers_are_checked();
    failures_leave_stock();
    class_loaded_on_demand();
    drift_and_gone();
    capability_gate();
    return check::done("f1m looks");
}
