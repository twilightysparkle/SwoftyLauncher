#pragma once
#include <windows.h>

#include "core/hud/focus_hold.hpp"
#include "core/hud/hud_drawlist.hpp"
#include "core/hud/hud_input.hpp"

#include <xinput.h>

#include <atomic>
#include <mutex>
#include <string>
#include <vector>

namespace hud::overlay {

constexpr ULONGLONG FOCUS_TIMEOUT_MS = 2000;

// F1 may have seen the Enter press that started a binding. Suppressing
// its raw break leaves the game's Select action held after the prompt.
inline bool binding_release(const RAWINPUT &raw)
{
    return raw.header.dwType == RIM_TYPEKEYBOARD && (raw.data.keyboard.Flags & RI_KEY_BREAK);
}

// The core subclasses the window the drawn swapchain presents to. Mouse, wheel, character and key
// messages are queued for the overlay; while an addon holds input focus the button-down, wheel,
// character, key-down and raw input messages do not reach the game. A key's release is kept exactly when its press was.
class Input {
public:
    void hook_window(HWND wnd);
    void frame(const std::vector<hud::drawlist::Paintsub> &subs, float fb_w, float fb_h, ULONGLONG now);
    void draw_cursor(hud::drawlist::Frame &f);
    void view(const std::string &owner, SwoftyInput &full);
    bool take_focus(const std::string &who, bool on, std::string &before);
    bool hold_pads(const std::string &who, bool on);
    bool window_hooked() const { return game_wnd.load() != nullptr; }
    void showroom_opened(const char *why);
    void showroom_closed() { key_log.opened.store(false, std::memory_order_relaxed); }
    // Keeps mouse, wheel and raw mouse messages from the game until `until` (GetTickCount64) while keys and pads still
    // reach it; the core's own editors hold it for the frames they draw. The cursor draws meanwhile.
    void hold_mouse(ULONGLONG until) { mouse_until.store(until, std::memory_order_relaxed); }
    bool mouse_held(ULONGLONG now) const { return now < mouse_until.load(std::memory_order_relaxed); }
    // The snapshot frame() folded for this frame; the present thread only.
    const hud::input::Snapshot &frame_snapshot() const { return frame_snap; }
    // Queues an event as if the window had received it, with positions in framebuffer pixels (the test agent's
    // headless mouse).
    void inject(hud::input::Event e);

private:
    static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp);
    void poll_pads(ULONGLONG now);
    // Hands the guards the focus as it stands; call with `lock` held.
    void publish_focus(ULONGLONG now);

    std::mutex lock;
    std::vector<hud::input::Event> events;
    hud::input::Snapshot snap, frame_snap;
    hud::input::Focus focus, frame_focus;
    std::atomic<bool> focus_held{false};
    std::atomic<WNDPROC> game_proc{nullptr};
    std::atomic<HWND> game_wnd{nullptr};
    std::atomic<uint32_t> client_size{0}, frame_size{0};
    std::atomic<ULONGLONG> mouse_until{0};
    hud::input::KeyLog key_log;
    hud::focus_hold::KeyGate keys;
    std::atomic<unsigned> blocked_msgs{0}, blocked_raw{0};
    ULONGLONG blocked_reported = 0;
    hud::input::Utf16 utf16;
    std::atomic<ULONGLONG> read_ms{0}, holder_read_ms{0};

    using XInputGetStateFn = DWORD(WINAPI *)(DWORD, XINPUT_STATE *);
    XInputGetStateFn xinput_get = nullptr;
    bool xinput_tried = false;
    hud::input::PadRaw pads[4];
    ULONGLONG pad_probe_at[4] = {};
};

}
