// The `ue` table over the reflection layer (ue.hpp) and the platform. Every read of the game's memory goes through the
// platform, so a bad pointer is a failed read. A layout is taken from the game's own properties, and what does not have
// the shape it should is refused.
#include "ue_table.hpp"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstddef>
#include <cstring>
#include <deque>
#include <functional>
#include <limits>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <thread>
#include <unordered_map>
#include <utility>
#include <vector>

#include <swofty/json.hpp>

#include "core.hpp"
#include "live.hpp"
#include "log.hpp"
#include "plugins.hpp"
#include "ue.hpp"

namespace f1m {

namespace {

namespace json = swofty::json;

// The plugin an entry was called from. Only an entry itself may ask: its return address is in the plugin's image.
#define CALLER f1m::plugins().at(reinterpret_cast<uintptr_t>(__builtin_return_address(0)))

// EPropertyFlags.
constexpr uint64_t CONST_PARM = 0x2, PARM = 0x80, OUT_PARM = 0x100, RETURN_PARM = 0x400;
constexpr uint32_t STRING_SIZE = 16, NAME_SIZE = 8, POINTER_SIZE = 8, ENUM_ENTRY = 16;
constexpr int32_t MAX_STRING = 1 << 16, MAX_ENUM = 4096, MAX_DIM = 1 << 16;
constexpr uint32_t MAX_PARAMS = 1 << 16;
constexpr int MAX_DEPTH = 16;
// How many values one get, call or hook turns into JSON.
constexpr size_t MAX_VALUES = 1 << 17;

// ---- the calling plugin and the thread

struct FunctionHook;

// The hook handlers that run on this thread now, the innermost first.
struct Frame {
    const Frame *under;
    const FunctionHook *hook;
    const Plugin *plugin;
};
thread_local const Frame *t_frame = nullptr;

struct Access {
    Platform &p;
    uintptr_t objects;
    Reflection r;
};

// Whether the call may run now. A handler that ends in a call to the table returns straight to the core, so its plugin is
// the one whose handler runs.
Status enter(const Plugin *&from, std::optional<Access> *out, const char *method = "state")
{
    if (!from && t_frame)
        from = t_frame->plugin;
    if (!from)
        return Status::refused("the call does not come from a plugin the core loaded");
    if (Status s = core().admit(SWOFTY_F1M_CAP_GAME, method, from->addon, 0, true); !s.ok())
        return s;
    Platform *p = live().platform();
    if (!p)
        return Status::unavailable("no game");
    if (!live().on_game_thread())
        return Status::busy("only on the game thread: in an event, a hook or a game.post job");
    const uintptr_t objects = live().row("ue.guobjectarray"), names = live().row("ue.name_pool");
    if (!objects || !names)
        return Status::unavailable(objects ? "ue.name_pool" : "ue.guobjectarray");
    out->emplace(Access{*p, objects, Reflection(*p, objects, names)});
    return Status::good();
}

SwoftyF1mStatus give(const Status &s, std::string_view text, char *to, size_t cap, size_t *len)
{
    if (len)
        *len = s.ok() ? text.size() : 0;
    if (to && cap)
        to[0] = 0;
    if (!s.ok())
        return to_c(s);
    if (!to || cap <= text.size())
        return to_c(Status::refused("the answer needs " + std::to_string(text.size() + 1) + " bytes"));
    std::memcpy(to, text.data(), text.size());
    to[text.size()] = 0;
    return to_c(s);
}

std::string quoted(std::string_view s) { return "\"" + std::string(s) + "\""; }

// ---- objects and their handles

struct Head {
    uintptr_t at = 0, cls = 0, outer = 0;
    int32_t slot = -1, serial = 0, cluster = 0;
    uint32_t item_flags = 0, flags = 0;
    uint32_t name[2] = {};
};

template <class T> T from(const uint8_t *at)
{
    T v;
    std::memcpy(&v, at, sizeof v);
    return v;
}

// The object of one item of the object array; false for an empty slot, or one whose object does not say it is in it.
bool head_of(const Access &a, int32_t slot, const uint8_t *item, Head *out)
{
    uint8_t obj[ue::OBJ_OUTER + 8];
    Head h;
    h.at = from<uintptr_t>(item);
    if (!h.at || !a.p.read(h.at, obj, sizeof obj) || from<int32_t>(obj + ue::OBJ_INDEX) != slot)
        return false;
    h.slot = slot;
    h.item_flags = from<uint32_t>(item + ue::ITEM_FLAGS);
    h.cluster = from<int32_t>(item + ue::ITEM_CLUSTER);
    h.serial = from<int32_t>(item + ue::ITEM_SERIAL);
    h.flags = from<uint32_t>(obj + ue::OBJ_FLAGS);
    h.cls = from<uintptr_t>(obj + ue::OBJ_CLASS);
    std::memcpy(h.name, obj + ue::OBJ_NAME, sizeof h.name);
    h.outer = from<uintptr_t>(obj + ue::OBJ_OUTER);
    if (!h.cls)
        return false;
    *out = h;
    return true;
}

// `use` gets the items of the array from slot `first` on, `n` at a time, until it answers false.
template <class F> void items(const Access &a, int32_t first, int32_t end, F use)
{
    constexpr int32_t AT_ONCE = 512, CHUNK = static_cast<int32_t>(ue::CHUNK_ITEMS);
    std::vector<uint8_t> raw(static_cast<size_t>(AT_ONCE) * ue::ITEM_SIZE);
    uintptr_t chunks = 0, chunk = 0;
    if (!a.p.get(a.objects + ue::ARRAY_OBJECTS, &chunks) || !chunks)
        return;
    for (int32_t i = first; i < end;) {
        const int32_t n = std::min({AT_ONCE, end - i, CHUNK - i % CHUNK});
        if (a.p.get(chunks + static_cast<uintptr_t>(i / CHUNK) * 8, &chunk) && chunk &&
            a.p.read(chunk + static_cast<uintptr_t>(i % CHUNK) * ue::ITEM_SIZE, raw.data(),
                     static_cast<size_t>(n) * ue::ITEM_SIZE))
            for (int32_t k = 0; k < n; k++)
                if (!use(i + k, raw.data() + static_cast<size_t>(k) * ue::ITEM_SIZE))
                    return;
        i += n;
    }
}

template <class F> void each_object(const Access &a, F use)
{
    items(a, 0, a.r.count(), [&](int32_t slot, const uint8_t *item) {
        Head h;
        return !head_of(a, slot, item, &h) || use(h);
    });
}

bool head_at(const Access &a, int32_t slot, Head *out)
{
    bool ok = false;
    if (slot >= 0 && slot < a.r.count())
        items(a, slot, slot + 1, [&](int32_t i, const uint8_t *item) {
            ok = head_of(a, i, item, out);
            return false;
        });
    return ok;
}

// The object at an address the game holds; false when the object array does not have it.
bool head_by_address(const Access &a, uintptr_t obj, Head *out)
{
    return obj && head_at(a, a.r.index_of(obj), out) && out->at == obj;
}

// Not destroyed, and not waiting for the garbage collector.
bool alive(const Head &h)
{
    return !(h.item_flags & (ue::ITEM_GARBAGE | ue::ITEM_UNREACHABLE | ue::ITEM_PENDING_KILL)) &&
           !(h.flags & (ue::RF_BEGIN_DESTROYED | ue::RF_FINISH_DESTROYED));
}

// Built and loaded.
bool ready(const Head &h)
{
    return alive(h) && !(h.flags & (ue::RF_NEED_INITIALIZATION | ue::RF_NEED_LOAD | ue::RF_NEED_POST_LOAD |
                                    ue::RF_NEED_POST_LOAD_SUBOBJECTS | ue::RF_WILL_BE_LOADED));
}

// A class default object, an archetype, or a part of one.
bool is_template(const Access &a, const Head &h)
{
    if (h.flags & (ue::RF_CLASS_DEFAULT | ue::RF_ARCHETYPE))
        return true;
    uintptr_t outer = h.outer;
    for (int i = 0; outer && i < ue::MAX_CHAIN; i++, outer = a.r.outer_of(outer))
        if (a.r.object_flags(outer) & (ue::RF_CLASS_DEFAULT | ue::RF_ARCHETYPE))
            return true;
    return false;
}

// A handle fits a double: the slot in 22 bits, then 30 bits of the engine's serial number, or, with the bit after them
// set, of a number of the core's own. The engine gives an object a serial number only once something points weakly at it,
// and never the same one twice; for an object without one the core remembers what the object is, for its slot.
constexpr int SLOT_BITS = 22, SERIAL_BITS = 30;
constexpr uint64_t SLOT_MASK = (1ull << SLOT_BITS) - 1, SERIAL_MASK = (1ull << SERIAL_BITS) - 1,
                   OWN_BIT = 1ull << (SLOT_BITS + SERIAL_BITS);

struct Known {
    uint32_t id = 0;
    Head head;
};

// Game thread only.
std::unordered_map<int32_t, Known> &known_slots()
{
    static auto *map = new std::unordered_map<int32_t, Known>;
    return *map;
}

// Whether the object in the slot now is the one remembered. The engine empties a slot's serial number as it frees the
// object, so one seen since then has to stay.
bool same(Known &k, const Head &now)
{
    const Head &was = k.head;
    if (was.at != now.at || was.cls != now.cls || was.outer != now.outer || was.name[0] != now.name[0] ||
        was.name[1] != now.name[1] || (was.serial && was.serial != now.serial))
        return false;
    k.head.serial = now.serial;
    return true;
}

SwoftyF1mObject handle_of(const Head &h)
{
    static uint32_t next = 0;
    if (h.slot < 0 || static_cast<uint64_t>(h.slot) > SLOT_MASK)
        return 0;
    auto &slots = known_slots();
    auto it = slots.find(h.slot);
    if (it != slots.end() && !same(it->second, h)) {
        slots.erase(it);
        it = slots.end();
    }
    if (it == slots.end()) {
        if (h.serial > 0 && static_cast<uint64_t>(h.serial) <= SERIAL_MASK)
            return static_cast<uint64_t>(h.serial) << SLOT_BITS | static_cast<uint64_t>(h.slot);
        if (next >= SERIAL_MASK)
            return 0;
        it = slots.emplace(h.slot, Known{++next, h}).first;
    }
    return OWN_BIT | static_cast<uint64_t>(it->second.id) << SLOT_BITS | static_cast<uint64_t>(h.slot);
}

SwoftyF1mObject handle_at(const Access &a, uintptr_t obj)
{
    Head h;
    return head_by_address(a, obj, &h) ? handle_of(h) : 0;
}

Status object_of(const Access &a, SwoftyF1mObject handle, Head *out)
{
    if (!handle)
        return Status::refused("0 is no object");
    const auto slot = static_cast<int32_t>(handle & SLOT_MASK);
    const uint64_t number = handle >> SLOT_BITS & SERIAL_MASK;
    bool ok = !(handle >> (SLOT_BITS + SERIAL_BITS + 1)) && head_at(a, slot, out);
    if (ok && (handle & OWN_BIT)) {
        auto it = known_slots().find(slot);
        ok = it != known_slots().end() && it->second.id == number && same(it->second, *out);
    } else if (ok) {
        ok = number && static_cast<uint64_t>(static_cast<uint32_t>(out->serial)) == number;
    }
    return ok && alive(*out) ? Status::good() : Status::refused("the object is gone");
}

std::string path_of(const Reflection &r, uintptr_t obj)
{
    std::vector<uintptr_t> chain;
    for (; obj && chain.size() < static_cast<size_t>(ue::MAX_CHAIN); obj = r.outer_of(obj))
        chain.push_back(obj);
    auto package = [&](size_t i) { return i < chain.size() && r.class_name(chain[i]) == "Package"; };
    std::string out;
    for (size_t i = chain.size(); i-- > 0;) {
        if (i + 1 < chain.size())
            out += !package(i + 1) && package(i + 2) ? ":" : ".";
        out += r.object_name(chain[i]);
    }
    return out;
}

// ---- layouts

enum class Kind : uint8_t {
    integer,
    natural,
    real,
    boolean,
    enumeration,
    name,
    string,
    object,
    cls,
    weak,
    structure,
    array,
    other,
};

struct Field;
using Members = std::vector<const Field *>;

struct Field {
    std::string name, type;
    Kind kind = Kind::other;
    uint32_t offset = 0, size = 0, dim = 1;
    uint64_t flags = 0;
    // The class an object is of, the struct, or the enum (0 for a plain byte).
    uintptr_t inner = 0;
    // A bool's byte in its field, the bits it writes and the bits it is.
    uint8_t byte = 0, byte_mask = 0, field_mask = 0;
    const Field *element = nullptr;
    const Members *members = nullptr;

