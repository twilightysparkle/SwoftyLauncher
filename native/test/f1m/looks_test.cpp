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
    bool break_load = false;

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
        return true;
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
        prop(load, "Asset", field_soft, 0, 40);
        prop(load, "ReturnValue", field_object, 40, 8);
        set<uint32_t>(load + ue::STRUCT_PROPS_SIZE, 48);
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
        std::string path = text_of(get<uint32_t>(parms + 8)) + "." + text_of(get<uint32_t>(parms + 16));
        if (auto cb = on_load.find(path); cb != on_load.end()) {
            cb->second();
            on_load.erase(cb);
        }
        auto it = assets.find(path);
        set<uintptr_t>(parms + 40, it == assets.end() ? 0 : it->second);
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
    s.w.prop(holder, "Ref", s.w.field_soft, 0x180, 40);
    uintptr_t cdo = s.w.cdo(holder);
    s.w.set<uint32_t>(cdo + 0x180, 5);
    s.w.set<uint32_t>(cdo + 0x188, s.w.name("/Game/Cars/X"));
    s.w.set<uint32_t>(cdo + 0x190, s.w.name("X"));
    Looks l = s.make();
    std::string out;
    Status st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"SoftHolder\",\"property\":\"Ref\",\"asset\":\"" +
                            std::string(CAR) + "\"}]}",
                        &out);
    expect(st.ok() && s.w.get<uint32_t>(cdo + 0x180) == 0 &&
               s.w.text_of(s.w.get<uint32_t>(cdo + 0x188)) == "/Game/Swofty/Seasons/2021/Cars/DA_CarDataAsset",
           "a soft pointer gets the names at +8 and its weak pointer zeroed: " + text(st));
    l.restore(&out);
    expect(s.w.get<uint32_t>(cdo + 0x180) == 5 && s.w.text_of(s.w.get<uint32_t>(cdo + 0x190)) == "X",
           "the weak part and the names come back");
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
    expect(st.code == Code::busy && has(st.reason, "BP_BaseCar2022_Actor_C_0") && s.stock() && !l.applied(),
           "a live car blocks the apply and nothing is written: " + text(st));
    s.w.item_flags(car, 1u << 21);
    st = l.apply(set_json(), &out);
    expect(st.code == Code::busy && s.stock(), "no item flag makes a car invisible to the guard (garbage bit): " + text(st));
    s.w.item_flags(car, 1u << 23);
    st = l.apply(set_json(), &out);
    expect(st.code == Code::busy && s.stock(), "nor the clustered-reachable bit 23 a live car can carry: " + text(st));
    s.w.item_flags(car, 0);
    uintptr_t comp = s.w.object(s.controller_bp, "BP_CarMaterialController_C_3");
    st = l.apply(set_json(), &out);
    expect(st.code == Code::busy && has(st.reason, "BP_CarMaterialController_C_3") && s.stock(),
           "a live material controller blocks it too");
    (void)comp;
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
    failures_leave_stock();
    class_loaded_on_demand();
    drift_and_gone();
    capability_gate();
    return check::done("f1m looks");
}
