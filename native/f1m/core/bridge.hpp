#pragma once
#include <atomic>
#include <cstdint>
#include <functional>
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
namespace f1m {

struct Call {
    int64_t id = 0;
    std::string addon, capability, method;
    // The call's args as JSON text ("null" without).
    std::string args = "null";
};

// Answers a call, once, from any thread: its status and its result as JSON text (empty for null).
using Reply = std::function<void(const Status &status, const std::string &result_json)>;

class Bridge {
public:
    using Dispatch = std::function<void(const Call &call, Reply reply)>;
    using Hello = std::function<std::string()>;

    static constexpr const char *HELLO_PATH = "/swofty/std/hello";
    static constexpr uint16_t FIRST_PORT = 47830;
    static constexpr uint16_t LAST_PORT = 47839;
    static constexpr size_t MAX_MESSAGE = 64u << 20;
    static constexpr size_t MAX_CONNECTIONS = 8;

    Bridge(Dispatch dispatch, Hello hello);
    ~Bridge();
    Bridge(const Bridge &) = delete;
    Bridge &operator=(const Bridge &) = delete;

    // Listens on the first free port in [first, last] and starts serving on a thread of its own. Returns the port,
    // or 0 with why set when every port is taken.
    uint16_t start(uint16_t first, uint16_t last, std::string *why);
    void stop();
    uint16_t port() const { return port_; }
    // An event to every connected page. Any thread.
    void emit(std::string_view event, std::string_view data_json);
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
    };

    void run();
    void accept_all();
    void read(Conn &c);
    void handshake(Conn &c);
    void frames(Conn &c);
    void message(Conn &c, const std::string &text);
    void answer(uint64_t conn, int64_t call, bool has_id, const Status &s, const std::string &result);
    void flush(Conn &c);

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
};

} // namespace f1m