    uint32_t whole() const { return size * dim; }
};

// The properties of one value and of everything in it, as they describe themselves. A property that does not read, or not
// as its type is, leaves the layout not ok.
class Layout {
public:
    explicit Layout(const Access &a) : p_(a.p), r_(a.r) {}
    Layout(const Layout &) = delete;
    Layout &operator=(const Layout &) = delete;

    bool ok() const { return ok_; }

    const Field *field(uintptr_t at, int depth = 0)
    {
        if (auto it = seen_.find(at); it != seen_.end())
            return it->second;
        Field &f = fields_.emplace_back();
        seen_[at] = &f;
        uint32_t name[2] = {};
        uint32_t class_name[2] = {};
        uintptr_t cls = 0;
        int32_t dim = 0;
        if (!p_.read(at + ue::FIELD_NAME, name, sizeof name) || !p_.get(at + ue::FIELD_CLASS, &cls) || !cls ||
            !p_.read(cls, class_name, sizeof class_name) || !p_.get(at + ue::PROP_OFFSET, &f.offset) ||
            !p_.get(at + ue::PROP_ELEMENT_SIZE, &f.size) || !p_.get(at + ue::PROP_ARRAY_DIM, &dim) ||
            !p_.get(at + ue::PROP_FLAGS, &f.flags) || dim < 1 || dim > MAX_DIM ||
            f.size > (1u << 28) / static_cast<uint32_t>(dim)) {
            ok_ = false;
            return &f;
        }
        f.name = r_.name(name[0], name[1]);
        f.type = r_.name(class_name[0], class_name[1]);
        f.dim = static_cast<uint32_t>(dim);
        ok_ = shape(f, at, depth) && ok_;
        return &f;
    }

