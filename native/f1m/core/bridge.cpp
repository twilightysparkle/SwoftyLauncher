#include "bridge.hpp"

#include <algorithm>
#include <optional>
#include <set>

#include <swofty/json.hpp>

#include "crash.hpp"
#include "load.hpp"
#include "log.hpp"
#include "ws.hpp"

namespace f1m {

struct Bridge::Conn {
    uint64_t id = 0;
    net::Handle h = net::INVALID;
    bool ws = false;
    bool closing = false;
    bool dead = false;
    std::string in, out, partial;
    int partial_op = -1;
    // The number of the last message sent.
    uint64_t sent = 0;
    std::set<int64_t> in_flight;
};

namespace {

std::string http(int code, const char *status, std::string_view type, std::string_view body)
{
    std::string r = "HTTP/1.1 " + std::to_string(code) + " " + status + "\r\n";
    r += "Content-Type: ";
    r += type;
    r += "\r\nContent-Length: " + std::to_string(body.size()) + "\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
    r += body;
    return r;
}

std::optional<Code> code_from(std::string_view name)
{
    for (Code c : {Code::ok, Code::unavailable, Code::busy, Code::refused, Code::failed})
        if (name == code_name(c))
            return c;
    return std::nullopt;
}

// A message, a JSON object with a field at least, with its number as the first one.
std::string numbered(uint64_t n, std::string_view message)
{
    return "{\"n\":" + std::to_string(n) + "," + std::string(message.substr(1));
}

std::string refusal(std::string_view why)
{
    swofty::json::Object o;
    o["error"] = std::string(why);
    return swofty::json::dump(swofty::json::Value(std::move(o)));
}

} // namespace

Bridge::Bridge(Dispatch dispatch, Hello hello) : dispatch_(std::move(dispatch)), hello_(std::move(hello)) {}

Bridge::~Bridge() { stop(); }

uint16_t Bridge::start(uint16_t first, uint16_t last, std::string *why)
{
    if (thread_.joinable())
        return port_;
    std::string taken;
    for (uint32_t p = first; p <= last; p++) {
        std::string w;
        net::Handle h = net::listen_loopback(static_cast<uint16_t>(p), &w);
        if (h != net::INVALID) {
            listener_ = h;
            port_ = static_cast<uint16_t>(p);
            break;
        }
        taken += (taken.empty() ? "" : "; ") + w;
    }
    if (listener_ == net::INVALID) {
        if (why)
            *why = "no free port in " + std::to_string(first) + "-" + std::to_string(last) + " (" + taken + ")";
        return 0;
    }
    stop_ = false;
    thread_ = std::thread([this] { run(); });
    return port_;
}

void Bridge::stop()
{
    stop_ = true;
    if (thread_.joinable())
        thread_.join();
    for (auto &c : conns_)
        net::close(c->h);
    conns_.clear();
    connections_ = 0;
    sweep_relays();
    if (refused_pages_ > 1)
        log().line("bridge: refused %zu requests from web pages in this session", refused_pages_.load());
    net::close(listener_);
    listener_ = net::INVALID;
}

void Bridge::emit(std::string_view event, std::string_view data_json, uint64_t except)
{
    std::string msg = "{\"event\":" + swofty::json::dump(swofty::json::Value(std::string(event))) +
                      ",\"data\":" + (data_json.empty() ? std::string("null") : std::string(data_json)) + "}";
    std::lock_guard<std::mutex> lock(out_m_);
    outbox_.push_back({0, false, 0, std::move(msg), except});
}

void Bridge::forward(uint64_t conn, const Call &call, Reply reply)
{
    int64_t id = 0;
    std::string service = call.capability.rfind("plugin:", 0) == 0 ? call.capability.substr(7) : call.capability;
    {
        std::lock_guard<std::mutex> lock(relay_m_);
        id = next_relay_++;
        relays_[id] = {conn, std::move(service), std::move(reply), std::chrono::steady_clock::now()};
    }
    swofty::json::Error err;
    swofty::json::Object o;
    o["id"] = id;
    o["addon"] = call.addon;
    o["method"] = call.method;
    o["args"] = swofty::json::parse(call.args, &err);
    swofty::json::Object wrap;
    wrap["call"] = std::move(o);
    std::string msg = swofty::json::dump(swofty::json::Value(std::move(wrap)));
    std::lock_guard<std::mutex> lock(out_m_);
    outbox_.push_back({conn, false, 0, std::move(msg)});
}

void Bridge::sweep_relays()
{
    std::vector<std::pair<Reply, Status>> ended;
    auto now = std::chrono::steady_clock::now();
    {
        std::lock_guard<std::mutex> lock(relay_m_);
        for (auto it = relays_.begin(); it != relays_.end();) {
            Relay &r = it->second;
            bool open = std::any_of(conns_.begin(), conns_.end(), [&](const std::unique_ptr<Conn> &c) {
                return c->id == r.conn && c->ws && !c->dead && !c->closing;
            });
            if (!open)
                ended.emplace_back(std::move(r.reply),
                                   Status::unavailable(r.service + " closed its connection before it answered"));
            else if (now - r.at > std::chrono::milliseconds(RELAY_TIMEOUT_MS))
                ended.emplace_back(std::move(r.reply), Status::failed(r.service + " did not answer in " +
                                                                      std::to_string(RELAY_TIMEOUT_MS / 1000) + " s"));
            else {
                ++it;
                continue;
            }
            it = relays_.erase(it);
        }
    }
    for (auto &[reply, s] : ended)
        reply(s, {});
}

void Bridge::answer(uint64_t conn, int64_t call, bool has_id, const Status &s, const std::string &result)
{
    swofty::json::Object o;
    o["id"] = has_id ? swofty::json::Value(call) : swofty::json::Value(nullptr);
    o["status"] = std::string(code_name(s.code));
    if (!s.ok())
        o["reason"] = s.reason;
    std::string head = swofty::json::dump(swofty::json::Value(std::move(o)));
    head.pop_back();
    head += ",\"result\":" + (result.empty() ? std::string("null") : result) + "}";
    std::lock_guard<std::mutex> lock(out_m_);
    outbox_.push_back({conn, has_id, call, std::move(head)});
}

void Bridge::accept_all()
{
    for (;;) {
        net::Handle h = net::accept(listener_);
        if (h == net::INVALID)
            return;
        if (conns_.size() >= MAX_CONNECTIONS) {
            net::close(h);
            log().line("bridge: refused a connection: %zu are open already", conns_.size());
            continue;
        }
        auto c = std::make_unique<Conn>();
        c->id = next_conn_++;
        c->h = h;
        conns_.push_back(std::move(c));
        connections_ = conns_.size();
    }
}

void Bridge::read(Conn &c)
{
    char buf[65536];
    for (;;) {
        bool blocked = false;
        long n = net::recv(c.h, buf, sizeof buf, &blocked);
        if (n > 0) {
            c.in.append(buf, static_cast<size_t>(n));
            if (c.in.size() > MAX_MESSAGE + 64) {
                c.dead = true;
                return;
            }
            continue;
        }
        if (n == 0 || !blocked)
            c.dead = true;
        return;
    }
}

void Bridge::handshake(Conn &c)
{
    ws::Request req;
    long used = ws::parse_request(c.in, req);
    if (used == 0)
        return;
    c.closing = true;
    if (used < 0) {
        c.out += http(400, "Bad Request", "application/json", refusal("not an HTTP request"));
        return;
    }
    c.in.erase(0, static_cast<size_t>(used));
    crash::note_bridge_request();
    if (ws::browser_origin(req.header("Origin"))) {
        if (refused_pages_++ == 0) {
            logged_refusals_++;
            log().line("bridge: refused a request from the web page %s (further ones are counted, not logged)",
                       req.header("Origin").c_str());
        }
        c.out += http(403, "Forbidden", "application/json", refusal("web pages may not use the Swofty Std bridge"));
        return;
    }
    if (req.path() != HELLO_PATH) {
        c.out += http(404, "Not Found", "application/json", refusal("not found"));
        return;
    }
    if (req.method != "GET") {
        c.out += http(405, "Method Not Allowed", "application/json", refusal("only GET"));
        return;
    }
    if (!ws::has_token(req.header("Upgrade"), "websocket") || !ws::has_token(req.header("Connection"), "upgrade")) {
        c.out += http(200, "OK", "application/json", hello_ ? hello_() : std::string("{}"));
        return;
    }
    std::string key = req.header("Sec-WebSocket-Key");
    if (key.empty() || req.header("Sec-WebSocket-Version") != "13") {
        c.out += http(400, "Bad Request", "application/json", refusal("a WebSocket upgrade needs a key and version 13"));
        return;
    }
    c.closing = false;
    c.ws = true;
    c.out += "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: " +
             ws::accept_key(key) + "\r\n\r\n";
}

void Bridge::frames(Conn &c)
{
    while (!c.closing) {
        ws::Frame f;
        long used = ws::decode(c.in, f, true, MAX_MESSAGE);
        if (used == 0)
            return;
        if (used < 0) {
            c.out += ws::encode(ws::CLOSE, std::string("\x03\xea", 2));
            c.closing = true;
            return;
        }
        c.in.erase(0, static_cast<size_t>(used));
        switch (f.opcode) {
        case ws::PING:
            c.out += ws::encode(ws::PONG, f.payload);
            break;
        case ws::PONG:
            break;
        case ws::CLOSE:
            c.out += ws::encode(ws::CLOSE, f.payload.substr(0, 2));
            c.closing = true;
            return;
        case ws::TEXT:
        case ws::BINARY:
            if (c.partial_op >= 0) {
                c.out += ws::encode(ws::CLOSE, std::string("\x03\xea", 2));
                c.closing = true;
                return;
            }
            if (f.fin) {
                message(c, f.payload);
            } else {
                c.partial = std::move(f.payload);
                c.partial_op = f.opcode;
            }
            break;
        case ws::CONTINUATION:
            if (c.partial_op < 0 || c.partial.size() + f.payload.size() > MAX_MESSAGE) {
                c.out += ws::encode(ws::CLOSE, std::string("\x03\xea", 2));
                c.closing = true;
                return;
            }
            c.partial += f.payload;
            if (f.fin) {
                std::string whole = std::move(c.partial);
                c.partial.clear();
                c.partial_op = -1;
                message(c, whole);
            }
            break;
        }
    }
}

void Bridge::message(Conn &c, const std::string &text)
{
    swofty::json::Error err;
    const swofty::json::Value doc = swofty::json::parse(text, &err);
    if (!err.ok() || !doc.is_object()) {
        answer(c.id, 0, false, Status::refused("not a call: the message is not a JSON object"), {});
        return;
    }
    if (!doc["id"].is_int() && !doc.contains("reply")) {
        answer(c.id, 0, false, Status::refused("not a call: it has no integer id"), {});
        return;
    }
    if (const auto *rid = doc.find("reply")) {
        Reply r;
        if (rid->is_int()) {
            std::lock_guard<std::mutex> lock(relay_m_);
            auto it = relays_.find(rid->as_int());
            if (it != relays_.end() && it->second.conn == c.id) {
                r = std::move(it->second.reply);
                relays_.erase(it);
            }
        }
        if (!r) {
            answer(c.id, 0, false, Status::refused("not a reply: no call of this connection waits on that reply id"), {});
            return;
        }
        Status s = Status::failed("the service answered an unknown status");
        if (auto code = code_from(doc["status"].as_string()))
            s = {*code, *code == Code::ok ? std::string() : std::string(doc["reason"].as_string())};
        const auto *result = doc.find("result");
        r(s, result && !result->is_null() ? swofty::json::dump(*result) : std::string());
        return;
    }
    int64_t id = doc["id"].as_int();
    if (c.in_flight.count(id)) {
        answer(c.id, id, false, Status::refused("call " + std::to_string(id) + " is still in flight"), {});
        return;
    }
    if (!doc["method"].is_string()) {
        answer(c.id, id, false, Status::refused("not a call: it has no method"), {});
        return;
    }
    Call call;
    call.id = id;
    call.conn = c.id;
    call.addon = std::string(doc["addon"].as_string());
    call.capability = std::string(doc["capability"].as_string());
    call.method = std::string(doc["method"].as_string());
    if (const auto *args = doc.find("args"))
        call.args = swofty::json::dump(*args);
    c.in_flight.insert(id);
    auto once = std::make_shared<std::atomic<bool>>(false);
    uint64_t conn = c.id;
    Reply reply = [this, conn, id, once](const Status &s, const std::string &result) {
        if (once->exchange(true))
            return;
        answer(conn, id, true, s, result);
    };
    if (dispatch_)
        dispatch_(call, std::move(reply));
    else
        reply(Status::unavailable("the bridge has no dispatcher"), {});
}

void Bridge::flush(Conn &c)
{
    while (!c.out.empty()) {
        bool blocked = false;
        long n = net::send(c.h, c.out.data(), c.out.size(), &blocked);
        if (n > 0) {
            c.out.erase(0, static_cast<size_t>(n));
            continue;
        }
        if (!blocked)
            c.dead = true;
        return;
    }
    if (c.closing)
        c.dead = true;
}

void Bridge::run()
{
    while (!stop_) {
        bridge_cpu_us = thread_cpu_us();
        std::vector<net::PollItem> items(1 + conns_.size());
        items[0].h = listener_;
        for (size_t i = 0; i < conns_.size(); i++) {
            items[i + 1].h = conns_[i]->h;
            items[i + 1].want_write = !conns_[i]->out.empty();
        }
        net::poll(items, 20);
        if (items[0].readable)
            accept_all();
        for (size_t i = 0; i < conns_.size() && i + 1 < items.size(); i++) {
            Conn &c = *conns_[i];
            if (items[i + 1].broken)
                c.dead = true;
            if (items[i + 1].readable && !c.dead) {
                read(c);
                if (!c.ws && !c.closing)
                    handshake(c);
                if (c.ws)
                    frames(c);
            }
        }
        std::vector<Out> out;
        {
            std::lock_guard<std::mutex> lock(out_m_);
            out.swap(outbox_);
        }
        for (auto &o : out) {
            for (auto &c : conns_) {
                if (!c->ws || (o.conn && c->id != o.conn) || (o.except && c->id == o.except))
                    continue;
                if (o.answers)
                    c->in_flight.erase(o.call);
                if (!c->closing)
                    c->out += ws::encode(ws::TEXT, numbered(++c->sent, o.message));
            }
        }
        for (auto &c : conns_)
            if (!c->dead && !c->out.empty())
                flush(*c);
            else if (c->closing && c->out.empty())
                c->dead = true;
        std::vector<uint64_t> closed;
        auto gone = std::remove_if(conns_.begin(), conns_.end(), [&](const std::unique_ptr<Conn> &c) {
            if (c->dead) {
                net::close(c->h);
                if (c->ws)
                    closed.push_back(c->id);
            }
            return c->dead;
        });
        conns_.erase(gone, conns_.end());
        connections_ = conns_.size();
        if (closed_)
            for (uint64_t id : closed)
                closed_(id);
        sweep_relays();
    }
}

} // namespace f1m
