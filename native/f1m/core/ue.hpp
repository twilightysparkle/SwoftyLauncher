#pragma once
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include "platform.hpp"

// The reflection layer over the game's UE 5.1 globals (rows ue.guobjectarray and ue.name_pool), read through the
// platform so a bad pointer is a failed read, never a fault: names out of the name pool, and objects out of the object
// array by their class's name. Layouts from the RE lane (sites.md, "UE basics").
namespace f1m {

namespace ue {
// FNamePool: Blocks after the lock, the current block and its cursor; blocks of 0x20000 bytes, entries 2-aligned.
inline constexpr uintptr_t POOL_CURRENT_BLOCK = 0x8, POOL_CURSOR = 0xc, POOL_BLOCKS = 0x10;
inline constexpr uint32_t BLOCK_BYTES = 0x20000, ENTRY_STRIDE = 2, MAX_BLOCKS = 8192;
// FUObjectArray's TUObjectArray: chunk table, element count; 64K items of 0x18 bytes per chunk.
inline constexpr uintptr_t ARRAY_OBJECTS = 0x10, ARRAY_COUNT = 0x24;
inline constexpr uint32_t CHUNK_ITEMS = 64 * 1024, ITEM_SIZE = 0x18;
// UObjectBase.
inline constexpr uintptr_t OBJ_FLAGS = 0x8, OBJ_CLASS = 0x10, OBJ_NAME = 0x18, OBJ_OUTER = 0x20;
// EObjectFlags: the class default object and the archetypes (blueprint component templates) are not live instances.
inline constexpr uint32_t RF_CLASS_DEFAULT = 0x10, RF_ARCHETYPE = 0x20, RF_BEGIN_DESTROYED = 0x8000,
                          RF_FINISH_DESTROYED = 0x10000;
// An object still being built or loaded: NeedInitialization, NeedLoad, NeedPostLoad(Subobjects), WillBeLoaded, and a loaded
// object (WasLoaded) whose LoadCompleted is not set yet.
inline constexpr uint32_t RF_NEED_INITIALIZATION = 0x200, RF_NEED_LOAD = 0x400, RF_NEED_POST_LOAD = 0x1000,
                          RF_NEED_POST_LOAD_SUBOBJECTS = 0x2000, RF_WAS_LOADED = 0x80000, RF_LOAD_COMPLETED = 0x200000,
                          RF_WILL_BE_LOADED = 0x8000000;
// EInternalObjectFlags (UE 5.x ObjectMacros.h): Garbage, Unreachable and the legacy PendingKill a Destroy()ed object waits
// in until the garbage collector frees it. ReachableInCluster is 1 << 23, which a live object can carry.
inline constexpr uint32_t ITEM_GARBAGE = 1u << 21, ITEM_UNREACHABLE = 1u << 28, ITEM_PENDING_KILL = 1u << 29;
// The array item's own flags (EInternalObjectFlags) and serial number, after the object pointer; UObjectBase's
// InternalIndex is the slot. Only the guard's count of live instances acts on a bit (see ITEM_GARBAGE).
inline constexpr uintptr_t ITEM_FLAGS = 0x8, ITEM_CLUSTER = 0xc, ITEM_SERIAL = 0x10, OBJ_INDEX = 0xc;
// UStruct: SuperStruct, the first FProperty of ChildProperties. FField: its FFieldClass, Next, Name. FFieldClass: Name
// first. FProperty: ElementSize, Offset_Internal.
inline constexpr uintptr_t STRUCT_SUPER = 0x40, STRUCT_CHILD_PROPS = 0x50, STRUCT_PROPS_SIZE = 0x58;
inline constexpr uintptr_t FIELD_CLASS = 0x8, FIELD_NEXT = 0x20, FIELD_NAME = 0x28;
inline constexpr uintptr_t PROP_ELEMENT_SIZE = 0x3c, PROP_OFFSET = 0x4c;
// What follows FProperty (0x78 bytes): an object property's class, a struct property's struct.
inline constexpr uintptr_t PROP_INNER = 0x78;
inline constexpr int MAX_CHAIN = 64, MAX_PROPS = 4096;
} // namespace ue

struct Property {
    uintptr_t field = 0;
    uint32_t offset = 0, size = 0;
    // The class (ObjectProperty) or struct (StructProperty) the property is of, read at PROP_INNER; 0 when it does not read.
    uintptr_t inner = 0;
    // The property's class name: "SoftObjectProperty", "ObjectProperty", "StrProperty", ...
    std::string type;
};

class Reflection {
public:
    Reflection(Platform &p, uintptr_t objects, uintptr_t names) : p_(p), objects_(objects), names_(names) {}

    // The text of an FName (comparison index and number), "" when it does not read.
    std::string name(uint32_t index, uint32_t number = 0) const;
    // An object's own name and its class's name.
    std::string object_name(uintptr_t obj) const;
    std::string class_name(uintptr_t obj) const;
    // How many slots the object array has now.
    int32_t count() const;
    // The object in slot i, 0 for an empty slot or a failed read.
    uintptr_t object(int32_t i) const;
    // The first live object of the class with this name (the class's own name, without its U prefix), skipping the
    // class default object; 0 for none.
    uintptr_t find_by_class(std::string_view cls) const;
    // The object's outer (a package for an asset), 0 when it does not read.
    uintptr_t outer_of(uintptr_t obj) const;
    // The object's slot in the array (its InternalIndex), -1 when it does not read.
    int32_t index_of(uintptr_t obj) const;
    // The array item's serial number for slot i, 0 when it does not read.
    int32_t item_serial(int32_t i) const;
    // Whether `cls` is `parent` or has it among its parents, by pointer.
    bool is_subclass(uintptr_t cls, uintptr_t parent) const;
    // The array item's flags for slot i, 0 when it does not read.
    uint32_t item_flags(int32_t i) const;
    // FUObjectItem.ClusterRootIndex: not 0 for a member or root of a garbage collection cluster.
    int32_t item_cluster(int32_t i) const;
    // The object's flags (RF_*), 0 when they do not read.
    uint32_t object_flags(uintptr_t obj) const;
    // The class an object has (its UClass), 0 when it does not read.
    uintptr_t class_of(uintptr_t obj) const;
    // A struct's parent, 0 for none.
    uintptr_t super_of(uintptr_t structure) const;
    // Whether `cls` is the class named `name` or has it among its parents (by name, up to MAX_CHAIN parents).
    bool derives_from(uintptr_t cls, std::string_view name) const;
    // A property by name on a struct or its parents; nullopt when there is none or the chain does not read.
    std::optional<Property> find_property(uintptr_t structure, std::string_view name) const;
    // The classes (objects whose own class is a Class, a BlueprintGeneratedClass or any class named *Class) with this
    // name.
    std::vector<uintptr_t> find_classes(std::string_view name) const;
    // The first object of this exact name and class name, 0 for none.
    uintptr_t find_object(std::string_view cls, std::string_view name) const;
    // A function by name under a class (an object of class "Function" whose outer is the class named `owner`).
    uintptr_t find_function(std::string_view owner, std::string_view name) const;
    // The comparison index of a name already in the pool, for calls that take an FName.
    std::optional<uint32_t> find_name(std::string_view text) const;

private:
    Platform &p_;
    uintptr_t objects_, names_;
};

} // namespace f1m