    // The properties of a struct and of its parents.
    const Members *members(uintptr_t structure, int depth, bool parents = true)
    {
        if (auto it = structs_.find(structure); it != structs_.end())
            return &it->second;
        Members &out = structs_[structure];
        for (int chain = 0; structure && chain < ue::MAX_CHAIN; chain++, structure = parents ? r_.super_of(structure) : 0) {
            uintptr_t at = 0;
            int n = 0;
            ok_ = p_.get(structure + ue::STRUCT_CHILD_PROPS, &at) && ok_;
            for (; ok_ && at && n < ue::MAX_PROPS; n++) {
                out.push_back(field(at, depth));
                ok_ = p_.get(at + ue::FIELD_NEXT, &at) && ok_;
            }
            ok_ = ok_ && n < ue::MAX_PROPS;
        }
        return &out;
    }

private:
    bool shape(Field &f, uintptr_t at, int depth)
    {
        struct Plain {
            const char *type;
            Kind kind;
            uint32_t size;
        };
        static constexpr Plain PLAIN[] = {
            {"IntProperty", Kind::integer, 4},          {"Int8Property", Kind::integer, 1},
            {"Int16Property", Kind::integer, 2},        {"Int64Property", Kind::integer, 8},
            {"UInt16Property", Kind::natural, 2},       {"UInt32Property", Kind::natural, 4},
            {"UInt64Property", Kind::natural, 8},       {"FloatProperty", Kind::real, 4},
            {"DoubleProperty", Kind::real, 8},          {"NameProperty", Kind::name, NAME_SIZE},
            {"StrProperty", Kind::string, STRING_SIZE}, {"WeakObjectProperty", Kind::weak, 8},
        };
        for (const auto &p : PLAIN)
            if (f.type == p.type) {
                f.kind = p.kind;
                return f.size == p.size;
            }
        if (f.type == "ByteProperty") {
            f.kind = Kind::enumeration;
            return f.size == 1 && p_.get(at + ue::PROP_INNER, &f.inner);
        }
        if (f.type == "EnumProperty") {
            f.kind = Kind::enumeration;
            return (f.size == 1 || f.size == 2 || f.size == 4 || f.size == 8) && p_.get(at + ue::PROP_ENUM, &f.inner) && f.inner;
        }
        if (f.type == "BoolProperty") {
            uint8_t b[4] = {};
            f.kind = Kind::boolean;
            if (!p_.read(at + ue::PROP_BOOL, b, sizeof b))
                return false;
            f.byte = b[1];
            f.byte_mask = b[2];
            f.field_mask = b[3];
            const bool one_bit = f.field_mask && !(f.field_mask & (f.field_mask - 1)) && f.byte_mask == f.field_mask;
            return f.byte < 8 && f.byte < f.size && (one_bit || (f.field_mask == 0xff && f.byte_mask == 1));
        }
        if (f.type == "ObjectProperty" || f.type == "ObjectPtrProperty") {
            f.kind = Kind::object;
            return f.size == POINTER_SIZE && p_.get(at + ue::PROP_INNER, &f.inner) && f.inner;
        }
        if (f.type == "ClassProperty" || f.type == "ClassPtrProperty") {
            f.kind = Kind::cls;
            return f.size == POINTER_SIZE;
        }
        if (depth >= MAX_DEPTH)
            return true;
        if (f.type == "StructProperty") {
            f.kind = Kind::structure;
            if (!p_.get(at + ue::PROP_INNER, &f.inner) || !f.inner)
                return false;
            f.members = members(f.inner, depth + 1);
            return std::all_of(f.members->begin(), f.members->end(),
                               [&](const Field *m) { return static_cast<uint64_t>(m->offset) + m->whole() <= f.size; });
        }
        if (f.type == "ArrayProperty") {
            uintptr_t inner = 0;
            uint8_t flags = 0;
            if (f.size != STRING_SIZE || !p_.get(at + ue::PROP_INNER, &inner) || !inner ||
                !p_.get(at + ue::PROP_ARRAY_FLAGS, &flags))
                return false;
            // One in a frozen memory image has an offset where the others have a pointer.
            if (flags)
                return true;
            f.kind = Kind::array;
            f.element = field(inner, depth + 1);
            return f.element->size > 0 && f.element->dim == 1 && f.element->offset == 0;
        }
        return true;
    }

    Platform &p_;
    Reflection r_;
    bool ok_ = true;
    std::deque<Field> fields_;
    std::map<uintptr_t, const Field *> seen_;
    std::map<uintptr_t, Members> structs_;
};

struct ArrayHead {
    uintptr_t data = 0;
    int32_t num = 0, max = 0;
};
static_assert(sizeof(ArrayHead) == STRING_SIZE);

bool sound(const ArrayHead &h, int32_t most) { return h.num >= 0 && h.num <= h.max && h.num <= most && (!h.num || h.data); }

// ---- values to JSON

std::string narrow(std::u16string_view s)
{
    std::string out;
    for (size_t i = 0; i < s.size(); i++) {
        uint32_t c = s[i];
        if (c >= 0xd800 && c < 0xdc00 && i + 1 < s.size() && s[i + 1] >= 0xdc00 && s[i + 1] < 0xe000)
            c = 0x10000 + ((c - 0xd800) << 10) + (s[++i] - 0xdc00u);
        else if (c >= 0xd800 && c < 0xe000)
            c = 0xfffd;
        json::detail::utf8_put(out, c);
    }
    return out;
}

bool widen(std::string_view s, std::u16string *out)
{
    out->clear();
    for (size_t i = 0; i < s.size();) {
        uint32_t c = 0;
        if (!json::detail::utf8_next(s, i, c) || !c)
            return false;
        if (c >= 0x10000) {
            out->push_back(static_cast<char16_t>(0xd800 + ((c - 0x10000) >> 10)));
            out->push_back(static_cast<char16_t>(0xdc00 + ((c - 0x10000) & 0x3ff)));
        } else {
            out->push_back(static_cast<char16_t>(c));
        }
    }
    return true;
}

// A value that does not read is null in what holds it.
class Reader {
public:
    explicit Reader(const Access &a) : a_(a) {}

    bool over() const { return over_; }
    // Whether the value itself, not only a part of it, read.
    bool read(const Field &f, uintptr_t at, bool single, json::Value *out)
    {
        if (single || f.dim == 1)
            return one(f, at, 0, out);
        json::Array list;
        for (uint32_t i = 0; i < f.dim && !over_; i++) {
            json::Value v;
            one(f, at + static_cast<uintptr_t>(i) * f.size, 0, &v);
            list.push_back(std::move(v));
        }
        *out = std::move(list);
        return true;
    }

private:
    template <class T> bool number(uintptr_t at, json::Value *out)
    {
        T v{};
        if (!a_.p.get(at, &v))
            return false;
        *out = v;
        return true;
    }

    bool one(const Field &f, uintptr_t at, int depth, json::Value *out)
    {
        if (++values_ > MAX_VALUES || depth > MAX_DEPTH) {
            over_ = true;
            return false;
        }
        switch (f.kind) {
        case Kind::integer:
            return f.size == 1   ? number<int8_t>(at, out)
                   : f.size == 2 ? number<int16_t>(at, out)
                   : f.size == 4 ? number<int32_t>(at, out)
                                 : number<int64_t>(at, out);
        case Kind::natural:
        case Kind::enumeration:
            return f.size == 1   ? number<uint8_t>(at, out)
                   : f.size == 2 ? number<uint16_t>(at, out)
                   : f.size == 4 ? number<uint32_t>(at, out)
                                 : number<uint64_t>(at, out);
        case Kind::real:
            return f.size == 4 ? number<float>(at, out) : number<double>(at, out);
        case Kind::boolean: {
            uint8_t b = 0;
            if (!a_.p.get(at + f.byte, &b))
                return false;
            *out = (b & f.field_mask) != 0;
            return true;
        }
        case Kind::name: {
            uint32_t n[2] = {};
            if (!a_.p.read(at, n, sizeof n))
                return false;
            std::string text = a_.r.name(n[0], n[1]);
            if (text.empty())
                return false;
            *out = std::move(text);
            return true;
        }
        case Kind::string:
            return string(at, out);
        case Kind::object:
        case Kind::cls: {
            uintptr_t obj = 0;
            if (!a_.p.get(at, &obj))
                return false;
            *out = handle_at(a_, obj);
            return true;
        }
        case Kind::weak: {
            int32_t w[2] = {};
            Head h;
            if (!a_.p.read(at, w, sizeof w))
                return false;
            *out = w[1] && head_at(a_, w[0], &h) && h.serial == w[1] && alive(h) ? handle_of(h) : SwoftyF1mObject(0);
            return true;
        }
        case Kind::structure: {
            json::Object o;
            for (const Field *m : *f.members) {
                json::Value v;
                if (m->dim == 1) {
                    one(*m, at + m->offset, depth + 1, &v);
                } else {
                    json::Array list;
                    for (uint32_t i = 0; i < m->dim && !over_; i++) {
                        json::Value e;
                        one(*m, at + m->offset + static_cast<uintptr_t>(i) * m->size, depth + 1, &e);
                        list.push_back(std::move(e));
                    }
                    v = std::move(list);
                }
                if (over_)
                    return false;
                o[m->name] = std::move(v);
            }
            *out = std::move(o);
            return true;
        }
        case Kind::array: {
            ArrayHead h;
            if (!a_.p.get(at, &h) || !sound(h, std::numeric_limits<int32_t>::max()))
                return false;
            if (static_cast<size_t>(h.num) > MAX_VALUES) {
                over_ = true;
                return false;
            }
            json::Array list;
            for (int32_t i = 0; i < h.num && !over_; i++) {
                json::Value v;
                one(*f.element, h.data + static_cast<uintptr_t>(i) * f.element->size, depth + 1, &v);
                list.push_back(std::move(v));
            }
            *out = std::move(list);
            return !over_;
        }
        case Kind::other:
            break;
        }
        json::Object o;
        o["type"] = f.type;
        *out = std::move(o);
        return true;
    }

