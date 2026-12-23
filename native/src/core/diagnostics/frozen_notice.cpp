#include "core/apply/moments.hpp"
#include "core/diagnostics/frozen_notice.hpp"
#include "core/diagnostics/frozen_notice_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <algorithm>
#include <atomic>
#include <cstdio>
#include <cwchar>
#include <string>

// swofty\frozen.json is written again at every poll while the game is frozen and removed once it draws a frame, so a
// reader takes one that stopped being written, as when Windows ended the game, as no freeze.
//
// The line over the game is a window of its own on a thread of its own: the game's window and its Present belong to
// threads that no longer run. It has no owner window, takes no focus and no clicks, and asks the game's window nothing
// that waits for an answer. A game in exclusive full screen covers it. Nothing here closes the game.

namespace {

namespace fn = runtime::frozen_notice;

constexpr const wchar_t *CLASS_NAME = L"SwoftyFrozenNotice";
constexpr const wchar_t *TEXT = L"F1 25 seems to have frozen. If nothing happens for another minute, you can close it.";
constexpr const wchar_t *ROOM_TEXT =
    L"F1 25 seems to have frozen. If nothing happens for another minute, you can close it. The room stays open.";
constexpr UINT TICK_MS = 250;

fn::Judge judge;
bool told = false;
bool room = false;
std::atomic<bool> wanted{false};
std::atomic<bool> showing{false};

std::wstring file() { return runtime::swofty_root() + L"frozen.json"; }

BOOL CALLBACK larger(HWND w, LPARAM out)
{
    DWORD pid = 0;
    GetWindowThreadProcessId(w, &pid);
    RECT r{}, best{};
    wchar_t name[64] = {};
    GetClassNameW(w, name, 64);
    if (pid != GetCurrentProcessId() || !std::wcscmp(name, CLASS_NAME) || !GetWindowRect(w, &r))
        return TRUE;
    HWND &found = *reinterpret_cast<HWND *>(out);
    if (found)
        GetWindowRect(found, &best);
    if (r.right - r.left >= 320 && (r.right - r.left) * (r.bottom - r.top) > (best.right - best.left) * (best.bottom - best.top))
        found = w;
    return TRUE;
}

// Windows puts a window of class Ghost in place of one that stopped answering.
bool game_in_front()
{
    HWND front = GetForegroundWindow();
    DWORD pid = 0;
    wchar_t name[16] = {};
    if (!front)
        return true;
    GetWindowThreadProcessId(front, &pid);
    GetClassNameW(front, name, 16);
    return pid == GetCurrentProcessId() || !std::wcscmp(name, L"Ghost");
}

int text_height(const RECT &game) { return std::max<int>(16, int(game.bottom - game.top) / 40); }

HFONT font(int height)
{
    return CreateFontW(-height, 0, 0, 0, FW_SEMIBOLD, FALSE, FALSE, FALSE, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
                       CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, DEFAULT_PITCH, L"Segoe UI");
}

void place(HWND wnd, HWND game)
{
    RECT r{};
    if (!game_in_front() || IsIconic(game) || !GetWindowRect(game, &r)) {
        ShowWindow(wnd, SW_HIDE);
        return;
    }
    int height = text_height(r);
    SIZE size{};
    if (HDC dc = GetDC(wnd)) {
        HFONT f = font(height);
        HGDIOBJ old = SelectObject(dc, f);
        const wchar_t *text = room ? ROOM_TEXT : TEXT;
        GetTextExtentPoint32W(dc, text, int(std::wcslen(text)), &size);
        SelectObject(dc, old);
        DeleteObject(f);
        ReleaseDC(wnd, dc);
    }
    int w = size.cx + height * 2, h = height * 2;
    SetWindowPos(wnd, HWND_TOPMOST, r.left + (r.right - r.left - w) / 2, r.top + (r.bottom - r.top) / 12, w, h,
                 SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

void paint(HWND wnd)
{
    PAINTSTRUCT ps;
    HDC dc = BeginPaint(wnd, &ps);
    RECT r{};
    GetClientRect(wnd, &r);
    FillRect(dc, &r, static_cast<HBRUSH>(GetStockObject(BLACK_BRUSH)));
    HFONT f = font(std::max<int>(16, int(r.bottom) / 2));
    HGDIOBJ old = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, RGB(255, 255, 255));
    DrawTextW(dc, room ? ROOM_TEXT : TEXT, -1, &r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    SelectObject(dc, old);
    DeleteObject(f);
    EndPaint(wnd, &ps);
}

LRESULT CALLBACK proc(HWND wnd, UINT msg, WPARAM wp, LPARAM lp)
{
    switch (msg) {
    case WM_PAINT:
        paint(wnd);
        return 0;
    case WM_NCHITTEST:
        return HTTRANSPARENT;
    case WM_TIMER:
        if (wanted.load())
            place(wnd, reinterpret_cast<HWND>(GetWindowLongPtrW(wnd, GWLP_USERDATA)));
        else
            DestroyWindow(wnd);
        return 0;
    case WM_DESTROY:
        PostQuitMessage(0);
        return 0;
    default:
        return DefWindowProcW(wnd, msg, wp, lp);
    }
}

DWORD WINAPI show(void *)
{
    HWND game = nullptr;
    EnumWindows(larger, reinterpret_cast<LPARAM>(&game));
    WNDCLASSEXW wc{};
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(nullptr);
    wc.lpszClassName = CLASS_NAME;
    RegisterClassExW(&wc);
    HWND wnd = game ? CreateWindowExW(WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                                      CLASS_NAME, L"", WS_POPUP, 0, 0, 1, 1, nullptr, nullptr, wc.hInstance, nullptr)
                    : nullptr;
    if (!wnd) {
        swofty::log("[frozen] no line over the game: %s",
                    game ? "its window could not be made" : "the game's window was not found");
        showing.store(false);
        return 0;
    }
    SetWindowLongPtrW(wnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(game));
    SetLayeredWindowAttributes(wnd, 0, 225, LWA_ALPHA);
    place(wnd, game);
    SetTimer(wnd, 1, TICK_MS, nullptr);
    MSG msg;
    while (GetMessageW(&msg, nullptr, 0, 0) > 0)
        DispatchMessageW(&msg);
    showing.store(false);
    return 0;
}

void open_line()
{
    wanted.store(true);
    if (showing.exchange(true))
        return;
    HANDLE t = CreateThread(nullptr, 256 << 10, show, nullptr, STACK_SIZE_PARAM_IS_A_RESERVATION, nullptr);
    if (t)
        CloseHandle(t);
    else
        showing.store(false);
}

}

namespace runtime {

void frozen_notice::setup()
{
    DeleteFileW(file().c_str());
    room = swofty_core::apply::moments::room_boot();
}

void frozen_notice::poll(const session_freeze::Look &l, bool race)
{
    uint64_t silent = judge.poll(l, race);
    if (silent) {
        char text[64];
        std::snprintf(text, sizeof text, "{\"silent_ms\":%llu}\n", (unsigned long long)silent);
        bool written = write_file(file(), text);
        if (!told)
            swofty::log("[frozen] no frame for %.1f s: the player is told that the game has frozen%s", double(silent) / 1000,
                        written ? "" : "; frozen.json could not be written");
        told = true;
        open_line();
    } else if (told) {
        told = false;
        wanted.store(false);
        DeleteFileW(file().c_str());
        swofty::log("[frozen] the game draws again or is closing: the line is gone");
    }
}

void frozen_notice::busy() { judge.busy(GetTickCount64()); }

}
