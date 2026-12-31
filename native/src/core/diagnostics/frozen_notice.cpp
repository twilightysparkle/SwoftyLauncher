#include "core/apply/moments.hpp"
#include "core/diagnostics/driver_freeze_logic.hpp"
#include "core/diagnostics/frozen_notice.hpp"
#include "core/diagnostics/frozen_notice_logic.hpp"
#include "core/render/d3d12_hooks.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <algorithm>
#include <atomic>
#include <cstdio>
#include <cwchar>
#include <string>

// The notice also names two causes seen in players' logs (driver_freeze_logic.hpp): NVIDIA's game filters, and a failed
// graphics driver, which can leave frames ticking with nothing presented.
//
// swofty\frozen.json is written again at every poll while the game is frozen and removed once it draws a frame, so a
// reader takes one that stopped being written, as when Windows ended the game, as no freeze.
//
// The line over the game is a window of its own on a thread of its own: the game's window and its Present belong to
// threads that no longer run. It has no owner window, takes no focus and no clicks, and asks the game's window nothing
// that waits for an answer. A game in exclusive full screen covers it. Nothing here closes the game.

namespace {

namespace fn = runtime::frozen_notice;

constexpr const wchar_t *CLASS_NAME = L"SwoftyFrozenNotice";
// By cause (fn::Cause), then outside a room and in one.
constexpr const wchar_t *TEXTS[3][2] = {
    {L"F1 25 seems to have frozen. If nothing happens for another minute, you can close it.",
     L"F1 25 seems to have frozen. If nothing happens for another minute, you can close it. The room stays open."},
    {L"F1 25 seems to have frozen inside NVIDIA's game filters (NvCamera64.dll). If nothing happens for another minute, "
     L"you can close it.\nBefore you play again, turn off Game Filters and Photo Mode: NVIDIA App > Settings > Features > "
     L"Overlay.",
     L"F1 25 seems to have frozen inside NVIDIA's game filters (NvCamera64.dll). If nothing happens for another minute, "
     L"you can close it. The room stays open.\nBefore you play again, turn off Game Filters and Photo Mode: NVIDIA App > "
     L"Settings > Features > Overlay."},
    {L"The graphics driver seems to have failed: F1 25 has shown no new picture for a minute. You can close it.\n"
     L"Update your graphics driver. If that doesn't help, turn frame generation off in F1 25's graphics settings.",
     L"The graphics driver seems to have failed: F1 25 has shown no new picture for a minute. You can close it. The room "
     L"stays open.\nUpdate your graphics driver. If that doesn't help, turn frame generation off in F1 25's graphics "
     L"settings."},
};
constexpr const char *CAUSES[3] = {"", ",\"cause\":\"nvidia_camera\"", ",\"cause\":\"graphics_driver\""};
constexpr UINT TICK_MS = 250;

fn::Judge judge;
fn::DriverJudge driver_judge;
std::atomic<int> shown_cause{0};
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

const wchar_t *notice_text() { return TEXTS[shown_cause.load()][room]; }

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
    RECT text{0, 0, std::max<LONG>(320, (r.right - r.left) * 9 / 10), 0};
    if (HDC dc = GetDC(wnd)) {
        HFONT f = font(height);
        HGDIOBJ old = SelectObject(dc, f);
        DrawTextW(dc, notice_text(), -1, &text, DT_CENTER | DT_WORDBREAK | DT_CALCRECT);
        SelectObject(dc, old);
        DeleteObject(f);
        ReleaseDC(wnd, dc);
    }
    int w = text.right + height * 2, h = text.bottom + height;
    SetWindowPos(wnd, HWND_TOPMOST, r.left + (r.right - r.left - w) / 2, r.top + (r.bottom - r.top) / 12, w, h,
                 SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

void paint(HWND wnd, HWND game)
{
    PAINTSTRUCT ps;
    HDC dc = BeginPaint(wnd, &ps);
    RECT r{};
    GetClientRect(wnd, &r);
    FillRect(dc, &r, static_cast<HBRUSH>(GetStockObject(BLACK_BRUSH)));
    RECT window{};
    GetWindowRect(game, &window);
    HFONT f = font(text_height(window));
    HGDIOBJ old = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, RGB(255, 255, 255));
    InflateRect(&r, -text_height(window), -text_height(window) / 2);
    DrawTextW(dc, notice_text(), -1, &r, DT_CENTER | DT_WORDBREAK);
    SelectObject(dc, old);
    DeleteObject(f);
    EndPaint(wnd, &ps);
}

LRESULT CALLBACK proc(HWND wnd, UINT msg, WPARAM wp, LPARAM lp)
{
    switch (msg) {
    case WM_PAINT:
        paint(wnd, reinterpret_cast<HWND>(GetWindowLongPtrW(wnd, GWLP_USERDATA)));
        return 0;
    case WM_NCHITTEST:
        return HTTRANSPARENT;
    case WM_TIMER:
        if (wanted.load()) {
            place(wnd, reinterpret_cast<HWND>(GetWindowLongPtrW(wnd, GWLP_USERDATA)));
            static int drawn = -1;
            if (const int now = shown_cause.load(); now != drawn) {
                drawn = now;
                InvalidateRect(wnd, nullptr, FALSE);
            }
        } else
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

void frozen_notice::poll(const session_freeze::Look &l, bool race, bool loading)
{
    namespace df = runtime::driver_freeze;
    fn::Screen s;
    s.now = l.now;
    s.fault_at = df::signs.fault_at.load();
    s.presents = render::d3d12::presents_completed();
    s.loading = loading;
    s.away = l.away;
    s.closing = l.closing;
    s.debugger = l.debugger;
    const uint64_t frozen = judge.poll(l, race), failed = driver_judge.poll(s);
    const uint64_t silent = frozen ? frozen : failed;
    if (silent) {
        const fn::Cause why = fn::cause(frozen, failed, df::signs.camera_at.load(), l.frame_at);
        const int before = shown_cause.exchange(int(why));
        char text[96];
        std::snprintf(text, sizeof text, "{\"silent_ms\":%llu%s}\n", (unsigned long long)silent, CAUSES[int(why)]);
        bool written = write_file(file(), text);
        const char *not_written = written ? "" : "; frozen.json could not be written";
        if (why == fn::Cause::driver && (!told || before != int(why)))
            swofty::log("[frozen] no present for %.1f s after a fault in the graphics driver: the player is told that the "
                        "graphics driver failed%s",
                        double(failed) / 1000, not_written);
        else if (why == fn::Cause::camera && (!told || before != int(why)))
            swofty::log("[frozen] no frame for %.1f s and the render thread is stopped in NvCamera64.dll: the player is told "
                        "to turn off NVIDIA's game filters%s",
                        double(silent) / 1000, not_written);
        else if (!told)
            swofty::log("[frozen] no frame for %.1f s: the player is told that the game has frozen%s", double(silent) / 1000,
                        not_written);
        told = true;
        open_line();
    } else if (told) {
        told = false;
        wanted.store(false);
        DeleteFileW(file().c_str());
        swofty::log("[frozen] the game draws again or is closing: the line is gone");
    }
}

void frozen_notice::busy()
{
    judge.busy(GetTickCount64());
    driver_judge.busy(GetTickCount64());
}

}