    bool string(uintptr_t at, json::Value *out)
    {
        ArrayHead h;
        if (!a_.p.get(at, &h) || !sound(h, MAX_STRING))
            return false;
        std::u16string text(static_cast<size_t>(h.num), u'\0');
        if (h.num && !a_.p.read(h.data, text.data(), text.size() * 2))
            return false;
        if (!text.empty() && !text.back())
            text.pop_back();
        *out = narrow(text);
        return true;
    }

    const Access &a_;
    size_t values_ = 0;
    bool over_ = false;
};

Status does_not_read(std::string_view what, const Reader &r)
{
    return r.over() ? Status::refused(std::string(what) + " has too many values for one answer; ask for a part of it")
                    : Status::failed(std::string(what) + " does not read");
}

// ---- JSON to values

// The FName of a text the game already has: its index in the pool and its number ("Car_3" is Car and 4).
bool name_of(const Access &a, std::string_view text, uint32_t out[2])
{
    static auto *found = new std::unordered_map<std::string, uint32_t>;
    uint32_t number = 0;
    const auto bar = text.rfind('_');
    if (bar != std::string_view::npos && bar > 0 && bar + 1 < text.size() && text.size() - bar <= 10) {
        const auto digits = text.substr(bar + 1);
        const bool all = std::all_of(digits.begin(), digits.end(), [](char c) { return c >= '0' && c <= '9'; });
        if (all && (digits.size() == 1 || digits[0] != '0')) {
            for (char c : digits)
                number = number * 10 + static_cast<uint32_t>(c - '0');
            number++;
            text = text.substr(0, bar);
        }
    }
    auto it = found->find(std::string(text));
    if (it == found->end()) {
        const auto index = a.r.find_name(text);
        if (!index)
            return false;
        it = found->emplace(std::string(text), *index).first;
    }
    out[0] = it->second;
    out[1] = number;
    return true;
}

// The number of one of the enum's values, given by its number or its name; nullopt when the enum has no such value.
std::optional<int64_t> enum_value(const Access &a, uintptr_t enumeration, const json::Value &v)
{
    ArrayHead h;
    if (!a.p.get(enumeration + ue::ENUM_NAMES, &h) || !h.num || !sound(h, MAX_ENUM))
        return std::nullopt;
    std::vector<uint8_t> raw(static_cast<size_t>(h.num) * ENUM_ENTRY);
    if (!a.p.read(h.data, raw.data(), raw.size()))
        return std::nullopt;
    for (size_t i = 0; i < raw.size(); i += ENUM_ENTRY) {
        const auto value = from<int64_t>(raw.data() + i + 8);
        if (v.is_int() && v.as_int() == value)
            return value;
        if (v.is_string()) {
            const std::string name = a.r.name(from<uint32_t>(raw.data() + i), from<uint32_t>(raw.data() + i + 4));
            const auto colons = name.rfind("::");
            if (!name.empty() &&
                (name == v.as_string() || (colons != std::string::npos && name.substr(colons + 2) == v.as_string())))
                return value;
        }
    }
    return std::nullopt;
}

struct Heap {
    uintptr_t malloc = 0, free = 0;
    bool ok() const { return malloc && free; }
};

Heap heap() { return {live().row("ue.fmemory_malloc"), live().row("ue.fmemory_free")}; }

void game_free(const Access &a, uintptr_t at)
{
    uintptr_t ret = 0;
    if (const Heap h = heap(); at && h.ok())
        a.p.call(h.free, at, 0, 0, &ret);
}

// A block of the game's own heap with these bytes, for what the game may free or grow.
Status game_block(const Access &a, const void *bytes, size_t n, uintptr_t *out)
{
    const Heap h = heap();
    if (!h.ok())
        return Status::unavailable(h.malloc ? "ue.fmemory_free" : "ue.fmemory_malloc");
    uintptr_t at = 0;
    if (!a.p.call(h.malloc, n, 16, 0, &at) || !at)
        return Status::failed("the game's heap gave no memory");
    if (!a.p.write(at, bytes, n)) {
        game_free(a, at);
        return Status::failed("the game's heap does not take the bytes");
    }
    *out = at;
    return Status::good();
}

// Writes JSON into memory of the core's own, laid out as the property is. Strings and arrays go on the game's heap.
class Writer {
public:
    explicit Writer(const Access &a) : a_(a) {}

    Status put(const Field &f, const json::Value &v, uint8_t *to) const
    {
        if (f.dim == 1)
            return one(f, v, to);
        const auto *list = v.if_array();
        if (!list || list->size() > f.dim)
            return no(f, "takes a list of at most " + std::to_string(f.dim));
        for (size_t i = 0; i < list->size(); i++)
            if (Status s = one(f, (*list)[i], to + i * f.size); !s.ok())
                return s;
        return Status::good();
    }

    Status one(const Field &f, const json::Value &v, uint8_t *to) const
    {
        switch (f.kind) {
        case Kind::integer:
        case Kind::natural:
            return whole_number(f, v, to);
        case Kind::real:
            return real(f, v, to);
        case Kind::enumeration: {
            if (!f.inner)
                return whole_number(f, v, to);
            const auto value = enum_value(a_, f.inner, v);
            if (!value)
                return no(f, "takes the name or the number of a value of " + a_.r.object_name(f.inner));
            return whole_number(f, *value, to);
        }
        case Kind::boolean:
            if (!v.is_bool())
                return no(f, "takes true or false");
            to[f.byte] = static_cast<uint8_t>((to[f.byte] & ~f.field_mask) | (v.as_bool() ? f.byte_mask : 0));
            return Status::good();
        case Kind::name: {
            uint32_t n[2] = {};
            if (!v.is_string() || !name_of(a_, v.as_string(), n))
                return no(f, "takes a name the game has");
            std::memcpy(to, n, sizeof n);
            return Status::good();
        }
        case Kind::string: {
            std::u16string text;
            if (!v.is_string() || !widen(v.as_string(), &text) || text.size() >= static_cast<size_t>(MAX_STRING))
                return no(f, "takes a text");
            ArrayHead h;
            if (!text.empty()) {
                h.num = h.max = static_cast<int32_t>(text.size()) + 1;
                if (Status s = game_block(a_, text.c_str(), static_cast<size_t>(h.num) * 2, &h.data); !s.ok())
                    return s;
            }
            std::memcpy(to, &h, sizeof h);
            return Status::good();
        }
        case Kind::object: {
            Head h;
            if (!v.is_null() && !v.is_int())
                return no(f, "takes an object");
            if (const auto handle = static_cast<SwoftyF1mObject>(v.as_int()); handle) {
                if (Status s = object_of(a_, handle, &h); !s.ok())
                    return s;
                if (!a_.r.is_subclass(h.cls, f.inner))
                    return no(f, "takes a " + a_.r.object_name(f.inner) + ", not a " + a_.r.object_name(h.cls));
            }
            std::memcpy(to, &h.at, sizeof h.at);
            return Status::good();
        }
        case Kind::structure: {
            const auto *o = v.if_object();
            if (!o)
                return no(f, "takes an object with its members");
            for (const auto &[key, value] : *o) {
                const std::string_view name = key;
                const auto m =
                    std::find_if(f.members->begin(), f.members->end(), [&](const Field *x) { return x->name == name; });
                if (m == f.members->end())
                    return no(f, "has no member " + quoted(name));
                if (Status s = put(**m, value, to + (*m)->offset); !s.ok())
                    return s;
            }
            return Status::good();
        }
        case Kind::array: {
            const auto *list = v.if_array();
            if (!list || list->size() > MAX_PARAMS || list->size() * f.element->size > (1u << 24))
                return no(f, "takes a list");
            if (list->empty())
                return Status::good();
            std::vector<uint8_t> block(list->size() * f.element->size, 0);
            Status s = Status::good();
            for (size_t i = 0; s.ok() && i < list->size(); i++)
                s = one(*f.element, (*list)[i], block.data() + i * f.element->size);
            ArrayHead h;
            if (s.ok())
                s = game_block(a_, block.data(), block.size(), &h.data);
            if (!s.ok()) {
                for (size_t i = 0; i < list->size(); i++)
                    release(*f.element, block.data() + i * f.element->size);
                return s;
            }
            h.num = h.max = static_cast<int32_t>(list->size());
            std::memcpy(to, &h, sizeof h);
            return Status::good();
        }
        default:
            return no(f, "is a " + f.type + ", which can't be written");
        }
    }

