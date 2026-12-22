#pragma once

#include <algorithm>
#include <cstdint>
#include <vector>

namespace render::d3d12::scene_lighting {

// A copy-queue upload decays to COMMON after ExecuteCommandLists finishes.
// The completion is supplied after submission; a missing/failed fence never
// establishes readability. Explicit states are trusted only on their queue.
template <class Fence> class BakedMapState {
    struct Upload {
        uintptr_t queue;
        Fence completion;
    };
    std::vector<Upload> uploads_;
    uintptr_t owner_ = 0;
    uint32_t state_ = 0;
    bool initialized_ = false, known_ = false, decay_ = false;

    void pending(uintptr_t queue)
    {
        auto it = std::find_if(uploads_.begin(), uploads_.end(), [queue](const Upload &upload) { return upload.queue == queue; });
        if (it == uploads_.end())
            uploads_.push_back({queue, {}});
        else
            it->completion = {};
    }

public:
    template <class Complete> void retire(Complete complete)
    {
        if (uploads_.empty())
            return;
        std::erase_if(uploads_, [&](const Upload &upload) { return upload.completion && complete(upload.completion); });
        if (uploads_.empty() && decay_) {
            known_ = true;
            owner_ = 0;
            state_ = 0; // COMMON: a texture can be implicitly promoted to shader read.
            decay_ = false;
        }
    }

    bool copy(uintptr_t queue, bool copy_queue, bool full)
    {
        initialized_ |= full;
        const bool ordered = !owner_ || (known_ && state_ == 0);
        known_ = false;
        if (!copy_queue) {
            decay_ = false;
            owner_ = queue;
            return false;
        }
        // The latest fence on a copy queue covers earlier uploads on that
        // queue. Other copy queues must complete independently.
        pending(queue);
        decay_ = ordered;
        return true;
    }

    bool transition(uintptr_t queue, bool copy_queue, uint32_t next, bool certain)
    {
        if (!certain) {
            invalidate();
            return false;
        }
        if (copy_queue) {
            // A later transition in the upload queue needs its own completion
            // proof. Without a proven upload we cannot establish contents.
            const bool ordered = decay_ || (known_ && !owner_ && state_ == 0);
            known_ = false;
            if (initialized_ && ordered) {
                pending(queue);
                decay_ = true;
                return true;
            }
            return false;
        }
        // An explicit transition on another queue before the upload's GPU
        // completion cannot establish the order. Keep the texture unavailable
        // until a subsequent observed transition or upload proves it.
        known_ = uploads_.empty() && (!owner_ || owner_ == queue);
        decay_ = false;
        owner_ = queue;
        state_ = next;
        return false;
    }

    void submitted(uintptr_t queue, const Fence &completion)
    {
        for (auto &upload : uploads_)
            if (upload.queue == queue && !upload.completion)
                upload.completion = completion;
    }

    void invalidate()
    {
        initialized_ = known_ = decay_ = false;
        owner_ = 0;
    }

    bool readable_on(uintptr_t queue, uint32_t required) const
    {
        return initialized_ && known_ && uploads_.empty() && (!owner_ || owner_ == queue) &&
               (state_ == 0 || (state_ & required) == required);
    }
};
}
