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
// FUObjectArray: ObjFirstGCIndex first, then its TUObjectArray: chunk table, element count; 64K items of 0x18 bytes per
// chunk. The slots below ObjFirstGCIndex are the disregard-for-GC pool (what the engine built before CloseDisregardForGC:
// native class defaults among them): the collector's mark phase starts at ObjFirstGCIndex (exe+0x2592cc4 on Steam
// 1.11.0), so it never reads the references those objects hold.
inline constexpr uintptr_t ARRAY_FIRST_GC = 0x0, ARRAY_OBJECTS = 0x10, ARRAY_COUNT = 0x24;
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
// What follows FProperty (0x78 bytes): an object property's class, a struct property's struct, a map property's key
// property (its value property after it).
inline constexpr uintptr_t PROP_INNER = 0x78, PROP_MAP_VALUE = 0x80;
// FProperty: ArrayDim and PropertyFlags. FBoolProperty: FieldSize, ByteOffset, ByteMask and FieldMask, one byte each.
// FEnumProperty: its UEnum (FByteProperty's is at PROP_INNER). FArrayProperty: ArrayFlags. UEnum: Names, a TArray of an
// FName and an int64. UFunction: NumParms (a byte), ParmsSize and ReturnValueOffset (two bytes each). From UE4SS's list for
// this game; ue_table.cpp checks what it reads there before it uses it.
inline constexpr uintptr_t PROP_ARRAY_DIM = 0x38, PROP_FLAGS = 0x40, PROP_BOOL = 0x78, PROP_ENUM = 0x80, PROP_ARRAY_FLAGS = 0x80,
                           ENUM_NAMES = 0x40, FUNC_NUM_PARMS = 0xb4, FUNC_PARMS_SIZE = 0xb6, FUNC_RETURN_OFFSET = 0xb8;
inline constexpr int MAX_CHAIN = 64, MAX_PROPS = 4096;
// TMap (a TSet of TPair, 0x50 bytes): its TSparseArray's element data and count, then the allocation bits: inline words,
// a heap pointer that replaces them when set, the bit count. An element is the pair, then HashNextId and HashIndex.
inline constexpr uintptr_t MAP_DATA = 0x0, MAP_NUM = 0x8, MAP_BITS_INLINE = 0x10, MAP_BITS_HEAP = 0x20, MAP_BITS_NUM = 0x28;
inline constexpr uint32_t MAP_SIZE = 0x50, MAP_MAX = 1024, MAP_HASH_TAIL = 8;
// TSoftObjectPtr: FWeakObjectPtr (index, serial), TagAtLastTest, then its FSoftObjectPath (package and asset FNames, the
// sub path FString: data, num, max).
inline constexpr uint32_t SOFT_PTR_SIZE = 48, SOFT_PTR_NAMES = 16, SOFT_PTR_SUBPATH_NUM = 40;
// FSoftObjectPath on its own: the names, then the sub path FString, whose num is 24 bytes after the names.
inline constexpr uint32_t SOFT_PATH_SIZE = 32, SOFT_PATH_SUBPATH_NUM = 24;
// UStruct::MinAlignment, after PropertiesSize. TArray: its data, then ArrayNum and ArrayMax.
inline constexpr uintptr_t STRUCT_MIN_ALIGNMENT = 0x5c, TARRAY_DATA = 0x0, TARRAY_NUM = 0x8, TARRAY_MAX = 0xc;
// soft_refs: how deep it follows structs, arrays and maps, how many values and references it takes in one walk, how
// many elements an array may have.
inline constexpr int WALK_DEPTH = 16;
inline constexpr size_t WALK_VALUES = 1u << 18, WALK_REFS = 1u << 14;
inline constexpr int32_t WALK_ARRAY_MAX = 1 << 16;
} // namespace ue

// A TMap<1-byte enum or byte, TSoftObjectPtr> property: where it is in its object, the element stride, where the value
// is in an element.
struct SoftMap {
    std::string name;
    uint32_t offset = 0, stride = 0, value = 0;
};

struct MapEntry {
    uint8_t key = 0;
    uintptr_t value = 0;
};

// A soft object reference soft_refs found: where it starts (a TSoftObjectPtr's weak pointer, or an FSoftObjectPath) and
// where its package and asset FNames are (16 bytes after the start of a TSoftObjectPtr, at the start of a path).
struct SoftRef {
    uintptr_t at = 0, names = 0;
};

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
    // FUObjectArray.ObjFirstGCIndex: the first slot the garbage collector traces; nullopt when it does not read.
    std::optional<int32_t> first_gc_index() const;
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
    // Every 8-byte ObjectProperty of a struct and its parents (an actor's component properties); empty when the chain does
    // not read.
    std::vector<Property> object_properties(uintptr_t structure) const;
    // The first TMap<1-byte key, TSoftObjectPtr> property of a struct or its parents (TeamMaterials' TeamsToMaterialsMap).
    std::optional<SoftMap> find_soft_map(uintptr_t structure) const;
    // A TMap<1-byte key, struct> property by name, and its value's struct; nullopt when there is none or its layout is not
    // the engine's.
    std::optional<SoftMap> find_struct_map(uintptr_t structure, std::string_view name, uintptr_t *value_struct) const;
    // The allocated elements of the map at `at`, by its allocation bits; nullopt when it does not read or holds more than
    // MAP_MAX elements.
    std::optional<std::vector<MapEntry>> map_entries(uintptr_t at, const SoftMap &m) const;
    // The classes (objects whose own class is a Class, a BlueprintGeneratedClass or any class named *Class) with this
    // name.
    std::vector<uintptr_t> find_classes(std::string_view name) const;
    // The first object of this exact name and class name, 0 for none.
    uintptr_t find_object(std::string_view cls, std::string_view name) const;
    // A function by name under a class (an object of class "Function" whose outer is the class named `owner`).
    uintptr_t find_function(std::string_view owner, std::string_view name) const;
    // The comparison index of a name already in the pool, for calls that take an FName.
    std::optional<uint32_t> find_name(std::string_view text) const;
    // Every soft object reference in the value of `structure` (a class or a struct) at `at`: TSoftObjectPtr and
    // TSoftClassPtr properties and FSoftObjectPath structs, in its properties and its parents', in struct members, array
    // elements and map values, WALK_DEPTH levels deep at most. Never a map key or a set element (their hash covers them),
    // so writing a reference it found leaves every container whole. A map's element stride is the engine's map layout
    // computed from the key's size, the value's offset, size and alignment (a struct's MinAlignment), and the value's
    // offset has to agree with it. false when a property, struct, array or map does not read or does not have the layout
    // the walk knows, or a WALK_* limit is reached; `out` then holds what was found before.
    bool soft_refs(uintptr_t structure, uintptr_t at, std::vector<SoftRef> *out) const;

private:
    std::string field_type(uintptr_t field) const;
    uint32_t alignment(uintptr_t structure) const;
    struct Walk;
    struct Slot;
    const Slot *describe(Walk &w, uintptr_t field, int depth) const;
    const std::vector<const Slot *> *struct_slots(Walk &w, uintptr_t structure, int depth) const;
    bool walk(Walk &w, const Slot &s, uintptr_t at, int depth) const;

    Platform &p_;
    uintptr_t objects_, names_;
};

} // namespace f1m
