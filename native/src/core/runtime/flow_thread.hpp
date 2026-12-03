#pragma once

#include <windows.h>

#include <atomic>
#include <cstdint>

// The thread of the flow tick that holds this frame's claim (events.cpp flow_mid). The game runs its flow state
// machine several times a frame on several threads; the core's steps, its events and every on_frame callback run on
// the one tick that takes the frame claim, so that tick's thread is the one game-state calls may run on. It is set
// when the claim is taken, before the steps run, so a call from a step or an event handler sees this frame's thread,
// not the last frame's. 0 before the first claimed tick.
namespace runtime {

inline constinit std::atomic<uint32_t> flow_thread_id{0};

inline void flow_thread_claimed() { flow_thread_id.store(GetCurrentThreadId(), std::memory_order_relaxed); }

// On the claimed flow tick's thread, or no tick has been claimed yet.
inline bool on_flow_thread()
{
    uint32_t t = flow_thread_id.load(std::memory_order_relaxed);
    return !t || t == GetCurrentThreadId();
}

}
