#pragma once

#include <cstdint>
#include <cstring>

namespace runtime::replay_page {

// Ne_PagedFileStorage: one write job per page, and the event object that says the job has run inside it.
constexpr uint32_t PAGES = 20;
constexpr uintptr_t JOBS_AT = 0x3f8;
constexpr uintptr_t JOB_SIZE = 0x60;
constexpr uintptr_t JOB_RAN_EVENT = 0x18;
constexpr uintptr_t JOB_PREVIOUS = 0x20;

inline uintptr_t job(uintptr_t storage, uint32_t page) { return storage + JOBS_AT + page * JOB_SIZE; }

constexpr uint32_t next_page(uint32_t page) { return (page + 1) % PAGES; }

// The event of the one job that waits for `page`'s job, or 0 when the storage is not laid out as expected.
inline uintptr_t dependent_event(uintptr_t storage, uint64_t page)
{
    if (!storage || page >= PAGES)
        return 0;
    uintptr_t dependent = job(storage, next_page(uint32_t(page))), previous = 0, event = 0;
    std::memcpy(&previous, reinterpret_cast<const void *>(dependent + JOB_PREVIOUS), sizeof previous);
    if (previous != job(storage, uint32_t(page)))
        return 0;
    std::memcpy(&event, reinterpret_cast<const void *>(dependent + JOB_RAN_EVENT), sizeof event);
    return event;
}

}