    // Gives the game's heap back what a value in memory of the core's own holds of it: strings and arrays, and those in
    // them. What it does not know stays allocated.
    void release(const Field &f, const uint8_t *at, int depth = 0) const
    {
        if (depth > MAX_DEPTH)
            return;
        if (f.kind == Kind::structure) {
            for (const Field *m : *f.members)
                for (uint32_t i = 0; i < m->dim; i++)
                    release(*m, at + m->offset + static_cast<size_t>(i) * m->size, depth + 1);
            return;
        }
        if (f.kind != Kind::string && f.kind != Kind::array)
            return;
        const auto h = from<ArrayHead>(at);
        if (!h.data || h.max <= 0 || h.num < 0 || h.num > h.max)
            return;
        if (f.kind == Kind::array && owns(*f.element)) {
            std::vector<uint8_t> e(f.element->size);
            for (int32_t i = 0; i < h.num; i++)
                if (a_.p.read(h.data + static_cast<uintptr_t>(i) * e.size(), e.data(), e.size()))
                    release(*f.element, e.data(), depth + 1);
        }
        game_free(a_, h.data);
    }

private:
    static bool owns(const Field &f) { return f.kind == Kind::string || f.kind == Kind::array || f.kind == Kind::structure; }

    static Status no(const Field &f, const std::string &why) { return Status::refused(f.name + " " + why); }

    static Status whole_number(const Field &f, const json::Value &v, uint8_t *to)
    {
        int64_t n = v.as_int();
        if (v.is_double()) {
            const double d = v.as_double();
            if (!(d >= -9007199254740992.0 && d <= 9007199254740992.0) || std::floor(d) != d)
                return no(f, "takes a whole number");
            n = static_cast<int64_t>(d);
        } else if (!v.is_int()) {
            return no(f, "takes a whole number");
        }
        const int bits = static_cast<int>(f.size) * 8;
        const bool negative = f.kind == Kind::integer;
        const int64_t top = bits == 64 ? std::numeric_limits<int64_t>::max() : (1ll << (negative ? bits - 1 : bits)) - 1;
        const int64_t low = !negative ? 0 : bits == 64 ? std::numeric_limits<int64_t>::min() : -top - 1;
        if (n < low || n > top)
            return no(f, "takes " + std::to_string(low) + " to " + std::to_string(top));
        std::memcpy(to, &n, f.size);
        return Status::good();
    }

    static Status real(const Field &f, const json::Value &v, uint8_t *to)
    {
        const double d = v.as_double();
        if (!v.is_number() || !std::isfinite(d) ||
            (f.size == 4 && std::fabs(d) > static_cast<double>(std::numeric_limits<float>::max())))
            return no(f, "takes a number");
        if (f.size == 4) {
            const auto n = static_cast<float>(d);
            std::memcpy(to, &n, sizeof n);
        } else {
            std::memcpy(to, &d, sizeof d);
        }
        return Status::good();
    }

