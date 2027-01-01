#pragma once
#include <array>
#include <cstdint>
#include <functional>
#include <optional>
#include <string>
#include <unordered_map>
#include <vector>

#include "platform.hpp"
#include "ue.hpp"

// A log only check for the crash of a race weekend's teardown (report 11675): the render thread released an instanced
// static mesh's PerInstanceRenderData through a reference controller whose table pointer had one byte overwritten. While a
// race weekend is on, every InstancedStaticMeshComponent's controller is compared with the table the game makes it with
// (row ue.ism.render_data_table). The first difference is logged and the check ends for the run. Nothing is written.
//
// It runs on the game thread, from UGameEngine::Tick. Components are built into the object array, set and drop this
// pointer, and are purged by the game thread, and a component holds a reference on its controller for as long as the
// pointer is set, so a live component's controller is not freed under the check. Components still being built or loaded, or
// already being destroyed, are passed over. Every read goes through Platform::read, so one that is wrong anyway fails
// instead of faulting, and a difference counts only when a second look at the same slot shows it again.
namespace f1m {

namespace render_check {
// UInstancedStaticMeshComponent.PerInstanceRenderData (TSharedPtr): the object, then its reference controller.
inline constexpr uintptr_t CONTROLLER = 0x670;
// A tick looks at objects for BUDGET_US, asking the clock every BATCH objects; a pass over the array starts PASS_GAP_US
// after the one before it ended, or at once when the weekend stage changes.
inline constexpr int64_t BUDGET_US = 150, PASS_GAP_US = 2'000'000;
inline constexpr int32_t BATCH = 64;
// The table's first entry, the controller's DestroyObject: `delete Object` with the deleting destructor.
inline constexpr std::array<uint8_t, 15> DESTROY_OBJECT = {0x48, 0x8b, 0x49, 0x10, 0x48, 0x85, 0xc9, 0x74,
                                                           0x0a, 0xba, 0x01, 0x00, 0x00, 0x00, 0xe9};
} // namespace render_check

class RenderCheck {
public:
    using Log = std::function<void(const std::string &)>;
    using Micros = std::function<int64_t()>;

    explicit RenderCheck(Micros micros = {});

    // Takes the table the game makes the controller with; false, with one line, when what is there is not that table.
    bool start(Platform &p, uintptr_t table, const Log &log);
    // One engine tick; `stage` is the weekend stage, nullopt outside a race weekend.
    void tick(Platform &p, const Reflection &r, std::optional<int64_t> stage, const Log &log);
    bool on() const { return on_; }

private:
    struct Found {
        int32_t index = 0;
        uintptr_t object = 0;
    };

    bool instanced(Platform &p, const Reflection &r, uintptr_t cls);
    // Looks at the object in slot `index`; true when it is an instanced static mesh component.
    bool look(Platform &p, const Reflection &r, int32_t index, uintptr_t object, const Log &log);
    void report(const Reflection &r, uintptr_t object, uintptr_t controller, uintptr_t found, const Log &log);

    Micros micros_;
    bool on_ = false, first_pass_logged_ = false;
    uintptr_t table_ = 0;
    std::optional<int64_t> stage_;
    int32_t cursor_ = 0;
    int64_t next_pass_us_ = 0, pass_ticks_ = 0, longest_us_ = 0;
    // The components of the last whole pass, looked at again first when the stage changes, and of the pass under way.
    std::vector<Found> known_, found_;
    size_t again_ = 0;
    // By class: its FName, so a class unloaded and another made at its address is asked again.
    std::unordered_map<uintptr_t, std::pair<uint64_t, bool>> classes_;
};

} // namespace f1m
