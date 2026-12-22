#pragma once
#include <atomic>
#include <chrono>
#include <cstdint>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <string_view>
#include <thread>
#include <vector>

#include "net.hpp"
#include "status.hpp"

// The bridge to the JS std (std.native in game): ONE WebSocket server on 127.0.0.1, the first free port of a range
// (47830-47839 in the game), at /swofty/std/hello; a plain GET of that path answers the hello as JSON, so a probe can
// tell it is ours. It refuses any request with a web page's Origin (http or https), so a web page can't drive it;
// Gameface pages send none of those. The transport is internal (STD-native.md): the JS std is its only client.
//
// A call is a text message {"id": <integer>, "addon": "<id>", "capability": "<name>", "method": "<name>",
// "args": <JSON>}; its answer is {"id": <id>, "status": "ok" | "unavailable" | "busy" | "refused" | "failed",
// "reason": "<why>", "result": <JSON>}. One call per id may be in flight on a connection: a second one with that id
// is refused until the first is answered. Events go out as {"event": "<name>", "data": <JSON>}.
//
// Every message to a connection starts with "n": its number on that connection, 1 for the first and one more each time,
// so a reader can tell that one never came. The number is given as the message is written to the socket.
//
// A connection can also serve calls (the launcher's module, for plugin:<name>): the bridge hands it a call as
// {"call": {"id": <integer>, "addon", "method", "args"}} and it answers {"reply": <that id>, "status", "reason",
// "result"}. A call that waits on a connection that closes answers unavailable; one with no reply in
// RELAY_TIMEOUT_MS answers failed.
namespace f1m {

struct Call {
    int64_t id = 0;
    std::string addon, capability, method;
    // The call's args as JSON text ("null" without).
    std::string args = "null";
    // The connection it came on.
    uint64_t conn = 0;
};

// Answers a call, once, from any thread: its status and its result as JSON text (empty for null).
using Reply = std::function<void(const Status &status, const std::string &result_json)>;

class Bridge {
public:
    using Dispatch = std::function<void(const Call &call, Reply reply)>;
    using Hello = std::function<std::string()>;
    using Closed = std::function<void(uint64_t conn)>;

    static constexpr const char *HELLO_PATH = "/swofty/std/hello";
    static constexpr uint16_t FIRST_PORT = 47830;
    static constexpr uint16_t LAST_PORT = 47839;
    static constexpr size_t MAX_MESSAGE = 64u << 20;
    static constexpr size_t MAX_CONNECTIONS = 8;
    static constexpr int RELAY_TIMEOUT_MS = 60000;

    Bridge(Dispatch dispatch, Hello hello);
    ~Bridge();
    Bridge(const Bridge &) = delete;
    Bridge &operator=(const Bridge &) = delete;

    // Listens on the first free port in [first, last] and starts serving on a thread of its own. Returns the port,
    // or 0 with why set when every port is taken.
    uint16_t start(uint16_t first, uint16_t last, std::string *why);
    void stop();
    uint16_t port() const { return port_; }
    // An event to every connected page but `except`. Any thread.
    void emit(std::string_view event, std::string_view data_json, uint64_t except = 0);
    // Hands `call` to connection `conn` to answer; `reply` gets its reply. Any thread.
    void forward(uint64_t conn, const Call &call, Reply reply);
    // Runs on the bridge's thread as each connection closes. Set before start.
    void on_closed(Closed fn) { closed_ = std::move(fn); }
    size_t connections() const { return connections_.load(); }
    // Requests from web pages answered with a 403: all of them, and how many were written to the log (the first only;
    // stop() logs the total).
    size_t refused_pages() const { return refused_pages_.load(); }
    size_t logged_refusals() const { return logged_refusals_.load(); }

private:
    struct Conn;
    struct Out {
        uint64_t conn;
        bool answers;
        int64_t call;
        std::string message;
        uint64_t except = 0;
    };
    struct Relay {
        uint64_t conn;
        std::string service;
        Reply reply;
        std::chrono::steady_clock::time_point at;
    };

    void run();
    void accept_all();
    void read(Conn &c);
    void handshake(Conn &c);
    void frames(Conn &c);
    void message(Conn &c, const std::string &text);
    void answer(uint64_t conn, int64_t call, bool has_id, const Status &s, const std::string &result);
    void flush(Conn &c);
    void sweep_relays();

    Dispatch dispatch_;
    Hello hello_;
    net::Handle listener_ = net::INVALID;
    uint16_t port_ = 0;
    std::thread thread_;
    std::atomic<bool> stop_{false};
    std::atomic<size_t> connections_{0};
    std::atomic<size_t> refused_pages_{0}, logged_refusals_{0};
    std::vector<std::unique_ptr<Conn>> conns_;
    uint64_t next_conn_ = 1;
    std::mutex out_m_;
    std::vector<Out> outbox_;
    Closed closed_;
    std::mutex relay_m_;
    std::map<int64_t, Relay> relays_;
    int64_t next_relay_ = 1;
};

} // namespace f1m
