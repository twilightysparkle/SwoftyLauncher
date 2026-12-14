#pragma once
#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

// Loopback TCP for the bridge and the conflict probe: Winsock in the game, POSIX sockets in the host tests.
namespace f1m::net {

using Handle = intptr_t;
inline constexpr Handle INVALID = -1;

bool init();
// A non-blocking listener on 127.0.0.1:port that no other socket can share, or INVALID with why set.
Handle listen_loopback(uint16_t port, std::string *why);
// The next pending connection of a listener, non-blocking, or INVALID.
Handle accept(Handle listener);
// A blocking connection to 127.0.0.1:port within timeout_ms, or INVALID.
Handle connect_loopback(uint16_t port, int timeout_ms);
// Bytes read (> 0), 0 when the peer closed, -1 when nothing is there yet (would_block) or on an error.
long recv(Handle h, void *buf, size_t cap, bool *would_block);
long send(Handle h, const void *buf, size_t len, bool *would_block);
void close(Handle h);
bool set_timeout(Handle h, int ms);

struct PollItem {
    Handle h = INVALID;
    bool want_write = false;
    bool readable = false;
    bool writable = false;
    bool broken = false;
};
// Waits up to timeout_ms for any item to be ready; returns how many are.
int poll(std::vector<PollItem> &items, int timeout_ms);

} // namespace f1m::net
