#pragma once

#include <cstddef>
#include <cstdint>
#include <cstring>

// The load-stall report's line about Thrustmaster's own library (stall_report.cpp). When that library reports a device
// change, F1 25 reads its device list again and closes each Thrustmaster device missing from it. Twice in a multiplayer
// room that close never came back: the job thread waited under `talk` in tm_api_lib_x64.dll and the main thread for the
// job (Steam 1.0.145 and EA 1.0.145, two versions of the library).
//
// The close is known by its code, since its address differs in each build: the game's wrapper calls its sender with
// command 9 and a 4 byte payload, the device's handle. No other call in the Steam exe has these bytes.

namespace runtime::stall_wheel {

constexpr const char *kLibrary = "tm_api_lib_x64.dll";
constexpr const char *kEntry = "talk";
constexpr int kGameFrames = 4;

// lea r8d,[r9+4]; lea ecx,[r9+9]; call rel32
constexpr uint8_t kClose[] = {0x45, 0x8d, 0x41, 0x04, 0x41, 0x8d, 0x49, 0x09, 0xe8};
constexpr size_t kCloseCall = sizeof kClose + 4;

// `code` holds the kCloseCall bytes that end at a frame's return address.
inline bool close_call(const uint8_t *code) { return !std::memcmp(code, kClose, sizeof kClose); }

struct Frame {
    bool library = false, game = false, close = false;
    const char *entry = nullptr;
};

enum class Call { none, other, close };

// What F1 25 asked the library for on the stack `f`, innermost frame first; none when no game code called it.
inline Call call_of(const Frame *f, int n)
{
    for (int i = 0; i + 1 < n; i++) {
        if (!f[i].library || !f[i].entry || std::strcmp(f[i].entry, kEntry) != 0 || !f[i + 1].game)
            continue;
        for (int g = i + 1; g < n && g <= i + kGameFrames && f[g].game; g++)
            if (f[g].close)
                return Call::close;
        return Call::other;
    }
    return Call::none;
}

inline const char *text(Call c)
{
    return c == Call::close ? "waits in Thrustmaster's own library (tm_api_lib_x64.dll): F1 25 is closing a Thrustmaster device"
                            : "waits in Thrustmaster's own library (tm_api_lib_x64.dll), called by F1 25";
}

}
