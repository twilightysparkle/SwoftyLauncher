#pragma once

#include <cstring>

// The load-stall report's line about NVIDIA Smooth Motion (stall_report.cpp), whose library is NvPresent64.dll. Its
// pacer thread presents for the game, and on the way DXGI changes the game's window, which waits for the thread that
// owns the window. In every freeze seen, the game's frame thread waited in NvPresent64.dll at that moment.
//
// sl.dlss_g.dll is on the pacer's stack with frame generation off in the game's settings too, so it only shows which
// way the present went.

namespace runtime::stall_present {

constexpr const char *kLayer = "NvPresent64.dll";
constexpr const char *kStreamline = "sl.dlss_g.dll";
constexpr const char *kWindow = "win32u.dll";
constexpr const char *kDxgi = "dxgi.dll";

enum class Part { other, system, window_call, dxgi, streamline, layer, game };

// Whether `entry`, an export of win32u.dll, changes a window.
inline bool changes_window(const char *entry)
{
    return entry && (!std::strncmp(entry, "NtUserSetWindowLong", 19) || !std::strcmp(entry, "NtUserSetWindowPos"));
}

// Whether the stack `f`, innermost frame first, is the layer's present stopped in a window change.
inline bool presents(const Part *f, int n)
{
    constexpr Part way[] = {Part::dxgi, Part::streamline, Part::layer};
    if (n < 1 || f[0] != Part::window_call)
        return false;
    int seen = 0;
    for (int i = 1; i < n && seen < 3; i++)
        seen += f[i] == way[seen];
    return seen == 3;
}

// Whether the game's own code called the layer and waits in it.
inline bool waits(const Part *f, int n)
{
    int i = 0;
    while (i < n && f[i] == Part::system)
        i++;
    if (i == 0 || i == n || f[i] != Part::layer)
        return false;
    while (i < n && f[i] == Part::layer)
        i++;
    return i < n && f[i] == Part::game;
}

}
