#pragma once
// Loopback helpers for the f1m host tests that talk to the core's bridge: free ports, a plain HTTP GET and a
// WebSocket client that masks its frames as a page does.
#include <string>

#include <unistd.h>

#include <swofty/json.hpp>

#include "net.hpp"
#include "ws.hpp"

#include "check.hpp"

namespace ws_client {

using check::has;
using namespace f1m;

inline bool port_free(uint16_t port)
{
    net::Handle h = net::listen_loopback(port, nullptr);
    net::close(h);
    return h != net::INVALID;
}

// The first of three free ports in a row, from a start that differs per run so test runs side by side don't meet.
inline uint16_t base_port()
{
    for (int i = 0; i < 400; i++) {
        auto p = static_cast<uint16_t>(41000 + ((::getpid() + i * 7) % 2000) * 10);
        if (port_free(p) && port_free(static_cast<uint16_t>(p + 1)) && port_free(static_cast<uint16_t>(p + 2)))
            return p;
    }
    return 0;
}

inline std::string recv_some(net::Handle h, int ms = 2000)
{
    net::set_timeout(h, ms);
    char buf[65536];
    bool blocked = false;
    long n = net::recv(h, buf, sizeof buf, &blocked);
    return n > 0 ? std::string(buf, static_cast<size_t>(n)) : std::string();
}

inline std::string http_get(uint16_t port, const std::string &head)
{
    net::Handle h = net::connect_loopback(port, 2000);
    if (h == net::INVALID)
        return {};
    std::string req = "GET " + head + "\r\n\r\n";
    bool blocked = false;
    net::send(h, req.data(), req.size(), &blocked);
    std::string all;
    for (;;) {
        std::string part = recv_some(h);
        if (part.empty())
            break;
        all += part;
    }
    net::close(h);
    return all;
}

struct Client {
    net::Handle h = net::INVALID;
    std::string in;
    std::string handshake;

    bool open(uint16_t port, const std::string &origin = "")
    {
        h = net::connect_loopback(port, 2000);
        if (h == net::INVALID)
            return false;
        std::string req = "GET /swofty/std/hello HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                          "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n";
        if (!origin.empty())
            req += "Origin: " + origin + "\r\n";
        req += "\r\n";
        bool blocked = false;
        net::send(h, req.data(), req.size(), &blocked);
        while (in.find("\r\n\r\n") == std::string::npos) {
            std::string part = recv_some(h);
            if (part.empty())
                break;
            in += part;
        }
        auto end = in.find("\r\n\r\n");
        if (end == std::string::npos)
            return false;
        handshake = in.substr(0, end + 4);
        in.erase(0, end + 4);
        return has(handshake, " 101 ");
    }

    void raw(const std::string &bytes)
    {
        bool blocked = false;
        net::send(h, bytes.data(), bytes.size(), &blocked);
    }

    void text(const std::string &msg) { raw(ws::encode_masked(ws::TEXT, msg, 0x11223344)); }

    bool next(ws::Frame &f, int ms = 2000)
    {
        for (;;) {
            long used = ws::decode(in, f, false, 1 << 24);
            if (used > 0) {
                in.erase(0, static_cast<size_t>(used));
                return true;
            }
            if (used < 0)
                return false;
            std::string part = recv_some(h, ms);
            if (part.empty())
                return false;
            in += part;
        }
    }

    // The next text message, skipping pongs.
    std::string message(int ms = 2000)
    {
        ws::Frame f;
        while (next(f, ms))
            if (f.opcode == ws::TEXT)
                return f.payload;
        return {};
    }

    ~Client() { net::close(h); }
};

inline swofty::json::Value json(const std::string &text)
{
    swofty::json::Error err;
    return swofty::json::parse(text, &err);
}

} // namespace ws_client
