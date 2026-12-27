#include "ws.hpp"

#include <cstring>

namespace f1m::ws {

namespace {

uint32_t rol(uint32_t x, int n) { return (x << n) | (x >> (32 - n)); }

char lower(char c) { return c >= 'A' && c <= 'Z' ? static_cast<char>(c - 'A' + 'a') : c; }

bool iequal(std::string_view a, std::string_view b)
{
    if (a.size() != b.size())
        return false;
    for (size_t i = 0; i < a.size(); i++)
        if (lower(a[i]) != lower(b[i]))
            return false;
    return true;
}

std::string_view trim(std::string_view s)
{
    while (!s.empty() && (s.front() == ' ' || s.front() == '\t'))
        s.remove_prefix(1);
    while (!s.empty() && (s.back() == ' ' || s.back() == '\t' || s.back() == '\r'))
        s.remove_suffix(1);
    return s;
}

std::string frame(int opcode, std::string_view payload, bool fin, const uint8_t *mask)
{
    std::string out;
    out.push_back(static_cast<char>((fin ? 0x80 : 0) | (opcode & 0x0f)));
    uint8_t m = mask ? 0x80 : 0;
    size_t n = payload.size();
    if (n < 126) {
        out.push_back(static_cast<char>(m | n));
    } else if (n <= 0xffff) {
        out.push_back(static_cast<char>(m | 126));
        out.push_back(static_cast<char>(n >> 8));
        out.push_back(static_cast<char>(n));
    } else {
        out.push_back(static_cast<char>(m | 127));
        for (int i = 7; i >= 0; i--)
            out.push_back(static_cast<char>(static_cast<uint64_t>(n) >> (8 * i)));
    }
    if (mask) {
        out.append(reinterpret_cast<const char *>(mask), 4);
        for (size_t i = 0; i < n; i++)
            out.push_back(static_cast<char>(payload[i] ^ mask[i & 3]));
    } else {
        out.append(payload);
    }
    return out;
}

} // namespace

std::array<uint8_t, 20> sha1(std::string_view data)
{
    uint32_t h[5] = {0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0};
    std::string msg(data);
    uint64_t bits = static_cast<uint64_t>(data.size()) * 8;
    msg.push_back(static_cast<char>(0x80));
    while (msg.size() % 64 != 56)
        msg.push_back(0);
    for (int i = 7; i >= 0; i--)
        msg.push_back(static_cast<char>(bits >> (8 * i)));
    for (size_t off = 0; off < msg.size(); off += 64) {
        uint32_t w[80];
        for (int i = 0; i < 16; i++) {
            const auto *p = reinterpret_cast<const uint8_t *>(msg.data() + off + 4 * i);
            w[i] =
                static_cast<uint32_t>(p[0]) << 24 | static_cast<uint32_t>(p[1]) << 16 | static_cast<uint32_t>(p[2]) << 8 | p[3];
        }
        for (int i = 16; i < 80; i++)
            w[i] = rol(w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16], 1);
        uint32_t a = h[0], b = h[1], c = h[2], d = h[3], e = h[4];
        for (int i = 0; i < 80; i++) {
            uint32_t f, k;
            if (i < 20) {
                f = (b & c) | (~b & d);
                k = 0x5A827999;
            } else if (i < 40) {
                f = b ^ c ^ d;
                k = 0x6ED9EBA1;
            } else if (i < 60) {
                f = (b & c) | (b & d) | (c & d);
                k = 0x8F1BBCDC;
            } else {
                f = b ^ c ^ d;
                k = 0xCA62C1D6;
            }
            uint32_t t = rol(a, 5) + f + e + k + w[i];
            e = d;
            d = c;
            c = rol(b, 30);
            b = a;
            a = t;
        }
        h[0] += a;
        h[1] += b;
        h[2] += c;
        h[3] += d;
        h[4] += e;
    }
    std::array<uint8_t, 20> out{};
    for (int i = 0; i < 20; i++)
        out[i] = static_cast<uint8_t>(h[i / 4] >> (24 - 8 * (i % 4)));
    return out;
}

