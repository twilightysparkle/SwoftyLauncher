// Exercise the production observer with real inline hooks and with the system DirectInput library.
#include "core/hud/overlay/joy.cpp"

#include <algorithm>
#include <array>
#include <cstdio>
#include <cstdlib>

namespace hud::overlay {
const Settings &settings()
{
    static Settings value;
    return value;
}

bool Settings::killed(const char *) const { return false; }
}

// The pad focus hold is the guard's (focus_hold_test.cpp); the observer only hands it each read.
namespace pad_focus {
void directinput(void *, uint32_t, void *) {}
}

namespace runtime {
std::string hook_error(const safetyhook::InlineHook::Error &) { return "inline hook installation failed"; }
}

namespace hud::overlay::joy {
namespace {

void check(bool passed, const char *label)
{
    if (!passed) {
        std::fprintf(stderr, "FAIL: %s\n", label);
        std::exit(1);
    }
}

unsigned hook_count()
{
    return std::count_if(std::begin(state().hooks), std::end(state().hooks), [](const auto &hook) { return hook.enabled(); });
}

constexpr uint32_t BUTTON = 1u << 25;
using Buffer = std::array<uint8_t, hud::input::DIJOYSTATE2_SIZE>;

struct Reader {
    Buffer bytes{};
    HRESULT result = S_OK;
    unsigned calls = 0;
};

__declspec(noinline) HRESULT WINAPI native_read(void *self, DWORD size, void *data)
{
    auto &reader = *static_cast<Reader *>(self);
    ++reader.calls;
    std::memcpy(data, reader.bytes.data(), size);
    return reader.result;
}

GetStateFn volatile read_native = native_read;

struct Wrapper {
    Reader inner;
};
__declspec(noinline) HRESULT WINAPI wrapped_read(void *self, DWORD size, void *data)
{
    auto &wrapper = *static_cast<Wrapper *>(self);
    return read_native(&wrapper.inner, size, data);
}
GetStateFn volatile read_wrapped = wrapped_read;

void check_reads(GetStateFn read, void *self, Reader &reader)
{
    Buffer out;
    unsigned reads = 0;
    auto step = [&](uint8_t held, HRESULT result, uint32_t pressed, uint32_t expected_held) {
        out.fill(0xcc);
        reader.bytes[0] = 0x80;
        reader.bytes[25 + hud::input::DIJOY_BUTTONS_AT] = held;
        reader.result = result;
        check(read(self, DWORD(out.size()), out.data()) == result, "original return code is preserved");
        check(out == reader.bytes, "original state including axes is preserved");
        check(reader.calls == ++reads, "the original state reader ran once");
        hud::input::Snapshot frame{};
        hud::input::fold_joy(frame, devices(), GetTickCount64());
        check(frame.joy_connected == 1, "forwarding registers just one controller");
        check(frame.joy_pressed == pressed, "one edge on press and none on hold, release or failure");
        check(frame.joy_buttons == expected_held, "only the wheel button is held");
    };
    step(0, S_OK, 0, 0);
    step(0x80, S_OK, BUTTON, BUTTON);
    step(0x80, S_OK, 0, BUTTON);
    step(0, S_OK, 0, 0);
    step(0x80, E_FAIL, 0, 0);
}

void shared_method(bool native_missing)
{
    void *direct = reinterpret_cast<void *>(native_read);
    void *native = native_missing ? device_read_fn(create_native_direct_input(nullptr, IID_DI8W), "W native") : direct;
    check(!native_missing || !native, "missing class factory has no native target");
    install_hooks({direct, direct, native, native});
    check(hook_count() == 1, "one hook for shared ANSI/Unicode and native/wrapped addresses");
    Reader reader;
    check_reads(read_native, &reader, reader);
}

void forwarding()
{
    void *direct = reinterpret_cast<void *>(native_read);
    void *wrapped = reinterpret_cast<void *>(wrapped_read);
    install_hooks({wrapped, wrapped, direct, direct});
    check(hook_count() == 2, "one hook each for the wrapper and native method");
    Wrapper wrapper;
    check_reads(read_wrapped, &wrapper, wrapper.inner);
}

void system_direct_input()
{
    check(!GetModuleHandleW(L"gameoverlayrenderer64.dll"), "the test runs outside Steam's overlay");
    HMODULE library = LoadLibraryW(L"dinput8.dll");
    check(library, "the system DirectInput DLL loads");
    auto create = reinterpret_cast<CreateFn>(reinterpret_cast<void *>(GetProcAddress(library, "DirectInput8Create")));
    check(create, "the system exports DirectInput8Create");
    void *input = create_direct_input(create, IID_DI8W);
    check(input, "DirectInput creates a Unicode interface");
    void *keyboard = nullptr;
    const auto create_device = reinterpret_cast<CreateDeviceFn>(vtable_slot(input, VT_CREATE_DEVICE));
    check(SUCCEEDED(create_device(input, &SYS_KEYBOARD, &keyboard, nullptr)) && keyboard, "DirectInput creates a keyboard");
    auto read = reinterpret_cast<GetStateFn>(vtable_slot(keyboard, VT_GET_DEVICE_STATE));
    uintptr_t offset = 0;
    const auto module = module_of(reinterpret_cast<void *>(read), offset);
    check(module != "?" && _stricmp(module.c_str(), "gameoverlayrenderer64.dll") != 0, "system DirectInput is unwrapped");
    std::printf("System GetDeviceState: %s\n", module.c_str());
    std::array<uint8_t, 256> before, after;
    before.fill(0xcc);
    after = before;
    const HRESULT result = read(keyboard, DWORD(before.size()), before.data());
    setup();
    check(std::any_of(std::begin(state().hooks), std::end(state().hooks),
                      [&](const auto &hook) { return hook.enabled() && hook.target() == reinterpret_cast<uint8_t *>(read); }),
          "the observer hooked the real system method");
    check(read(keyboard, DWORD(after.size()), after.data()) == result && before == after,
          "the real system DirectInput call keeps its original result and bytes");
    hud::input::Snapshot frame{};
    hud::input::fold_joy(frame, devices(), GetTickCount64());
    check(!frame.joy_connected && !frame.joy_pressed, "a system keyboard is never treated as a wheel");
    release(keyboard);
    release(input);
    // The hooks live until process exit, so leave dinput8 loaded.
}

}
}

int main(int argc, char **argv)
{
    using namespace hud::overlay::joy;
    check(argc == 2, "use shared, fallback, forwarding or system");
    if (std::strcmp(argv[1], "shared") == 0)
        shared_method(false);
    else if (std::strcmp(argv[1], "fallback") == 0)
        shared_method(true);
    else if (std::strcmp(argv[1], "forwarding") == 0)
        forwarding();
    else if (std::strcmp(argv[1], "system") == 0)
        system_direct_input();
    else
        check(false, "unknown test case");
    std::printf("DirectInput observer: %s passed\n", argv[1]);
    return 0;
}
