#include "core/hud/hardware_settings.hpp"

#include "core/runtime/off_thread.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <atomic>
#include <mutex>

namespace hud::hardware_settings {

namespace {

constexpr uint64_t EVERY_MS = 2000, KEEP_MS = 10000;

std::once_flag loaded_once;
std::atomic<const Read *> at_load{nullptr};

// Keeps the last values while the file is unchanged, or cannot be opened because the game is writing it.
Read load()
{
    static std::mutex lock;
    static Read last;
    std::lock_guard<std::mutex> g(lock);
    Read r;
    r.path = path();
    if (r.path.empty() || !runtime::file_mtime(r.path, &r.at))
        return r;
    if (last.found && last.at == r.at)
        return last;
    const std::string text = runtime::read_file(r.path, 1 << 20);
    if (text.empty() && last.found)
        return last;
    r.found = true;
    r.fg = hud::arm_policy::fg_setting(text);
    r.hdr = hud::arm_policy::hdr_mode(text);
    last = r;
    return r;
}

runtime::OffThreadValue<Read> &file()
{
    static auto *f = new runtime::OffThreadValue<Read>(load, EVERY_MS, KEEP_MS);
    return *f;
}

}

void read_at_load()
{
    std::call_once(loaded_once, [] { at_load.store(new Read(load())); });
}

bool Watch::refresh()
{
    if (file().take(value, seen))
        return true;
    const Read *first = at_load.load();
    if (seen || !first)
        return false;
    value = *first;
    return true;
}

std::wstring path()
{
    using GetFolder = HRESULT(WINAPI *)(HWND, int, HANDLE, DWORD, LPWSTR);
    HMODULE shell = GetModuleHandleW(L"shell32.dll");
    if (!shell)
        shell = LoadLibraryW(L"shell32.dll");
    auto get = shell ? reinterpret_cast<GetFolder>(GetProcAddress(shell, "SHGetFolderPathW")) : nullptr;
    wchar_t docs[MAX_PATH] = {};
    if (!get || FAILED(get(nullptr, 0x0005, nullptr, 0, docs)))
        return {};
    return std::wstring(docs) + L"\\My Games\\F1 25\\hardwaresettings\\hardware_settings_config.xml";
}

hud::arm_policy::FgSetting frame_gen(const std::wstring &path)
{
    return hud::arm_policy::fg_setting(runtime::read_file(path, 1 << 20));
}

}
