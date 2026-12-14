// Host test of the core's bridge to the JS std (native/f1m/core/bridge.cpp) over real loopback sockets: the port it
// picks past a taken one, the plain hello, web page Origins refused, the WebSocket handshake, calls answered with
// one call per id in flight, events, pings, fragments and protocol errors.
#include <atomic>
#include <cstring>
#include <map>
#include <mutex>
#include <string>
#include <vector>

#include <swofty/json.hpp>

#include "bridge.hpp"
#include "net.hpp"
#include "ws.hpp"

#include "check.hpp"

using check::expect;
using check::has;
using namespace f1m;

namespace {

bool port_free(uint16_t port)
{
    net::Handle h = net::listen_loopback(port, nullptr);
    net::close(h);
    return h != net::INVALID;
}

// The first of three free ports in a row, from a start that differs per run so test runs side by side don't meet.
uint16_t base_port()
{
    for (int i = 0; i < 400; i++) {
        auto p = static_cast<uint16_t>(41000 + ((::getpid() + i * 7) % 2000) * 10);
        if (port_free(p) && port_free(static_cast<uint16_t>(p + 1)) && port_free(static_cast<uint16_t>(p + 2)))
            return p;
    }
    return 0;
}

std::string recv_some(net::Handle h, int ms = 2000)
{
    net::set_timeout(h, ms);
    char buf[65536];
    bool blocked = false;
    long n = net::recv(h, buf, sizeof buf, &blocked);
    return n > 0 ? std::string(buf, static_cast<size_t>(n)) : std::string();
}

std::string http_get(uint16_t port, const std::string &head)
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

swofty::json::Value json(const std::string &text)
{
    swofty::json::Error err;
    return swofty::json::parse(text, &err);
}

} // namespace

