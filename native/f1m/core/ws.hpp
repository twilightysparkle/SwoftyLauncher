#pragma once
#include <array>
#include <cstddef>
#include <cstdint>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

// What the bridge needs of HTTP/1.1 and WebSocket (RFC 6455): the upgrade request, the accept key and frames.
namespace f1m::ws {

std::array<uint8_t, 20> sha1(std::string_view data);
std::string base64(const uint8_t *data, size_t len);
// The bytes of standard base64 text (padding optional), or false when it is not base64.
bool unbase64(std::string_view text, std::string *out);
// Sec-WebSocket-Accept for a client's Sec-WebSocket-Key.
std::string accept_key(std::string_view client_key);

struct Request {
    std::string method, target, version;
    std::vector<std::pair<std::string, std::string>> headers;
    // The value of the header `name` (any case), empty when absent.
    std::string header(std::string_view name) const;
    // The target without its query.
    std::string path() const;
};

// Parses the request head at the start of buf: 0 while it is incomplete, -1 when it is malformed or longer than
// max_head, else how many bytes the head took.
long parse_request(std::string_view buf, Request &out, size_t max_head = 16384);
// Whether an Origin header is the game's own page on this machine: http://127.0.0.1, http://localhost or http://[::1],
// with or without a port and nothing after it (the game's WebSocket sends one of these).
bool loopback_origin(std::string_view origin);
// Whether an Origin header is a browser's: a web page's (http or https, any case) other than a loopback one, null, or an
// extension's. The bridge refuses those.
bool browser_origin(std::string_view origin);
// Whether a comma list header value (Connection: keep-alive, Upgrade) has `token`, any case.
bool has_token(std::string_view value, std::string_view token);

enum Opcode : int { CONTINUATION = 0, TEXT = 1, BINARY = 2, CLOSE = 8, PING = 9, PONG = 10 };

struct Frame {
    bool fin = true;
    int opcode = TEXT;
    std::string payload;
};

// Decodes one frame at the start of buf: 0 while it is incomplete, -1 for a protocol error (an unmasked client
// frame when require_mask, reserved bits, a control frame over 125 bytes or fragmented, a payload over max_payload),
// else how many bytes it took.
long decode(std::string_view buf, Frame &out, bool require_mask, size_t max_payload);
// A server frame (never masked).
std::string encode(int opcode, std::string_view payload, bool fin = true);
// A client frame, masked with `mask`.
std::string encode_masked(int opcode, std::string_view payload, uint32_t mask, bool fin = true);

} // namespace f1m::ws
