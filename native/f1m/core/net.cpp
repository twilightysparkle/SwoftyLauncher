#include "net.hpp"

#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
#include <ws2tcpip.h>
#else
#include <arpa/inet.h>
#include <cerrno>
#include <fcntl.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <unistd.h>
#endif

#include <cstring>

namespace f1m::net {

namespace {

#if defined(_WIN32)
using Raw = SOCKET;
inline Raw raw(Handle h) { return static_cast<Raw>(h); }
inline bool blocked() { return WSAGetLastError() == WSAEWOULDBLOCK; }
inline void nonblocking(Raw s)
{
    u_long on = 1;
    ioctlsocket(s, FIONBIO, &on);
}
inline void blocking(Raw s)
{
    u_long off = 0;
    ioctlsocket(s, FIONBIO, &off);
}
inline void close_raw(Raw s) { closesocket(s); }
inline bool valid(Raw s) { return s != INVALID_SOCKET; }
#else
using Raw = int;
inline Raw raw(Handle h) { return static_cast<Raw>(h); }
inline bool blocked() { return errno == EAGAIN || errno == EWOULDBLOCK; }
inline void nonblocking(Raw s) { fcntl(s, F_SETFL, fcntl(s, F_GETFL, 0) | O_NONBLOCK); }
inline void blocking(Raw s) { fcntl(s, F_SETFL, fcntl(s, F_GETFL, 0) & ~O_NONBLOCK); }
inline void close_raw(Raw s) { ::close(s); }
inline bool valid(Raw s) { return s >= 0; }
#endif

sockaddr_in loopback(uint16_t port)
{
    sockaddr_in a{};
    a.sin_family = AF_INET;
    a.sin_port = htons(port);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    return a;
}

} // namespace

bool init()
{
#if defined(_WIN32)
    static const bool ok = [] {
        WSADATA d;
        return WSAStartup(MAKEWORD(2, 2), &d) == 0;
    }();
    return ok;
#else
    return true;
#endif
}

Handle listen_loopback(uint16_t port, std::string *why)
{
    init();
    Raw s = ::socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (!valid(s)) {
        if (why)
            *why = "socket() failed";
        return INVALID;
    }
    int on = 1;
#if defined(_WIN32)
    setsockopt(s, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, reinterpret_cast<const char *>(&on), sizeof on);
#else
    setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &on, sizeof on);
#endif
    sockaddr_in a = loopback(port);
    if (::bind(s, reinterpret_cast<sockaddr *>(&a), sizeof a) != 0) {
        if (why)
            *why = "port " + std::to_string(port) + " is taken";
        close_raw(s);
        return INVALID;
    }
    if (::listen(s, 8) != 0) {
        if (why)
            *why = "listen() failed on port " + std::to_string(port);
        close_raw(s);
        return INVALID;
    }
    nonblocking(s);
    return static_cast<Handle>(s);
}

Handle accept(Handle listener)
{
    Raw s = ::accept(raw(listener), nullptr, nullptr);
    if (!valid(s))
        return INVALID;
    nonblocking(s);
    int on = 1;
    setsockopt(s, IPPROTO_TCP, TCP_NODELAY, reinterpret_cast<const char *>(&on), sizeof on);
    return static_cast<Handle>(s);
}

Handle connect_loopback(uint16_t port, int timeout_ms)
{
    init();
    Raw s = ::socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (!valid(s))
        return INVALID;
    nonblocking(s);
    sockaddr_in a = loopback(port);
    int rc = ::connect(s, reinterpret_cast<sockaddr *>(&a), sizeof a);
    if (rc != 0) {
        std::vector<PollItem> items(1);
        items[0].h = static_cast<Handle>(s);
        items[0].want_write = true;
        if (poll(items, timeout_ms) <= 0 || !items[0].writable || items[0].broken) {
            close_raw(s);
            return INVALID;
        }
        int err = 0;
        socklen_t len = sizeof err;
        getsockopt(s, SOL_SOCKET, SO_ERROR, reinterpret_cast<char *>(&err), &len);
        if (err) {
            close_raw(s);
            return INVALID;
        }
    }
    blocking(s);
    set_timeout(static_cast<Handle>(s), timeout_ms);
    return static_cast<Handle>(s);
}

bool set_timeout(Handle h, int ms)
{
#if defined(_WIN32)
    DWORD t = static_cast<DWORD>(ms);
    return setsockopt(raw(h), SOL_SOCKET, SO_RCVTIMEO, reinterpret_cast<const char *>(&t), sizeof t) == 0 &&
           setsockopt(raw(h), SOL_SOCKET, SO_SNDTIMEO, reinterpret_cast<const char *>(&t), sizeof t) == 0;
#else
    timeval t{ms / 1000, (ms % 1000) * 1000};
    return setsockopt(raw(h), SOL_SOCKET, SO_RCVTIMEO, &t, sizeof t) == 0 &&
           setsockopt(raw(h), SOL_SOCKET, SO_SNDTIMEO, &t, sizeof t) == 0;
#endif
}

long recv(Handle h, void *buf, size_t cap, bool *would_block)
{
    if (would_block)
        *would_block = false;
    auto n = ::recv(raw(h), static_cast<char *>(buf), static_cast<int>(cap), 0);
    if (n < 0 && would_block)
        *would_block = blocked();
    return static_cast<long>(n);
}

long send(Handle h, const void *buf, size_t len, bool *would_block)
{
    if (would_block)
        *would_block = false;
#if defined(_WIN32)
    auto n = ::send(raw(h), static_cast<const char *>(buf), static_cast<int>(len), 0);
#else
    auto n = ::send(raw(h), buf, len, MSG_NOSIGNAL);
#endif
    if (n < 0 && would_block)
        *would_block = blocked();
    return static_cast<long>(n);
}

void close(Handle h)
{
    if (h != INVALID)
        close_raw(raw(h));
}

int poll(std::vector<PollItem> &items, int timeout_ms)
{
#if defined(_WIN32)
    std::vector<WSAPOLLFD> fds(items.size());
    for (size_t i = 0; i < items.size(); i++) {
        fds[i].fd = raw(items[i].h);
        fds[i].events = POLLRDNORM | (items[i].want_write ? POLLWRNORM : 0);
    }
    int n = fds.empty() ? 0 : WSAPoll(fds.data(), static_cast<ULONG>(fds.size()), timeout_ms);
    if (fds.empty())
        Sleep(static_cast<DWORD>(timeout_ms));
#else
    std::vector<pollfd> fds(items.size());
    for (size_t i = 0; i < items.size(); i++) {
        fds[i].fd = raw(items[i].h);
        fds[i].events = static_cast<short>(POLLIN | (items[i].want_write ? POLLOUT : 0));
    }
    int n = ::poll(fds.data(), fds.size(), timeout_ms);
#endif
    for (size_t i = 0; i < items.size(); i++) {
        items[i].readable = fds[i].revents & (POLLIN | POLLHUP);
        items[i].writable = fds[i].revents & POLLOUT;
        items[i].broken = fds[i].revents & (POLLERR | POLLNVAL);
    }
    return n < 0 ? 0 : n;
}

} // namespace f1m::net
