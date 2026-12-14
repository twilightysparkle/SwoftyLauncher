#pragma once
#include <cstdint>
#include <map>
#include <string>
#include <string_view>
#include <vector>

#include "platform.hpp"
#include "status.hpp"
#include "ue.hpp"

// career.looks: the car look of a season career, written into the game's class defaults through reflection and put
// back to stock at unload and at the main menu. No hook: assets load through the game's own loader
// (UKismetSystemLibrary::LoadAsset_Blocking, called through ProcessEvent on the game thread), names come from
// UKismetStringLibrary::Conv_StringToName, and the writes are the data of properties found by reflection, on the class
// default objects and archetypes only, never on a live instance.
//
// A look set is {"set": "<id>", "writes": [{"class", "property", "asset", "class_asset"?}]}: `class` is a class's name
// ("CarActor", "BP_WheelFront_A_Right_C"), every class default object and archetype of it and of its subclasses gets
// `property` set to `asset` (a path under /Game/Swofty/Seasons/): a soft path property gets the asset's name, an
// object property gets the loaded object. `exact` limits it to objects of exactly that class (a parent class's subclasses keep their own values); `class_asset` is the class's own asset path, loaded first when the class is
// not in memory yet.
namespace f1m {

namespace looks {
inline constexpr const char *ASSET_ROOT = "/Game/Swofty/Seasons/";
inline constexpr size_t MAX_WRITES = 64;
// FSoftObjectPath: FTopLevelAssetPath (package FName, asset FName), then the sub path FString. A TSoftObjectPtr puts a
// weak pointer (8 bytes) before it.
inline constexpr uint32_t PATH_SIZE = 32, SOFT_PTR_SIZE = 40, SOFT_PTR_PATH = 8, NAMES_SIZE = 16, TARGET_MAX = 32;
} // namespace looks

class Looks {
public:
    Looks(Platform &p, const Reflection &r, uintptr_t process_event) : p_(p), r_(r), process_event_(process_event) {}

    // Writes a look set. Restores a set applied before first. busy while a live instance of any written class exists;
    // failed (nothing written, anything written put back) when a class, property or asset is missing or a read-back
    // differs.
    Status apply(std::string_view json, std::string *result);
    // Puts the stock values back (a no-op when nothing is applied). Always runs, also with live instances: a restore
    // only changes what the next spawn reads.
    Status restore(std::string *result);
    // Reads only (no call into the game, no write): for each {class, property, exact?} of a set, the class and
    // property as found (type, size, offset), and every object of the class with its object flags and item flags, so
    // the flag constants can be checked against the live object array before the first write.
    Status probe(std::string_view json, std::string *result) const;
    // {applied, set, writes: [{class, property, targets, stock}]}: "stock" is whether every target holds its stock
    // value now, read back from the game.
    std::string status_json();
    bool applied() const { return applied_; }

private:
    struct Write {
        std::string cls, property, asset, class_asset;
        bool exact = false;
    };
    struct Target {
        uintptr_t object = 0, address = 0;
        int32_t index = -1, serial = 0;
        uint32_t size = 0;
        std::string cls;
        uint8_t stock[looks::TARGET_MAX] = {}, look[looks::TARGET_MAX] = {};
        size_t write = 0;
        // An object property's stock value: the object, its slot and serial, names and path, to know it is still alive
        // at the restore (the class default may have held the only reference) or to load it again by path.
        uintptr_t stock_obj = 0;
        int32_t stock_index = -1, stock_serial = 0;
        std::string stock_name, stock_class, stock_path;
    };

    bool call(uintptr_t object, uintptr_t function, std::vector<uint8_t> &params);
    bool fname(const std::string &text, uint64_t *out);
    uintptr_t load(const std::string &path, std::string *why, bool ours = true);
    bool alive(uintptr_t object, int32_t index, int32_t serial, const std::string &name, const std::string &cls) const;
    // The bytes a target gets back: its stock bytes, an object property's stock object checked alive or loaded again by
    // its path first. false (and `why`) when it cannot be verified: nothing is written then.
    bool stock_bytes(const Target &t, uint8_t *out, std::map<std::string, uintptr_t> &reloaded, std::string *why);
    // Puts every target back; those it could not (a stock object gone and not loadable) stay targets and are named in
    // `failed`.
    void put_back(std::string *drift, std::vector<std::string> *failed);
    // Class defaults of a written class that hold the look but are not targets (a class loaded after the set copied it
    // from its parent); with `fix` they get the stock value back. Returns how many.
    size_t sweep(bool fix);

    Platform &p_;
    Reflection r_;
    uintptr_t process_event_;
    uintptr_t conv_ = 0, conv_cdo_ = 0, load_ = 0, load_cdo_ = 0;
    bool applied_ = false;
    size_t strays_ = 0;
    std::string set_;
    std::vector<Write> writes_;
    std::vector<Target> targets_;
};

} // namespace f1m
