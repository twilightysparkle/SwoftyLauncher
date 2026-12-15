#include "ue.hpp"

namespace f1m {

std::string Reflection::name(uint32_t index, uint32_t number) const
{
    uint32_t block = index >> 16, offset = (index & 0xffff) * ue::ENTRY_STRIDE;
    if (block >= ue::MAX_BLOCKS)
        return {};
    uintptr_t base = 0;
    uint16_t header = 0;
    if (!p_.get(names_ + ue::POOL_BLOCKS + block * 8, &base) || !base || !p_.get(base + offset, &header))
        return {};
    size_t len = header >> 6;
    bool wide = header & 1;
    if (!len || offset + 2 + len * (wide ? 2 : 1) > ue::BLOCK_BYTES)
        return {};
    std::string out;
    if (wide) {
        std::u16string w(len, u'\0');
        if (!p_.read(base + offset + 2, w.data(), len * 2))
            return {};
        for (char16_t c : w)
            out.push_back(c < 0x80 ? static_cast<char>(c) : '?');
    } else {
        out.resize(len);
        if (!p_.read(base + offset + 2, out.data(), len))
            return {};
    }
    if (number)
        out += "_" + std::to_string(number - 1);
    return out;
}

std::string Reflection::object_name(uintptr_t obj) const
{
    uint32_t fname[2];
    return obj && p_.read(obj + ue::OBJ_NAME, fname, sizeof fname) ? name(fname[0], fname[1]) : std::string();
}

std::string Reflection::class_name(uintptr_t obj) const
{
    uintptr_t cls = 0;
    return obj && p_.get(obj + ue::OBJ_CLASS, &cls) && cls ? object_name(cls) : std::string();
}

int32_t Reflection::count() const
{
    int32_t n = 0;
    return p_.get(objects_ + ue::ARRAY_COUNT, &n) && n > 0 ? n : 0;
}

uintptr_t Reflection::object(int32_t i) const
{
    uintptr_t chunks = 0, chunk = 0, obj = 0;
    if (i < 0 || !p_.get(objects_ + ue::ARRAY_OBJECTS, &chunks) || !chunks)
        return 0;
    auto u = static_cast<uint32_t>(i);
    if (!p_.get(chunks + (u / ue::CHUNK_ITEMS) * 8, &chunk) || !chunk)
        return 0;
    return p_.get(chunk + (u % ue::CHUNK_ITEMS) * ue::ITEM_SIZE, &obj) ? obj : 0;
}

uintptr_t Reflection::find_by_class(std::string_view cls) const
{
    int32_t n = count();
    for (int32_t i = 0; i < n; i++) {
        uintptr_t obj = object(i);
        if (!obj || class_name(obj) != cls)
            continue;
        if (object_name(obj).rfind("Default__", 0) == 0)
            continue;
        return obj;
    }
    return 0;
}

std::optional<uint32_t> Reflection::find_name(std::string_view text) const
{
    uint32_t current = 0, cursor = 0;
    if (!p_.get(names_ + ue::POOL_CURRENT_BLOCK, &current) || !p_.get(names_ + ue::POOL_CURSOR, &cursor) ||
        current >= ue::MAX_BLOCKS)
        return std::nullopt;
    for (uint32_t b = 0; b <= current; b++) {
        uintptr_t base = 0;
        if (!p_.get(names_ + ue::POOL_BLOCKS + b * 8, &base) || !base)
            continue;
        uint32_t end = b == current ? cursor : ue::BLOCK_BYTES;
        for (uint32_t off = 0; off + 2 <= end;) {
            uint16_t header = 0;
            if (!p_.get(base + off, &header))
                break;
            size_t len = header >> 6;
            bool wide = header & 1;
            if (!len)
                break;
            size_t bytes = 2 + len * (wide ? 2 : 1);
            if (!wide && len == text.size()) {
                std::string s(len, '\0');
                if (p_.read(base + off + 2, s.data(), len) && s == text)
                    return (b << 16) | (off / ue::ENTRY_STRIDE);
            }
            off += static_cast<uint32_t>((bytes + ue::ENTRY_STRIDE - 1) & ~static_cast<size_t>(ue::ENTRY_STRIDE - 1));
        }
    }
    return std::nullopt;
}

uintptr_t Reflection::outer_of(uintptr_t obj) const
{
    uintptr_t outer = 0;
    return obj && p_.get(obj + ue::OBJ_OUTER, &outer) ? outer : 0;
}

int32_t Reflection::index_of(uintptr_t obj) const
{
    int32_t i = -1;
    return obj && p_.get(obj + ue::OBJ_INDEX, &i) ? i : -1;
}

int32_t Reflection::item_serial(int32_t i) const
{
    uintptr_t chunks = 0, chunk = 0;
    int32_t serial = 0;
    if (i < 0 || !p_.get(objects_ + ue::ARRAY_OBJECTS, &chunks) || !chunks)
        return 0;
    auto u = static_cast<uint32_t>(i);
    if (!p_.get(chunks + (u / ue::CHUNK_ITEMS) * 8, &chunk) || !chunk)
        return 0;
    return p_.get(chunk + (u % ue::CHUNK_ITEMS) * ue::ITEM_SIZE + ue::ITEM_SERIAL, &serial) ? serial : 0;
}

bool Reflection::is_subclass(uintptr_t cls, uintptr_t parent) const
{
    for (int i = 0; cls && i < ue::MAX_CHAIN; i++, cls = super_of(cls))
        if (cls == parent)
            return true;
    return false;
}

int32_t Reflection::item_cluster(int32_t i) const
{
    uintptr_t chunks = 0, chunk = 0;
    int32_t cluster = 0;
    if (i < 0 || !p_.get(objects_ + ue::ARRAY_OBJECTS, &chunks) || !chunks)
        return 0;
    auto u = static_cast<uint32_t>(i);
    if (!p_.get(chunks + (u / ue::CHUNK_ITEMS) * 8, &chunk) || !chunk)
        return 0;
    return p_.get(chunk + (u % ue::CHUNK_ITEMS) * ue::ITEM_SIZE + ue::ITEM_CLUSTER, &cluster) ? cluster : 0;
}

uint32_t Reflection::item_flags(int32_t i) const
{
    uintptr_t chunks = 0, chunk = 0;
    uint32_t flags = 0;
    if (i < 0 || !p_.get(objects_ + ue::ARRAY_OBJECTS, &chunks) || !chunks)
        return 0;
    auto u = static_cast<uint32_t>(i);
    if (!p_.get(chunks + (u / ue::CHUNK_ITEMS) * 8, &chunk) || !chunk)
        return 0;
    return p_.get(chunk + (u % ue::CHUNK_ITEMS) * ue::ITEM_SIZE + ue::ITEM_FLAGS, &flags) ? flags : 0;
}

uint32_t Reflection::object_flags(uintptr_t obj) const
{
    uint32_t flags = 0;
    return obj && p_.get(obj + ue::OBJ_FLAGS, &flags) ? flags : 0;
}

uintptr_t Reflection::class_of(uintptr_t obj) const
{
    uintptr_t cls = 0;
    return obj && p_.get(obj + ue::OBJ_CLASS, &cls) ? cls : 0;
}

uintptr_t Reflection::super_of(uintptr_t structure) const
{
    uintptr_t s = 0;
    return structure && p_.get(structure + ue::STRUCT_SUPER, &s) ? s : 0;
}

bool Reflection::derives_from(uintptr_t cls, std::string_view name) const
{
    for (int i = 0; cls && i < ue::MAX_CHAIN; i++, cls = super_of(cls))
        if (object_name(cls) == name)
            return true;
    return false;
}

std::optional<Property> Reflection::find_property(uintptr_t structure, std::string_view name) const
{
    for (int depth = 0; structure && depth < ue::MAX_CHAIN; depth++, structure = super_of(structure)) {
        uintptr_t field = 0;
        if (!p_.get(structure + ue::STRUCT_CHILD_PROPS, &field))
            return std::nullopt;
        for (int n = 0; field && n < ue::MAX_PROPS; n++) {
            uint32_t fname[2];
            if (!p_.read(field + ue::FIELD_NAME, fname, sizeof fname))
                return std::nullopt;
            if (this->name(fname[0], fname[1]) == name) {
                Property prop;
                uintptr_t fc = 0;
                uint32_t cname[2];
                prop.field = field;
                if (!p_.get(field + ue::PROP_OFFSET, &prop.offset) || !p_.get(field + ue::PROP_ELEMENT_SIZE, &prop.size))
                    return std::nullopt;
                p_.get(field + ue::PROP_INNER, &prop.inner);
                if (p_.get(field + ue::FIELD_CLASS, &fc) && fc && p_.read(fc, cname, sizeof cname))
                    prop.type = this->name(cname[0], cname[1]);
                return prop;
            }
            if (!p_.get(field + ue::FIELD_NEXT, &field))
                return std::nullopt;
        }
    }
    return std::nullopt;
}

std::vector<uintptr_t> Reflection::find_classes(std::string_view name) const
{
    std::vector<uintptr_t> out;
    int32_t n = count();
    for (int32_t i = 0; i < n; i++) {
        uintptr_t obj = object(i);
        if (!obj || object_name(obj) != name)
            continue;
        std::string cn = class_name(obj);
        if (cn.size() >= 5 && cn.compare(cn.size() - 5, 5, "Class") == 0)
            out.push_back(obj);
    }
    return out;
}

uintptr_t Reflection::find_object(std::string_view cls, std::string_view name) const
{
    int32_t n = count();
    for (int32_t i = 0; i < n; i++) {
        uintptr_t obj = object(i);
        if (obj && object_name(obj) == name && class_name(obj) == cls)
            return obj;
    }
    return 0;
}

uintptr_t Reflection::find_function(std::string_view owner, std::string_view name) const
{
    int32_t n = count();
    for (int32_t i = 0; i < n; i++) {
        uintptr_t obj = object(i);
        if (!obj || object_name(obj) != name || class_name(obj) != "Function")
            continue;
        uintptr_t outer = 0;
        if (p_.get(obj + ue::OBJ_OUTER, &outer) && object_name(outer) == owner)
            return obj;
    }
    return 0;
}

} // namespace f1m