int main()
{
    uint16_t first = base_port();
    expect(first != 0, "three free loopback ports in a row");
    std::string why;
    net::Handle taken = net::listen_loopback(first, &why);
    expect(taken != net::INVALID, "a test listener takes the range's first port");

    std::mutex m;
    std::map<int64_t, Reply> held;
    std::atomic<int> dispatched{0};
    Bridge bridge(
        [&](const Call &call, Reply reply) {
            dispatched++;
            if (call.method == "hold") {
                std::lock_guard<std::mutex> lock(m);
                held[call.id] = std::move(reply);
                return;
            }
            if (call.method == "echo") {
                reply(Status::good(),
                      "{\"addon\":\"" + call.addon + "\",\"capability\":\"" + call.capability + "\",\"args\":" + call.args + "}");
                return;
            }
            reply(Status::unavailable("ue.objects"), {});
        },
        [] { return std::string("{\"name\":\"swofty-std-native\"}"); });
    uint16_t port = bridge.start(first, static_cast<uint16_t>(first + 2), &why);
    expect(port == first + 1, "the bridge takes the first free port in its range");

    {
        Bridge other([](const Call &, Reply r) { r(Status::good(), {}); }, [] { return std::string("{}"); });
        uint16_t p2 = other.start(first, static_cast<uint16_t>(first + 1), &why);
        expect(p2 == 0 && has(why, "no free port in " + std::to_string(first)),
               "with every port taken it starts nowhere and says why");
    }

    std::string hello = http_get(port, "/swofty/std/hello HTTP/1.1\r\nHost: 127.0.0.1");
    expect(has(hello, "HTTP/1.1 200 OK") && has(hello, "{\"name\":\"swofty-std-native\"}") && has(hello, "application/json"),
           "a plain GET of the hello path answers the hello as JSON");
    std::string web = http_get(port, "/swofty/std/hello HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: http://evil.example");
    expect(has(web, "403 Forbidden") && !has(web, "swofty-std-native"), "a web page's http Origin is refused before anything");
    web = http_get(port, "/swofty/std/hello HTTP/1.1\r\nOrigin: HTTPS://localhost:3000");
    expect(has(web, "403 Forbidden"), "an https Origin is refused, in any case");
    for (int i = 0; i < 3; i++)
        expect(has(http_get(port, "/swofty/std/hello HTTP/1.1\r\nOrigin: http://127.0.0.1"), "403 Forbidden"),
               "every web page request still gets the 403");
    expect(bridge.refused_pages() == 5 && bridge.logged_refusals() == 1,
           "five refusals are counted and only the first is logged (" + std::to_string(bridge.refused_pages()) + "/" +
               std::to_string(bridge.logged_refusals()) + ")");
    expect(has(http_get(port, "/other HTTP/1.1"), "404 Not Found"), "another path is not found");
    expect(has(http_get(port, "/swofty/std/hello?x=1 HTTP/1.1"), "200 OK"), "a query does not change the path");
    {
        net::Handle h = net::connect_loopback(port, 2000);
        std::string junk = "NOT HTTP\r\n\r\n";
        bool blocked = false;
        net::send(h, junk.data(), junk.size(), &blocked);
        expect(has(recv_some(h), "400 Bad Request"), "a request that is not HTTP is a bad request");
        net::close(h);
    }

    {
        Client web_ws;
        expect(!web_ws.open(port, "http://127.0.0.1:8080") && has(web_ws.handshake, "403"),
               "a WebSocket upgrade from a web page is refused too");
    }

    Client c;
    expect(c.open(port, "coui://uiresources"), "a Gameface page (coui Origin) upgrades");
    expect(has(c.handshake, "Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo="), "the accept key is RFC 6455's");
    expect(check::wait_for([&] { return bridge.connections() == 1; }), "the bridge counts the connection");

    c.text(
        "{\"id\": 1, \"addon\": \"swofty.mp\", \"capability\": \"race.read\", \"method\": \"echo\", \"args\": {\"a\": [1, 2]}}");
    auto a = json(c.message());
    expect(a["id"].as_int() == 1 && a["status"].as_string() == "ok" && a["result"]["addon"].as_string() == "swofty.mp" &&
               a["result"]["args"]["a"][1].as_int() == 2 && !a.contains("reason"),
           "a call is answered with its id, status and result");
    c.text("{\"id\": 2, \"addon\": \"swofty.mp\", \"capability\": \"race.read\", \"method\": \"frame\"}");
    a = json(c.message());
    expect(a["id"].as_int() == 2 && a["status"].as_string() == "unavailable" && a["reason"].as_string() == "ue.objects" &&
               a["result"].is_null(),
           "an unavailable call answers its reason and a null result");

    c.text("{\"id\": 10, \"addon\": \"swofty.mp\", \"capability\": \"race.read\", \"method\": \"hold\"}");
    expect(check::wait_for([&] {
               std::lock_guard<std::mutex> lock(m);
               return held.count(10) == 1;
           }),
           "a held call reaches the dispatcher");
    int before = dispatched;
    c.text("{\"id\": 10, \"addon\": \"swofty.mp\", \"capability\": \"race.read\", \"method\": \"echo\"}");
    a = json(c.message());
    expect(a["id"].is_null() && a["status"].as_string() == "refused" &&
               has(a["reason"].as_string(), "call 10 is still in flight") && dispatched == before,
           "a second call with an id in flight is refused without reaching the dispatcher");
    c.text("{\"id\": 11, \"addon\": \"swofty.mp\", \"capability\": \"race.read\", \"method\": \"echo\"}");
    a = json(c.message());
    expect(a["id"].as_int() == 11 && a["status"].as_string() == "ok", "another id runs meanwhile");
    Reply r10;
    {
        std::lock_guard<std::mutex> lock(m);
        r10 = held[10];
    }
    std::thread([r10] { r10(Status::busy("days advancing"), {}); }).join();
    a = json(c.message());
    expect(a["id"].as_int() == 10 && a["status"].as_string() == "busy" && a["reason"].as_string() == "days advancing",
           "a reply from another thread answers the held call");
    r10(Status::good(), "{}");
    c.text("{\"id\": 10, \"addon\": \"swofty.mp\", \"capability\": \"race.read\", \"method\": \"echo\"}");
    a = json(c.message());
    expect(a["id"].as_int() == 10 && a["status"].as_string() == "ok", "a reply answers once; then its id is free again");

    c.text("not json");
    a = json(c.message());
    expect(a["status"].as_string() == "refused" && a["id"].is_null(), "a message that is not JSON is refused");
    c.text("{\"id\": \"x\", \"method\": \"echo\"}");
    a = json(c.message());
    expect(a["status"].as_string() == "refused" && has(a["reason"].as_string(), "integer id"),
           "a call with no integer id is refused");
    c.text("{\"id\": 20}");
    a = json(c.message());
    expect(a["status"].as_string() == "refused" && has(a["reason"].as_string(), "no method"), "a call with no method is refused");

    bridge.emit("race.tick", "{\"lap\": 3}");
    a = json(c.message());
    expect(a["event"].as_string() == "race.tick" && a["data"]["lap"].as_int() == 3, "an event reaches the page");
    bridge.emit("bare", "");
    a = json(c.message());
    expect(a["event"].as_string() == "bare" && a["data"].is_null(), "an event without data carries null");

    c.raw(ws::encode_masked(ws::PING, "pp", 0x01010101));
    ws::Frame f;
    expect(c.next(f) && f.opcode == ws::PONG && f.payload == "pp", "a ping is answered with a pong");

    std::string msg = "{\"id\": 30, \"addon\": \"a\", \"capability\": \"c\", \"method\": \"echo\"}";
    c.raw(ws::encode_masked(ws::TEXT, msg.substr(0, 10), 0x0a0b0c0d, false));
    c.raw(ws::encode_masked(ws::CONTINUATION, msg.substr(10, 20), 0x0a0b0c0d, false));
    c.raw(ws::encode_masked(ws::PING, "", 0x0a0b0c0d));
    c.raw(ws::encode_masked(ws::CONTINUATION, msg.substr(30), 0x0a0b0c0d, true));
    expect(c.next(f) && f.opcode == ws::PONG, "a ping between fragments is answered");
    a = json(c.message());
    expect(a["id"].as_int() == 30 && a["status"].as_string() == "ok", "a fragmented message is one call");

    {
        Client second;
        expect(second.open(port), "a second page (no Origin) connects");
        bridge.emit("both", "1");
        expect(json(second.message())["event"].as_string() == "both" && json(c.message())["event"].as_string() == "both",
               "an event reaches every page");
        {
            std::lock_guard<std::mutex> lock(m);
            held.erase(10);
        }
        second.text("{\"id\": 10, \"addon\": \"swofty.mp\", \"capability\": \"race.read\", \"method\": \"hold\"}");
        expect(check::wait_for([&] {
                   std::lock_guard<std::mutex> lock(m);
                   return held.count(10) == 1;
               }),
               "ids are per connection: page two may use an id page one used");
        c.text("{\"id\": 10, \"addon\": \"swofty.mp\", \"capability\": \"race.read\", \"method\": \"echo\"}");
        expect(json(c.message())["status"].as_string() == "ok", "page one's id 10 is not page two's");
        Reply r;
        {
            std::lock_guard<std::mutex> lock(m);
            r = held[10];
        }
        r(Status::good(), "{\"to\":\"two\"}");
        a = json(second.message());
        expect(a["id"].as_int() == 10 && a["result"]["to"].as_string() == "two", "an answer goes only to its own page");
    }
    expect(check::wait_for([&] { return bridge.connections() == 1; }), "a closed page leaves the bridge");

    {
        Client bad;
        expect(bad.open(port), "a third page connects");
        bad.raw(ws::encode(ws::TEXT, "{\"id\": 1}"));
        ws::Frame close;
        expect(bad.next(close) && close.opcode == ws::CLOSE && close.payload == std::string("\x03\xea", 2),
               "an unmasked frame from a page closes it with 1002");
    }
    {
        Client closer;
        expect(closer.open(port), "a fourth page connects");
        closer.raw(ws::encode_masked(ws::CLOSE, std::string("\x03\xe8", 2), 0x55555555));
        ws::Frame close;
        expect(closer.next(close) && close.opcode == ws::CLOSE && close.payload == std::string("\x03\xe8", 2),
               "a close is echoed");
    }

    bridge.stop();
    expect(net::connect_loopback(port, 300) == net::INVALID, "a stopped bridge listens no more");
    net::close(taken);
    return check::done("f1m bridge");
}