    const Access &a_;
};

// ---- a property by its path

struct Place {
    const Field *field = nullptr;
    uintptr_t at = 0;
    // One element, of a list or a property of several.
    bool single = false;
};

Status place_of(const Access &a, Layout &layout, const Head &obj, std::string_view path, Place *out)
{
    const std::string whole = quoted(path);
    uintptr_t structure = obj.cls, base = obj.at;
    Place at;
    while (true) {
        const size_t end = path.find_first_of(".[");
        const std::string_view name = path.substr(0, end);
        path.remove_prefix(end == std::string_view::npos ? path.size() : end);
        if (name.empty())
            return Status::refused(whole + " is no property path");
        const auto prop = a.r.find_property(structure, name);
        if (!prop)
            return Status::refused(a.r.object_name(structure) + " has no property " + quoted(name));
        const Field *f = layout.field(prop->field);
        if (!layout.ok())
            return Status::failed(std::string(name) + " is not laid out as a " + (f->type.empty() ? "property" : f->type) +
                                  " is");
        at = {f, base + f->offset, f->dim == 1};
        while (path.starts_with('[')) {
            const size_t close = path.find(']');
            const std::string_view digits = path.substr(1, close == std::string_view::npos ? 0 : close - 1);
            uint32_t n = 0;
            if (digits.empty() || digits.size() > 8 ||
                !std::all_of(digits.begin(), digits.end(), [](char c) { return c >= '0' && c <= '9'; }))
                return Status::refused(whole + " is no property path");
            for (char c : digits)
                n = n * 10 + static_cast<uint32_t>(c - '0');
            path.remove_prefix(close + 1);
            uint32_t count = at.field->dim;
            uintptr_t first = at.at;
            const Field *element = at.field;
            if (at.single) {
                ArrayHead h;
                if (at.field->kind != Kind::array)
                    return Status::refused(std::string(name) + " is no array");
                if (!a.p.get(at.at, &h) || !sound(h, std::numeric_limits<int32_t>::max()))
                    return Status::failed(std::string(name) + " does not read");
                count = static_cast<uint32_t>(h.num);
                first = h.data;
                element = at.field->element;
            }
            if (n >= count)
                return Status::refused(std::string(name) + " has " + std::to_string(count) + " elements");
            at = {element, first + static_cast<uintptr_t>(n) * element->size, true};
        }
        if (path.empty())
            break;
        if (!path.starts_with('.'))
            return Status::refused(whole + " is no property path");
        path.remove_prefix(1);
        if (at.field->kind == Kind::object)
            return Status::refused(std::string(name) + " is another object: get it, then its own properties");
        if (at.field->kind != Kind::structure || !at.single)
            return Status::refused(std::string(name) + " is no struct");
        structure = at.field->inner;
        base = at.at;
    }
    *out = at;
    return Status::good();
}

// ---- functions

// A function's parameters, in their order.
struct Signature {
    explicit Signature(const Access &a) : layout(a) {}
    Layout layout;
    std::vector<const Field *> params;
    const Field *result = nullptr;
    uint32_t size = 0;
};

Status read_signature(const Access &a, uintptr_t function, Signature *out)
{
    for (const Field *f : *out->layout.members(function, 0, false)) {
        if (!(f->flags & PARM))
            continue;
        out->params.push_back(f);
        out->size = std::max(out->size, f->offset + f->whole());
        if (f->flags & RETURN_PARM)
            out->result = f;
    }
    return out->layout.ok() ? Status::good() : Status::failed("the parameters of " + a.r.object_name(function) + " do not read");
}

// The block ProcessEvent gets: what the function says of it has to be what its properties say.
Status check_block(const Access &a, uintptr_t function, Signature *s)
{
    uint8_t count = 0;
    uint16_t size = 0, result = 0;
    uint32_t frame = 0;
    if (!a.p.get(function + ue::FUNC_NUM_PARMS, &count) || !a.p.get(function + ue::FUNC_PARMS_SIZE, &size) ||
        !a.p.get(function + ue::FUNC_RETURN_OFFSET, &result) || !a.p.get(function + ue::STRUCT_PROPS_SIZE, &frame) ||
        count != s->params.size() || size != s->size || result != (s->result ? s->result->offset : 0xffffu) || frame < size ||
        frame > MAX_PARAMS)
        return Status::failed("the parameter block of " + a.r.object_name(function) + " is not what its properties say");
    s->size = frame;
    return Status::good();
}

// The function of this name a class has, its own before its parents'; 0 for none. Function objects are found in the
// object array, once for a class and a name.
uintptr_t function_of(const Access &a, uintptr_t cls, std::string_view name)
{
    static auto *found = new std::map<std::pair<uintptr_t, std::string>, Head>;
    const auto key = std::pair(cls, std::string(name));
    if (auto it = found->find(key); it != found->end()) {
        Head now;
        const Head &was = it->second;
        if (head_at(a, was.slot, &now) && now.at == was.at && now.cls == was.cls && now.outer == was.outer &&
            now.name[0] == was.name[0] && now.name[1] == was.name[1] && alive(now) && a.r.is_subclass(cls, now.outer))
            return now.at;
        found->erase(it);
    }
    std::vector<uintptr_t> chain;
    for (uintptr_t c = cls; c && chain.size() < static_cast<size_t>(ue::MAX_CHAIN); c = a.r.super_of(c))
        chain.push_back(c);
    std::map<uintptr_t, bool> functions;
    Head best;
    size_t depth = chain.size();
    each_object(a, [&](const Head &h) {
        auto [it, fresh] = functions.try_emplace(h.cls, false);
        if (fresh)
            it->second = a.r.object_name(h.cls) == "Function";
        if (!it->second || !ready(h))
            return true;
        const auto at = static_cast<size_t>(std::find(chain.begin(), chain.end(), h.outer) - chain.begin());
        if (at < depth && a.r.name(h.name[0], h.name[1]) == name) {
            depth = at;
            best = h;
        }
        return depth != 0;
    });
    if (best.at)
        found->emplace(key, best);
    return best.at;
}

// The name of a parameter, or of a member of one, that a zeroed block or the JSON can't stand for; "" when there is none.
std::string unknown_part(const Field &f, std::set<const Members *> &seen)
{
    if (f.kind == Kind::other)
        return f.name + " is a " + f.type;
    if (f.kind == Kind::array)
        return unknown_part(*f.element, seen);
    if (f.kind == Kind::structure && seen.insert(f.members).second)
        for (const Field *m : *f.members)
            if (std::string bad = unknown_part(*m, seen); !bad.empty())
                return bad;
    return {};
}

Status call(const Access &a, const Head &obj, std::string_view name, std::string_view args, std::string *out)
{
    json::Error err;
    const json::Value given = args.empty() ? json::Value(json::Object()) : json::parse(args, &err);
    if (!err.ok() || (!given.is_object() && !given.is_null()))
        return Status::refused("the arguments are not a JSON object");
    const uintptr_t process_event = live().row("ue.process_event");
    if (!process_event)
        return Status::unavailable("ue.process_event");
    const uintptr_t function = function_of(a, obj.cls, name);
    if (!function)
        return Status::refused(a.r.object_name(obj.cls) + " has no function " + quoted(name));
    Signature sig(a);
    if (Status s = read_signature(a, function, &sig); !s.ok())
        return s;
    if (Status s = check_block(a, function, &sig); !s.ok())
        return s;
    std::set<const Members *> seen;
    for (const Field *f : sig.params)
        if (std::string bad = unknown_part(*f, seen); !bad.empty())
            return Status::refused(std::string(name) + " can't be called: " + bad);

    std::vector<std::max_align_t> block(sig.size / sizeof(std::max_align_t) + 1, std::max_align_t{});
    std::memset(block.data(), 0, block.size() * sizeof block[0]);
    auto *params = reinterpret_cast<uint8_t *>(block.data());
    const Writer writer(a);
    auto release = [&] {
        for (const Field *f : sig.params)
            for (uint32_t i = 0; i < f->dim; i++)
                writer.release(*f, params + f->offset + static_cast<size_t>(i) * f->size);
    };
    if (const auto *o = given.if_object())
        for (const auto &[key, value] : *o) {
            const std::string_view arg = key;
            const auto f = std::find_if(sig.params.begin(), sig.params.end(),
                                        [&](const Field *x) { return x->name == arg && x != sig.result; });
            Status s = f == sig.params.end() ? Status::refused(std::string(name) + " has no parameter " + quoted(arg))
                                             : writer.put(**f, value, params + (*f)->offset);
            if (!s.ok()) {
                release();
                return s;
            }
        }
    uintptr_t ret = 0;
    if (!a.p.call(process_event, obj.at, function, reinterpret_cast<uintptr_t>(params), &ret))
        return Status::failed(std::string(name) + " faulted in the game");

    json::Object results;
    Reader reader(a);
    for (const Field *f : sig.params)
        if (f == sig.result || ((f->flags & OUT_PARM) && !(f->flags & CONST_PARM))) {
            json::Value v;
            reader.read(*f, reinterpret_cast<uintptr_t>(params) + f->offset, false, &v);
            results[f->name] = std::move(v);
        }
    release();
    if (reader.over())
        return Status::failed(std::string(name) + " ran, and its results have too many values for one answer");
    *out = json::dump(json::Value(std::move(results)));
    return Status::good();
}

// ---- hooks around ProcessEvent

struct FunctionHook {
    uint32_t token = 0;
    const Plugin *plugin = nullptr;
    SwoftyF1mFunctionFn pre = nullptr, post = nullptr;
    void *user = nullptr;
    int32_t priority = 0;
    std::atomic<bool> dead{false};
    std::atomic<int> running{0};
};

using HookList = std::vector<std::shared_ptr<FunctionHook>>;

// A function with hooks, now or before. It is never freed, and a native function's object is never unloaded.
struct Target {
    std::string path;
    std::unique_ptr<Signature> signature;
    // Under g_hooks_m.
    HookList hooks;
    std::atomic<uint32_t> count{0};
};

// Every function with hooks by its address, for the detour: open addressing with room to spare, entries only ever added.
struct Slot {
    std::atomic<uintptr_t> function{0};
    Target *target = nullptr;
};
constexpr size_t SLOTS = 1024, MAX_TARGETS = SLOTS / 4;
Slot g_slots[SLOTS];
size_t g_targets = 0;
std::mutex g_hooks_m;
uint32_t g_next_token = 1;

using ProcessEventFn = void (*)(uintptr_t, uintptr_t, uintptr_t);
// Set before the hook goes in, and never again.
void *g_process_event = nullptr;
bool g_attached = false;

size_t slot_of(uintptr_t function) { return static_cast<size_t>((function >> 4) * 0x9e3779b97f4a7c15ull >> 54); }
static_assert(SLOTS == 1u << 10);

Target *target_of(uintptr_t function)
{
    for (size_t i = slot_of(function);; i = (i + 1) % SLOTS) {
        const uintptr_t at = g_slots[i].function.load(std::memory_order_acquire);
        if (at == function)
            return g_slots[i].target;
        if (!at)
            return nullptr;
    }
}

// Takes the hook out: no handler of it starts after this.
void take_out(Target &t, const std::shared_ptr<FunctionHook> &h)
{
    std::lock_guard<std::mutex> lock(g_hooks_m);
    h->dead = true;
    if (std::erase(t.hooks, h))
        t.count--;
}

// Handlers run on the game thread only, so there the ones still running are the caller's own callers.
void wait_out(const FunctionHook &h)
{
    if (live().on_game_thread())
        return;
    while (h.running)
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
}

int run_handler(Target &t, const std::shared_ptr<FunctionHook> &h, SwoftyF1mFunctionFn fn, SwoftyF1mObject self,
                const std::string &args)
{
    int answer = 1;
    h->running++;
    if (!h->dead) {
        const Frame frame{t_frame, h.get(), h->plugin};
        t_frame = &frame;
        const bool ok = live().platform()->run_guarded([&] { answer = fn(self, args.c_str(), h->user); });
        t_frame = frame.under;
        if (!ok) {
            answer = 1;
            take_out(t, h);
            log().line("plugin %s: its hook on %s faulted; the hook is out", h->plugin->file.c_str(), t.path.c_str());
        }
    }
    h->running--;
    return answer;
}

std::string args_json(const Access &a, const Signature &s, uintptr_t params, bool result)
{
    json::Object o;
    Reader reader(a);
    for (const Field *f : s.params) {
        if (f == s.result && !result)
            continue;
        json::Value v;
        reader.read(*f, params + f->offset, false, &v);
        o[f->name] = std::move(v);
    }
    return json::dump(json::Value(std::move(o)));
}

__attribute__((noinline)) void hooked(Target &t, uintptr_t obj, uintptr_t function, uintptr_t params)
{
    const auto original = reinterpret_cast<ProcessEventFn>(g_process_event);
    Platform *p = live().platform();
    const uintptr_t objects = live().row("ue.guobjectarray"), names = live().row("ue.name_pool");
    if (!p || !objects || !names || !live().on_game_thread())
        return original(obj, function, params);
    HookList hooks;
    {
        std::lock_guard<std::mutex> lock(g_hooks_m);
        hooks = t.hooks;
    }
    // A handler that reaches the function again is not called for that one.
    std::erase_if(hooks, [](const auto &h) {
        for (const Frame *f = t_frame; f; f = f->under)
            if (f->hook == h.get())
                return true;
        return false;
    });
    if (hooks.empty())
        return original(obj, function, params);
    const Access a{*p, objects, Reflection(*p, objects, names)};
    const SwoftyF1mObject self = handle_at(a, obj);
    if (std::any_of(hooks.begin(), hooks.end(), [](const auto &h) { return h->pre; })) {
        const std::string args = args_json(a, *t.signature, params, false);
        for (const auto &h : hooks)
            if (h->pre && !run_handler(t, h, h->pre, self, args))
                return;
    }
    original(obj, function, params);
    if (std::any_of(hooks.begin(), hooks.end(), [](const auto &h) { return h->post; })) {
        const std::string args = args_json(a, *t.signature, params, true);
        for (const auto &h : hooks)
            if (h->post)
                run_handler(t, h, h->post, self, args);
    }
}

// The game calls this thousands of times a frame, on several threads.
void on_process_event(uintptr_t obj, uintptr_t function, uintptr_t params)
{
    Target *t = target_of(function);
    if (t && t->count.load(std::memory_order_relaxed)) [[unlikely]]
        return hooked(*t, obj, function, params);
    reinterpret_cast<ProcessEventFn>(g_process_event)(obj, function, params);
}

// "/Script/<Package>.<Class>:<Function>" to its function; 0 for none.
Status native_function(const Access &a, std::string_view path, uintptr_t *out)
{
    const size_t colon = path.rfind(':'), dot = path.rfind('.', colon);
    if (!path.starts_with("/Script/") || colon == std::string_view::npos || dot == std::string_view::npos || dot < 9 ||
        dot + 1 >= colon || colon + 1 >= path.size())
        return Status::refused(quoted(path) + " is not /Script/<Package>.<Class>:<Function>");
    const std::string package(path.substr(0, dot)), cls(path.substr(dot + 1, colon - dot - 1)), name(path.substr(colon + 1));
    std::map<uintptr_t, bool> functions, owners;
    each_object(a, [&](const Head &h) {
        auto [f, new_class] = functions.try_emplace(h.cls, false);
        if (new_class)
            f->second = a.r.object_name(h.cls) == "Function";
        if (!f->second || !ready(h))
            return true;
        auto [o, new_owner] = owners.try_emplace(h.outer, false);
        if (new_owner)
            o->second = a.r.object_name(h.outer) == cls && a.r.object_name(a.r.outer_of(h.outer)) == package;
        if (!o->second || a.r.name(h.name[0], h.name[1]) != name)
            return true;
        *out = h.at;
        return false;
    });
    return *out ? Status::good() : Status::refused("the game has no function " + quoted(path));
}

Status attach(Platform &p)
{
    if (g_attached)
        return Status::good();
    const auto row = live().found("ue.process_event");
    if (!row || !row->why.empty())
        return Status::unavailable("ue.process_event");
    if (std::string why = p.attach(row->address, reinterpret_cast<void *>(&on_process_event), &g_process_event, row->thunk);
        !why.empty())
        return Status::unavailable("hook UObject::ProcessEvent: " + why);
    g_attached = true;
    log().line("hook UObject::ProcessEvent: in (ue.hook)");
    return Status::good();
}

// ---- the entries

SwoftyF1mStatus ue_find(const char *cls, const char *name, SwoftyF1mObject *out)
{
    const Plugin *from = CALLER;
    std::optional<Access> a;
    if (out)
        *out = 0;
    if (Status s = enter(from, &a); !s.ok())
        return to_c(s);
    if (!cls || !*cls || !out)
        return to_c(Status::refused("find needs a class and a place for the object"));
    // 2: the class itself, 1: one that derives from it.
    std::map<uintptr_t, int> classes;
    Head best;
    int rank = 0;
    each_object(*a, [&](const Head &h) {
        auto [it, fresh] = classes.try_emplace(h.cls, 0);
        if (fresh)
            it->second = a->r.object_name(h.cls) == cls ? 2 : a->r.derives_from(h.cls, cls) ? 1 : 0;
        if (it->second <= rank || !ready(h) || (name ? a->r.name(h.name[0], h.name[1]) != name : is_template(*a, h)))
            return true;
        rank = it->second;
        best = h;
        return rank != 2;
    });
    if (rank)
        *out = handle_of(best);
    return to_c(*out ? Status::good()
                     : Status::failed("the game has no " + std::string(cls) +
                                      (name ? " named " + std::string(name) : std::string()) + " now"));
}

SwoftyF1mStatus ue_all(const char *cls, SwoftyF1mObject *out, size_t cap, size_t *count)
{
    const Plugin *from = CALLER;
    std::optional<Access> a;
    if (count)
        *count = 0;
    if (Status s = enter(from, &a); !s.ok())
        return to_c(s);
    if (!cls || !*cls || (cap && !out))
        return to_c(Status::refused("all needs a class and a place for the objects"));
    std::map<uintptr_t, bool> classes;
    size_t n = 0;
    each_object(*a, [&](const Head &h) {
        auto [it, fresh] = classes.try_emplace(h.cls, false);
        if (fresh)
            it->second = a->r.derives_from(h.cls, cls);
        if (!it->second || !ready(h) || is_template(*a, h))
            return true;
        if (n < cap)
            out[n] = handle_of(h);
        n++;
        return true;
    });
    if (count)
        *count = n;
    return to_c(Status::good());
}

SwoftyF1mStatus ue_path(SwoftyF1mObject obj, char *out, size_t cap, size_t *len)
{
    const Plugin *from = CALLER;
    std::optional<Access> a;
    Head h;
    Status s = enter(from, &a);
    if (s.ok())
        s = object_of(*a, obj, &h);
    return give(s, s.ok() ? path_of(a->r, h.at) : std::string(), out, cap, len);
}

SwoftyF1mStatus ue_get(SwoftyF1mObject obj, const char *property, char *to, size_t cap, size_t *len)
{
    const Plugin *from = CALLER;
    std::optional<Access> a;
    Head h;
    Status s = enter(from, &a);
    if (s.ok())
        s = object_of(*a, obj, &h);
    if (!s.ok())
        return give(s, {}, to, cap, len);
    Layout layout(*a);
    Place at;
    std::string text;
    s = place_of(*a, layout, h, property ? property : "", &at);
    if (s.ok()) {
        Reader reader(*a);
        json::Value v;
        if (!reader.read(*at.field, at.at, at.single, &v) || reader.over())
            s = does_not_read(property, reader);
        else
            text = json::dump(v);
    }
    return give(s, text, to, cap, len);
}

Status set(const Access &a, const Head &h, std::string_view property, std::string_view text)
{
    json::Error err;
    const json::Value v = json::parse(text, &err);
    if (!err.ok())
        return Status::refused("the value is not JSON: " + err.message);
    Layout layout(a);
    Place at;
    if (Status s = place_of(a, layout, h, property, &at); !s.ok())
        return s;
    const Field &f = *at.field;
    if (!at.single || f.kind == Kind::structure || f.kind == Kind::array)
        return Status::refused(std::string(property) + " holds more than one value: set one of them");
    if (f.size > STRING_SIZE)
        return Status::refused(std::string(property) + " is a " + f.type + ", which can't be written");
    // The collector never looks for references in the objects before its first one, nor in a cluster's.
    const auto first = a.r.first_gc_index();
    if (f.kind == Kind::object && !v.is_null() && v.as_int(1) && (!first || h.slot < *first || h.cluster))
        return Status::refused("the garbage collector does not follow the objects " + a.r.object_name(h.at) + " holds");
    uint8_t was[STRING_SIZE] = {}, now[STRING_SIZE] = {};
    if (!a.p.read(at.at, was, f.size))
        return Status::failed(std::string(property) + " does not read");
    std::memcpy(now, was, sizeof now);
    const Writer writer(a);
    if (Status s = writer.one(f, v, now); !s.ok())
        return s;
    // Another thread may write the other bits of a bool's field, so only its own byte goes in.
    const bool in = f.kind == Kind::boolean ? a.p.write(at.at + f.byte, now + f.byte, 1) : a.p.write(at.at, now, f.size);
    if (f.kind == Kind::string)
        writer.release(f, in ? was : now);
    return in ? Status::good() : Status::failed(std::string(property) + " does not take a write");
}

SwoftyF1mStatus ue_set(SwoftyF1mObject obj, const char *property, const char *text)
{
    const Plugin *from = CALLER;
    std::optional<Access> a;
    Head h;
    Status s = enter(from, &a, "ue.set");
    if (s.ok())
        s = object_of(*a, obj, &h);
    if (s.ok())
        s = set(*a, h, property ? property : "", text ? text : "");
    return to_c(s);
}

SwoftyF1mStatus ue_call(SwoftyF1mObject obj, const char *function, const char *args, char *result, size_t cap, size_t *len)
{
    const Plugin *from = CALLER;
    std::optional<Access> a;
    Head h;
    std::string out;
    Status s = enter(from, &a, "ue.call");
    if (s.ok())
        s = object_of(*a, obj, &h);
    if (s.ok())
        s = call(*a, h, function ? function : "", args ? args : "", &out);
    if (!s.ok())
        return give(s, {}, result, cap, len);
    if (len)
        *len = out.size();
    if (!result)
        return to_c(s);
    if (cap > out.size())
        return give(s, out, result, cap, len);
    if (cap)
        result[0] = 0;
    return to_c(Status::failed("the function ran, and its result needs " + std::to_string(out.size() + 1) + " bytes"));
}

SwoftyF1mStatus ue_hook(const char *function, SwoftyF1mFunctionFn pre, SwoftyF1mFunctionFn post, void *user, int32_t priority,
                        uint32_t *token)
{
    const Plugin *from = CALLER;
    std::optional<Access> a;
    if (token)
        *token = 0;
    if (Status s = enter(from, &a, "ue.hook"); !s.ok())
        return to_c(s);
    if ((!pre && !post) || !token)
        return to_c(Status::refused("a hook needs a pre or a post function and a place for its token"));
    uintptr_t at = 0;
    if (Status s = native_function(*a, function ? function : "", &at); !s.ok())
        return to_c(s);
    Target *t = target_of(at);
    if (!t) {
        if (g_targets >= MAX_TARGETS)
            return to_c(Status::refused("hooks are on " + std::to_string(MAX_TARGETS) + " functions, the most there may be"));
        auto fresh = std::make_unique<Target>();
        fresh->path = function;
        fresh->signature = std::make_unique<Signature>(*a);
        if (Status s = read_signature(*a, at, fresh->signature.get()); !s.ok())
            return to_c(s);
        if (Status s = attach(a->p); !s.ok())
            return to_c(s);
        t = fresh.release();
        size_t i = slot_of(at);
        while (g_slots[i].function.load(std::memory_order_relaxed))
            i = (i + 1) % SLOTS;
        g_slots[i].target = t;
        g_slots[i].function.store(at, std::memory_order_release);
        g_targets++;
    }
    auto h = std::make_shared<FunctionHook>();
    h->plugin = from;
    h->pre = pre;
    h->post = post;
    h->user = user;
    h->priority = priority;
    std::lock_guard<std::mutex> lock(g_hooks_m);
    h->token = g_next_token++;
    // Plugins load in the order of their files.
    const auto after = std::find_if(t->hooks.begin(), t->hooks.end(), [&](const auto &o) {
        return o->priority != priority ? o->priority < priority : o->plugin->file > from->file;
    });
    t->hooks.insert(after, h);
    t->count++;
    *token = h->token;
    return to_c(Status::good());
}

// Takes out the hooks `mine` claims and waits for the ones that run. How many there were.
size_t take_out_where(const std::function<bool(const FunctionHook &)> &mine)
{
    HookList out;
    {
        std::lock_guard<std::mutex> lock(g_hooks_m);
        for (auto &s : g_slots) {
            if (!s.function.load(std::memory_order_acquire))
                continue;
            Target &t = *s.target;
            std::erase_if(t.hooks, [&](const auto &h) {
                if (!mine(*h))
                    return false;
                h->dead = true;
                t.count--;
                out.push_back(h);
                return true;
            });
        }
    }
    for (const auto &h : out)
        wait_out(*h);
    return out.size();
}

SwoftyF1mStatus ue_unhook(uint32_t token)
{
    const Plugin *from = CALLER;
    if (!from && t_frame)
        from = t_frame->plugin;
    if (!from)
        return to_c(Status::refused("the call does not come from a plugin the core loaded"));
    const size_t n = take_out_where([&](const FunctionHook &h) { return h.token == token && h.plugin->addon == from->addon; });
    return to_c(n ? Status::good() : Status::refused("the addon has no hook with that token"));
}

SwoftyF1mStatus ue_property(SwoftyF1mObject obj, const char *property, void **at, uint32_t *size, char *type, size_t type_cap)
{
    const Plugin *from = CALLER;
    std::optional<Access> a;
    Head h;
    if (at)
        *at = nullptr;
    if (size)
        *size = 0;
    if (type && type_cap)
        type[0] = 0;
    Status s = enter(from, &a, "ue.property");
    if (s.ok())
        s = object_of(*a, obj, &h);
    if (!s.ok())
        return to_c(s);
    Layout layout(*a);
    Place place;
    if (s = place_of(*a, layout, h, property ? property : "", &place); !s.ok())
        return to_c(s);
    const Field &f = *place.field;
    if (type && type_cap <= f.type.size())
        return to_c(Status::refused("the type's name needs " + std::to_string(f.type.size() + 1) + " bytes"));
    if (type)
        std::memcpy(type, f.type.c_str(), f.type.size() + 1);
    if (at)
        *at = reinterpret_cast<void *>(place.at);
    if (size)
        *size = place.single ? f.size : f.whole();
    return to_c(Status::good());
}

const SwoftyF1mUe UE = {
    sizeof(SwoftyF1mUe), SWOFTY_F1M_UE_VERSION, ue_find, ue_all, ue_path, ue_get, ue_set, ue_call, ue_hook, ue_unhook,
    ue_property};

} // namespace

const SwoftyF1mUe *ue_table() { return &UE; }

void ue_drop(const Plugin *plugin)
{
    if (const size_t n = take_out_where([&](const FunctionHook &h) { return h.plugin == plugin; }))
        log().line("plugin %s: took out its %zu function hooks", plugin->file.c_str(), n);
}

} // namespace f1m