std::string base64(const uint8_t *data, size_t len)
{
    static const char ALPHABET[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    std::string out;
    for (size_t i = 0; i < len; i += 3) {
        uint32_t v = static_cast<uint32_t>(data[i]) << 16;
        if (i + 1 < len)
            v |= static_cast<uint32_t>(data[i + 1]) << 8;
        if (i + 2 < len)
            v |= data[i + 2];
        out.push_back(ALPHABET[v >> 18 & 63]);
        out.push_back(ALPHABET[v >> 12 & 63]);
        out.push_back(i + 1 < len ? ALPHABET[v >> 6 & 63] : '=');
        out.push_back(i + 2 < len ? ALPHABET[v & 63] : '=');
    }
    return out;
}

bool unbase64(std::string_view text, std::string *out)
{
    out->clear();
    out->reserve(text.size() / 4 * 3);
    uint32_t v = 0;
    int bits = 0;
    size_t pad = 0;
    for (char c : text) {
        int d;
        if (c >= 'A' && c <= 'Z')
            d = c - 'A';
        else if (c >= 'a' && c <= 'z')
            d = c - 'a' + 26;
        else if (c >= '0' && c <= '9')
            d = c - '0' + 52;
        else if (c == '+')
            d = 62;
        else if (c == '/')
            d = 63;
        else if (c == '=') {
            pad++;
            continue;
        } else
            return false;
        if (pad)
            return false;
        v = v << 6 | static_cast<uint32_t>(d);
        bits += 6;
        if (bits >= 8) {
            bits -= 8;
            out->push_back(static_cast<char>(v >> bits & 0xff));
        }
    }
    return pad <= 2 && bits < 6;
}

std::string accept_key(std::string_view client_key)
{
    std::string s(trim(client_key));
    s += "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
    auto digest = sha1(s);
    return base64(digest.data(), digest.size());
}

std::string Request::header(std::string_view name) const
{
    for (const auto &[k, v] : headers)
        if (iequal(k, name))
            return v;
    return {};
}

std::string Request::path() const { return target.substr(0, target.find('?')); }

long parse_request(std::string_view buf, Request &out, size_t max_head)
{
    auto end = buf.find("\r\n\r\n");
    if (end == std::string_view::npos)
        return buf.size() > max_head ? -1 : 0;
    if (end + 4 > max_head)
        return -1;
    std::string_view head = buf.substr(0, end);
    out = Request{};
    auto eol = head.find("\r\n");
    std::string_view line = head.substr(0, eol);
    auto s1 = line.find(' ');
    auto s2 = s1 == std::string_view::npos ? s1 : line.find(' ', s1 + 1);
    if (s1 == std::string_view::npos || s2 == std::string_view::npos)
        return -1;
    out.method = std::string(line.substr(0, s1));
    out.target = std::string(line.substr(s1 + 1, s2 - s1 - 1));
    out.version = std::string(line.substr(s2 + 1));
    if (out.method.empty() || out.target.empty() || out.version.rfind("HTTP/1.", 0) != 0)
        return -1;
    while (eol != std::string_view::npos) {
        head.remove_prefix(eol + 2);
        eol = head.find("\r\n");
        std::string_view h = head.substr(0, eol);
        auto colon = h.find(':');
        if (colon == std::string_view::npos || colon == 0)
            return -1;
        out.headers.emplace_back(std::string(trim(h.substr(0, colon))), std::string(trim(h.substr(colon + 1))));
    }
    return static_cast<long>(end + 4);
}

bool loopback_origin(std::string_view origin)
{
    origin = trim(origin);
    constexpr std::string_view scheme = "http://";
    if (origin.size() < scheme.size() || !iequal(origin.substr(0, scheme.size()), scheme))
        return false;
    origin.remove_prefix(scheme.size());
    size_t from = origin.starts_with('[') ? origin.find(']') : 0;
    if (from == std::string_view::npos)
        return false;
    std::string_view host = origin;
    if (auto colon = origin.find(':', from); colon != std::string_view::npos) {
        std::string_view port = origin.substr(colon + 1);
        if (port.empty() || port.size() > 5)
            return false;
        for (char ch : port)
            if (ch < '0' || ch > '9')
                return false;
        host = origin.substr(0, colon);
    }
    return iequal(host, "127.0.0.1") || iequal(host, "localhost") || host == "[::1]";
}

bool browser_origin(std::string_view origin)
{
    origin = trim(origin);
    auto starts = [&](std::string_view p) { return origin.size() >= p.size() && iequal(origin.substr(0, p.size()), p); };
    // A sandboxed frame on any page sends null.
    if (iequal(origin, "null") || iequal(origin.substr(0, origin.find("://")), "chrome-extension") ||
        iequal(origin.substr(0, origin.find("://")), "moz-extension"))
        return true;
    if (!starts("http://") && !starts("https://"))
        return false;
    return !loopback_origin(origin);
}

bool has_token(std::string_view value, std::string_view token)
{
    while (!value.empty()) {
        auto comma = value.find(',');
        if (iequal(trim(value.substr(0, comma)), token))
            return true;
        if (comma == std::string_view::npos)
            break;
        value.remove_prefix(comma + 1);
    }
    return false;
}

long decode(std::string_view buf, Frame &out, bool require_mask, size_t max_payload)
{
    if (buf.size() < 2)
        return 0;
    auto b0 = static_cast<uint8_t>(buf[0]), b1 = static_cast<uint8_t>(buf[1]);
    if (b0 & 0x70)
        return -1;
    int opcode = b0 & 0x0f;
    bool fin = b0 & 0x80, masked = b1 & 0x80;
    if (require_mask && !masked)
        return -1;
    if ((opcode >= 3 && opcode <= 7) || opcode > 10)
        return -1;
    uint64_t len = b1 & 0x7f;
    size_t at = 2;
    if (len == 126) {
        if (buf.size() < 4)
            return 0;
        len = static_cast<uint64_t>(static_cast<uint8_t>(buf[2])) << 8 | static_cast<uint8_t>(buf[3]);
        at = 4;
    } else if (len == 127) {
        if (buf.size() < 10)
            return 0;
        len = 0;
        for (int i = 0; i < 8; i++)
            len = len << 8 | static_cast<uint8_t>(buf[2 + i]);
        at = 10;
    }
    if (opcode >= CLOSE && (len > 125 || !fin))
        return -1;
    if (len > max_payload)
        return -1;
    uint8_t mask[4] = {};
    if (masked) {
        if (buf.size() < at + 4)
            return 0;
        std::memcpy(mask, buf.data() + at, 4);
        at += 4;
    }
    if (buf.size() < at + len)
        return 0;
    out.fin = fin;
    out.opcode = opcode;
    out.payload.assign(buf.data() + at, static_cast<size_t>(len));
    if (masked)
        for (size_t i = 0; i < out.payload.size(); i++)
            out.payload[i] = static_cast<char>(out.payload[i] ^ mask[i & 3]);
    return static_cast<long>(at + len);
}

std::string encode(int opcode, std::string_view payload, bool fin) { return frame(opcode, payload, fin, nullptr); }

std::string encode_masked(int opcode, std::string_view payload, uint32_t mask, bool fin)
{
    uint8_t m[4] = {static_cast<uint8_t>(mask >> 24), static_cast<uint8_t>(mask >> 16), static_cast<uint8_t>(mask >> 8),
                    static_cast<uint8_t>(mask)};
    return frame(opcode, payload, fin, m);
}

} // namespace f1m::ws
