#include "core/runtime/loader/core_sets.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstdio>
#include <filesystem>
#include <memory>
#include <mutex>
#include <string>
#include <utility>

#include "core/career/save_diag_logic.hpp"
#include "core/runtime/os_error_logic.hpp"
#include "core/testing/save_sandbox_logic.hpp"

// Test save sandbox (re/db/subsystems/core.md#save-sandbox, docs/design/std-2/test-suite.md "The save
// sandbox"). Only when `swofty test` starts the game with a run token: SWOFTY_TEST_RUN names the run
// folder and SWOFTY_TEST_TOKEN must equal the token in its run.json.
//
// The game keeps every career in one profile save that it reads and writes through Steam's
// ISteamRemoteStorage. Its save device (NeSaveSystem2Win, vtable 0x145a5c640) caches that interface
// in its Steam helper (device+0x30, interface at helper+0x108, written once before the device's Start,
// Ne_SaveSystem2Win_Start, vt+0x08). The core wraps Start: it checks the device and swaps
// helper+0x108 for a proxy that serves every slot from <saves>\remote and never calls Steam. Loads
// and saves mount into %TEMP% and go through the interface, so Steam never sees a test save and
// nothing reaches the player's userdata folder or Steam Cloud. helper+0x00 (the user data folder) is
// only a prefix the device strips from its title folder to build remote names, never a path it opens,
// so it stays as Steam filled it.
//
// Two more wraps: the device's corrupt-save upload (Ne_SaveSystem2Win_WriteInfoXml, vt+0x58) zips a
// save and uploads it through the global Steam interface, so in a test run it does nothing; and
// Ne_SaveSystem2Win_Mount, which every save load and save passes before any file is read, quits the
// game if the sandbox has not armed by then.
//
// The EA copy has no Steam storage: its save device opens
// <title folder>\<save>\<file> in place, and the title folder is a wide string held inline in the save system
// (device+0x18, buffer size at +0x68, string at +0x78). The save system's user interface (device+0x10) holds a copy
// of that config at +0xa8 and asks "import profile data?" before a load when the two differ. The core wraps Start,
// checks the vtable, the slot and both copies, then overwrites both strings with saves/<profile>/ea, whose profile
// folder holds the save; a test run's is <run>/saves/ea. Mount quits the game if this has not run, as on Steam. The
// EA device's vt+0x58 is `xor eax, eax; ret`, so there is no upload to wrap, and a save is counted once its files in
// profile/ change and then settle.
//
// Fail closed: in test mode, any failure (a binding that does not resolve, a hook that does not
// install, a device or interface that is not the expected one, an unusable run folder) logs why and
// ends the process before the title screen can load a save. Outside test mode nothing here runs.

namespace {

namespace mem = swofty::mem;
namespace ss = runtime::save_sandbox;
namespace sdg = career::save_diag;

constexpr const char *MIXIN = "swofty_core.dll (test save sandbox)";
constexpr const char *START = "Ne_SaveSystem2Win_Start";
constexpr const char *MOUNT = "Ne_SaveSystem2Win_Mount";
constexpr const char *UPLOAD = "Ne_SaveSystem2Win_WriteInfoXml";
constexpr const char *EA_VTABLE_ID = "vt_Ne_SaveSystem2Win";
constexpr size_t DEVICE_HELPER = 0x30;
constexpr size_t DEVICE_STORE_IN_CLOUD = 0x3e8;
constexpr size_t HELPER_USER_DATA = 0x00;
constexpr size_t HELPER_REMOTE = 0x108;
constexpr UINT EXIT_SANDBOX = ss::EXIT_TEST;

enum class Mode { off, on };
enum class Backend { steam_remote, ea_local };

constexpr bool EA_BACKEND = true;

Mode mode = Mode::off;
Backend backend = Backend::steam_remote;
bool offered = false, settled = false, read_once = false, test_on = false, launcher_on = false;
ss::Run run_info;
std::wstring run_dir, saves_dir, remote_w, status_w;
std::string run_id, remote_a, remote_a_unix, served_a;
std::mutex lock;
bool batch_open = false;
std::string last_file;
uint32_t file_reads = 0;
std::unique_ptr<ss::RemoteDir> remote;
std::atomic<bool> armed{false};
std::atomic<uint32_t> calls[ss::SLOTS];
std::wstring ea_profile_w;
ss::SaveSettle ea_saves;
uintptr_t start_addr = 0, ea_vtable_addr = 0;

using Start_t = uint64_t (*)(void *device);
using Mount_t = uint32_t (*)(void *device, void *op, void *save, uint8_t for_saving, uint8_t a5, uint8_t *created);
using Upload_t = int (*)(void *device, void *op, void *a3);
Start_t start_orig = nullptr;
Mount_t mount_orig = nullptr;
Upload_t upload_orig = nullptr;
std::atomic<uint32_t> uploads{0};

struct Proxy {
    void **vtable;
};
Proxy proxy;
void *proxy_vt[ss::SLOTS];

std::string env(const char *name)
{
    wchar_t buf[2048] = {};
    DWORD n = GetEnvironmentVariableW(runtime::wide(name).c_str(), buf, 2048);
    return n && n < 2048 ? runtime::narrow(buf) : std::string();
}

std::wstring dos_path(const std::string &p)
{
    if (!p.empty() && p[0] == '/')
        if (HMODULE k = GetModuleHandleW(L"kernel32.dll"))
            if (auto f = reinterpret_cast<WCHAR *(CDECL *)(LPCSTR)>(GetProcAddress(k, "wine_get_dos_file_name")))
                if (WCHAR *w = f(p.c_str())) {
                    std::wstring out(w);
                    HeapFree(GetProcessHeap(), 0, w);
                    while (out.size() > 3 && (out.back() == L'\\' || out.back() == L'/'))
                        out.pop_back();
                    return out;
                }
    return runtime::wide(ss::windows_path(p));
}

void status(const char *state, const std::string &why)
{
    if (status_w.empty())
        return;
    std::string text = std::string("{\"schema\":1,\"run\":\"") + run_id + "\",\"state\":\"" + state +
                       "\",\"pid\":" + std::to_string(GetCurrentProcessId()) + ",\"remote\":\"";
    auto esc = [](const std::string &s) {
        std::string o;
        for (char c : s)
            o += c == '\\' || c == '"' ? std::string("\\") + c : std::string(1, c);
        return o;
    };
    text += esc(remote_a) + "\",\"why\":\"" + esc(why) + "\"}\n";
    runtime::write_file(status_w, text);
}

[[noreturn]] void fail_closed(const std::string &why)
{
    UINT code = launcher_on ? ss::EXIT_LAUNCHER : EXIT_SANDBOX;
    for (int i = 0; i < 3; i++)
        swofty::log("[saves] %s FAILED: %s. The game quits now (exit code %u), before the title screen can load a "
                    "save (%s %s)%s",
                    launcher_on ? "LAUNCHER SAVES" : "TEST SANDBOX", why.c_str(), code, launcher_on ? "profile" : "run",
                    run_id.empty() ? "?" : run_id.c_str(),
                    launcher_on ? "; the launcher offers to play once with your Steam saves" : "");
    status("failed", why);
    TerminateProcess(GetCurrentProcess(), code);
    ExitProcess(code);
}

void note(int slot, const char *what)
{
    uint32_t n = ++calls[slot];
    if (n <= 3 || !ss::served(slot))
        swofty::log("[saves] sandbox: %s%s%s (call %u)", ss::slot_name(slot), what && *what ? " " : "", what ? what : "", n);
}

std::string named(const char *name) { return name ? std::string(name) : std::string("(null)"); }

bool p_file_write(Proxy *, const char *name, const void *data, int32_t size)
{
    std::lock_guard<std::mutex> g(lock);
    runtime::os_error::last_write().clear();
    bool ok = remote->write(named(name), data, size);
    if (ok && !batch_open)
        remote->settle_lone();
    ++calls[ss::FileWrite];
    if (ok) {
        swofty::log("[saves] sandbox: FileWrite %s (%d bytes) -> written", named(name).c_str(), size);
        return ok;
    }
    swofty::log("[saves] sandbox: FileWrite %s (%d bytes) -> FAILED%s", named(name).c_str(), size,
                runtime::os_error::suffix(runtime::os_error::last_write()).c_str());
    std::string space = runtime::os_error::first_free_space_line(remote->root());
    if (!space.empty())
        swofty::log("[saves] %s", space.c_str());
    return ok;
}

int32_t p_file_read(Proxy *, const char *name, void *data, int32_t size)
{
    runtime::direct_start_profile_read();
    std::lock_guard<std::mutex> g(lock);
    int32_t n = remote->read(named(name), data, size);
    note(ss::FileRead, (named(name) + " -> " + std::to_string(n) + " bytes").c_str());
    if (n > 0) {
        last_file = sdg::file_line(named(name), n, remote->timestamp(named(name)));
        if (++file_reads <= 8)
            swofty::log("[saves] %s", last_file.c_str());
    }
    return n;
}

bool p_file_forget(Proxy *, const char *name)
{
    std::lock_guard<std::mutex> g(lock);
    note(ss::FileForget, named(name).c_str());
    return remote->exists(named(name));
}

bool p_file_delete(Proxy *, const char *name)
{
    std::lock_guard<std::mutex> g(lock);
    bool ok = remote->remove(named(name));
    if (ok && !batch_open)
        remote->settle_lone();
    ++calls[ss::FileDelete];
    swofty::log("[saves] sandbox: FileDelete %s -> %s", named(name).c_str(), ok ? "deleted" : "no such file");
    return ok;
}

bool p_set_sync_platforms(Proxy *, const char *name, int32_t)
{
    std::lock_guard<std::mutex> g(lock);
    note(ss::SetSyncPlatforms, named(name).c_str());
    return remote->exists(named(name));
}

bool p_file_exists(Proxy *, const char *name)
{
    std::lock_guard<std::mutex> g(lock);
    bool yes = remote->exists(named(name));
    note(ss::FileExists, (named(name) + (yes ? " -> yes" : " -> no")).c_str());
    return yes;
}

bool p_file_persisted(Proxy *, const char *name)
{
    std::lock_guard<std::mutex> g(lock);
    note(ss::FilePersisted, named(name).c_str());
    return remote->exists(named(name));
}

int32_t p_get_file_size(Proxy *, const char *name)
{
    std::lock_guard<std::mutex> g(lock);
    int32_t n = remote->size(named(name));
    note(ss::GetFileSize, (named(name) + " -> " + std::to_string(n)).c_str());
    return n;
}

int64_t p_get_file_timestamp(Proxy *, const char *name)
{
    std::lock_guard<std::mutex> g(lock);
    note(ss::GetFileTimestamp, named(name).c_str());
    return remote->timestamp(named(name));
}

int32_t p_get_sync_platforms(Proxy *, const char *name)
{
    note(ss::GetSyncPlatforms, named(name).c_str());
    return -1;
}

int32_t p_get_file_count(Proxy *)
{
    std::lock_guard<std::mutex> g(lock);
    int32_t n = remote->count();
    for (auto &[name, size] : remote->new_leftovers())
        swofty::log("[saves] sandbox: %s (%d bytes) is left from an unfinished Steam download; it is not listed and "
                    "stays where it is",
                    name.c_str(), size);
    note(ss::GetFileCount, ("-> " + std::to_string(n)).c_str());
    return n;
}

const char *p_get_file_name_and_size(Proxy *, int32_t i, int32_t *size)
{
    std::lock_guard<std::mutex> g(lock);
    const char *n = remote->name_at(i, size);
    note(ss::GetFileNameAndSize, (std::to_string(i) + " -> " + n).c_str());
    return n;
}

bool p_get_quota(Proxy *, uint64_t *total, uint64_t *available)
{
    std::lock_guard<std::mutex> g(lock);
    uint64_t used = remote->used();
    if (total)
        *total = uint64_t(ss::QUOTA);
    if (available)
        *available = used < uint64_t(ss::QUOTA) ? uint64_t(ss::QUOTA) - used : 0;
    note(ss::GetQuota, nullptr);
    return true;
}

bool p_cloud_account(Proxy *)
{
    note(ss::IsCloudEnabledForAccount, nullptr);
    return true;
}

bool p_cloud_app(Proxy *)
{
    note(ss::IsCloudEnabledForApp, nullptr);
    return true;
}

void p_set_cloud_app(Proxy *, bool on) { note(ss::SetCloudEnabledForApp, on ? "true" : "false"); }

int32_t p_local_changes(Proxy *)
{
    note(ss::GetLocalFileChangeCount, nullptr);
    return 0;
}

void log_recovery(const ss::RemoteDir::Recovery &r)
{
    if (r.kind == ss::RemoteDir::Recovery::none)
        return;
    std::string names;
    for (auto &n : r.files)
        names += (names.empty() ? "" : ", ") + n;
    switch (r.kind) {
    case ss::RemoteDir::Recovery::rolled_back:
        swofty::log("[saves] sandbox: a save write was cut off between its data file and its index; the previous pair is "
                    "back (%s)",
                    names.c_str());
        break;
    case ss::RemoteDir::Recovery::rolled_forward:
        swofty::log("[saves] sandbox: a finished save pair was still marked pending; it is kept (%s)", names.c_str());
        break;
    default:
        swofty::log("[saves] sandbox: the pending save record is not readable; it is left for the next mount");
    }
}

bool p_batch(Proxy *)
{
    std::lock_guard<std::mutex> g(lock);
    note(ss::BeginFileWriteBatch, nullptr);
    log_recovery(remote->recover());
    batch_open = true;
    return true;
}

bool p_batch_end(Proxy *)
{
    std::lock_guard<std::mutex> g(lock);
    note(ss::EndFileWriteBatch, nullptr);
    batch_open = false;
    if (!remote->commit())
        swofty::log("[saves] sandbox: a save batch ended without both its data file and its index; the next mount "
                    "puts the previous pair back");
    return true;
}

template <int N> uint64_t p_unserved(Proxy *)
{
    note(N, "is not served by the sandbox: it answers 0 and nothing reaches Steam");
    return 0;
}

template <int... N> void fill_unserved(std::integer_sequence<int, N...>)
{
    ((proxy_vt[N] = reinterpret_cast<void *>(&p_unserved<N>)), ...);
}

void build_proxy()
{
    fill_unserved(std::make_integer_sequence<int, ss::SLOTS>{});
    auto put = [](int slot, auto fn) { proxy_vt[slot] = reinterpret_cast<void *>(fn); };
    put(ss::FileWrite, &p_file_write);
    put(ss::FileRead, &p_file_read);
    put(ss::FileForget, &p_file_forget);
    put(ss::FileDelete, &p_file_delete);
    put(ss::SetSyncPlatforms, &p_set_sync_platforms);
    put(ss::FileExists, &p_file_exists);
    put(ss::FilePersisted, &p_file_persisted);
    put(ss::GetFileSize, &p_get_file_size);
    put(ss::GetFileTimestamp, &p_get_file_timestamp);
    put(ss::GetSyncPlatforms, &p_get_sync_platforms);
    put(ss::GetFileCount, &p_get_file_count);
    put(ss::GetFileNameAndSize, &p_get_file_name_and_size);
    put(ss::GetQuota, &p_get_quota);
    put(ss::IsCloudEnabledForAccount, &p_cloud_account);
    put(ss::IsCloudEnabledForApp, &p_cloud_app);
    put(ss::SetCloudEnabledForApp, &p_set_cloud_app);
    put(ss::GetLocalFileChangeCount, &p_local_changes);
    put(ss::BeginFileWriteBatch, &p_batch);
    put(ss::EndFileWriteBatch, &p_batch_end);
    proxy.vtable = proxy_vt;
}

bool code_at(uintptr_t fn)
{
    MEMORY_BASIC_INFORMATION mbi{};
    if (!fn || !VirtualQuery(reinterpret_cast<void *>(fn), &mbi, sizeof mbi) || mbi.State != MEM_COMMIT)
        return false;
    return mbi.Protect & (PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY);
}

std::string module_of(uintptr_t p)
{
    HMODULE m = nullptr;
    wchar_t path[MAX_PATH] = {};
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            reinterpret_cast<LPCWSTR>(p), &m) ||
        !GetModuleFileNameW(m, path, MAX_PATH))
        return "no module";
    std::wstring s(path);
    return runtime::narrow(s.substr(s.find_last_of(L"\\/") + 1));
}

ss::Device read_device(void *device)
{
    ss::Device d;
    auto at = reinterpret_cast<uintptr_t>(device);
    d.start = start_addr;
    d.readable = at && mem::read(at, d.vtable) && mem::readable(d.vtable, 0x10) && mem::read(d.vtable + 8, d.start_slot);
    if (!d.readable)
        return d;
    mem::read(at + DEVICE_STORE_IN_CLOUD, d.store_in_cloud);
    if (!mem::read(at + DEVICE_HELPER, d.helper) || !d.helper)
        return d.helper = 0, d;
    if (!mem::readable(d.helper, HELPER_REMOTE + 8) || !mem::read(d.helper + HELPER_REMOTE, d.iface) || !d.iface)
        return d.iface = 0, d;
    if (!mem::read(d.iface, d.iface_vtable) || !mem::readable(d.iface_vtable, 8 * 20))
        return d;
    d.iface_vtable_in_game = mem::in_image(d.iface_vtable);
    d.iface_slots_ok = true;
    for (int i = 0; i < 20; i++) {
        uintptr_t fn = 0;
        d.iface_slots_ok = d.iface_slots_ok && mem::read(d.iface_vtable + 8 * size_t(i), fn) && code_at(fn);
    }
    const char *ud = reinterpret_cast<const char *>(d.helper + HELPER_USER_DATA);
    d.user_data_len = strnlen(ud, ss::USER_DATA_CAP);
    return d;
}

void arm_steam_remote(void *device)
{
    ss::Device d = read_device(device);
    std::string why = ss::check_device(d);
    if (!why.empty())
        fail_closed(why);
    auto *helper = reinterpret_cast<uint8_t *>(d.helper);
    void **slot = reinterpret_cast<void **>(helper + HELPER_REMOTE);
    if (*slot == &proxy)
        return;
    std::string iface_module = module_of(d.iface_vtable);
    {
        std::lock_guard<std::mutex> g(lock);
        remote = std::make_unique<ss::RemoteDir>(std::filesystem::path(remote_w));
        log_recovery(remote->recover(true));
    }
    *slot = &proxy;
    if (*slot != &proxy)
        fail_closed("the Steam helper did not take the sandbox's interface");
    armed = true;
    swofty::log("[saves] %s armed (%s %s): the save device's Steam remote storage (vtable in %s) is replaced "
                "by the sandbox; saves are read and written in %s; nothing reaches Steam or Steam Cloud (user data "
                "prefix %zu chars, m_storeInCloud %u)",
                launcher_on ? "launcher saves" : "test sandbox", launcher_on ? "profile" : "run", run_id.c_str(),
                iface_module.c_str(), remote_a.c_str(), d.user_data_len, d.store_in_cloud);
    status("armed", "");
}

bool make_dir(const std::wstring &p);

bool read_mem(uintptr_t at, void *out, size_t n)
{
    if (!mem::readable(at, n))
        return false;
    memcpy(out, reinterpret_cast<const void *>(at), n);
    return true;
}

bool write_mem(uintptr_t at, const void *in, size_t n)
{
    if (!mem::readable(at, n))
        return false;
    memcpy(reinterpret_cast<void *>(at), in, n);
    return true;
}

void arm_ea_local(void *device)
{
    ss::EaDevice d = ss::read_ea_device(reinterpret_cast<uintptr_t>(device), start_addr, read_mem);
    std::string why = ss::check_ea_device(d, ea_vtable_addr);
    if (!why.empty())
        fail_closed(why);
    std::string title_a =
        launcher_on ? ss::ea_title_dir(remote_a_unix, run_id) : ss::run_ea_title_dir(runtime::narrow(saves_dir));
    if (title_a.empty())
        fail_closed((launcher_on ? "the launcher saves folder " + remote_a_unix
                                 : "the test run's saves folder " + runtime::narrow(saves_dir)) +
                    " has no EA title folder that fits the save device");
    std::wstring title = dos_path(title_a);
    if (title.size() >= ss::EA_TITLE_CAP)
        fail_closed("the EA title folder " + title_a + " does not fit the save device's 260 character buffer");
    if (!make_dir(title + L"\\profile"))
        fail_closed("the EA title folder " + title_a + " could not be created");
    std::wstring before = d.config.title;
    why = ss::point_ea_device(d, title, read_mem, write_mem);
    if (!why.empty())
        fail_closed(why);
    {
        std::lock_guard<std::mutex> g(lock);
        ea_profile_w = title + L"\\profile";
        ea_saves.start(ss::stamp_of(std::filesystem::path(ea_profile_w)), GetTickCount64());
    }
    armed = true;
    swofty::log(
        "[saves] %s armed (%s %s): the EA save device's title folder %s is replaced by %s in the save system "
        "and in its user interface's copy of the title config (%s); saves are read and written there; the EA copy's own savegame "
        "folder is not opened",
        launcher_on ? "launcher saves" : "test sandbox", launcher_on ? "profile" : "run", run_id.c_str(),
        runtime::narrow(before).c_str(), title_a.c_str(), d.config.name.c_str());
    status("armed", "");
}

void arm(void *device)
{
    switch (backend) {
    case Backend::steam_remote:
        return arm_steam_remote(device);
    case Backend::ea_local:
        return arm_ea_local(device);
    }
}

uint64_t start_entry(void *device)
{
    if (mode == Mode::on)
        arm(device);
    return start_orig(device);
}

uint32_t mount_entry(void *device, void *op, void *save, uint8_t for_saving, uint8_t a5, uint8_t *created)
{
    if (mode == Mode::on && !armed)
        fail_closed(std::string("the save device mounted a save (") + (for_saving ? "for saving" : "for loading") +
                    ") before the sandbox armed: its start ran before the core's hook");
    if (mode == Mode::on && remote) {
        std::lock_guard<std::mutex> g(lock);
        log_recovery(remote->recover());
    }
    return mount_orig(device, op, save, for_saving, a5, created);
}

int upload_entry(void *device, void *op, void *a3)
{
    if (mode != Mode::on)
        return upload_orig(device, op, a3);
    swofty::log("[saves] sandbox: the game's corrupt-save upload (#%u) is off in %s; nothing is zipped or uploaded", ++uploads,
                launcher_on ? "a launcher saves session" : "a test run");
    return 0;
}

bool make_dir(const std::wstring &p)
{
    std::error_code ec;
    std::filesystem::create_directories(std::filesystem::path(p), ec);
    DWORD a = GetFileAttributesW(p.c_str());
    return a != INVALID_FILE_ATTRIBUTES && (a & FILE_ATTRIBUTE_DIRECTORY);
}

void read_launcher()
{
    ss::Launcher l = ss::parse_launcher(runtime::settings_json_text());
    ss::Selection sel = ss::select_mode(false, l, env(ss::OFF_ENV) == "off", runtime::build_distribution(), EA_BACKEND);
    status_w = runtime::swofty_root() + runtime::wide(ss::STATUS_FILE);
    run_id = l.profile;
    switch (sel.mode) {
    case ss::Mode::off:
        swofty::log("[saves] %s", sdg::off_line(l.present, l.profile, sel.why).c_str());
        status_w.clear();
        return;
    case ss::Mode::fail:
        launcher_on = true;
        fail_closed(sel.why);
    case ss::Mode::launcher:
        break;
    case ss::Mode::test:
        return;
    }
    launcher_on = true;
    mode = Mode::on;
    backend = runtime::build_distribution() == "ea" ? Backend::ea_local : Backend::steam_remote;
    remote_w = dos_path(l.remote);
    remote_a = runtime::narrow(remote_w);
    remote_a_unix = remote_a;
    if (backend == Backend::steam_remote && !make_dir(remote_w))
        fail_closed("the launcher saves folder " + remote_a + " could not be created");
    if (backend == Backend::steam_remote)
        build_proxy();
    std::string from = remote_a, title = backend == Backend::ea_local ? ss::ea_title_dir(remote_a_unix, run_id) : "";
    if (!title.empty())
        from = title + "\\profile";
    served_a = from;
    swofty::log("[saves] launcher saves are on for profile %s: the game's profile save is served from %s", l.profile.c_str(),
                from.c_str());
}

void read_run()
{
    if (read_once)
        return;
    read_once = true;
    std::string dir = env(ss::RUN_ENV), token = env(ss::TOKEN_ENV);
    if (dir.empty() && token.empty())
        return read_launcher();
    test_on = true;
    mode = Mode::on;
    if (dir.empty())
        fail_closed(std::string(ss::TOKEN_ENV) + " is set without " + ss::RUN_ENV);
    run_dir = dos_path(dir);
    ss::Run r = ss::parse_run(runtime::read_file(run_dir + L"\\" + runtime::wide(ss::RUN_FILE), 1 << 16), token);
    run_id = r.id;
    if (!r.ok)
        fail_closed(r.why + " (" + runtime::narrow(run_dir) + ")");
    run_info = r;
    if (ss::run_saves(r) == ss::RunSaves::launcher) {
        mode = Mode::off;
        swofty::log("[test] test run %s: the test agent's only; no save sandbox (run.json names no saves), so the "
                    "game plays on the session's saves as Play does and the agent refuses career load, advance and "
                    "save now",
                    run_id.c_str());
        return read_launcher();
    }
    saves_dir = run_dir + L"\\" + runtime::wide(r.saves);
    status_w = run_dir + L"\\sandbox.json";
    if (runtime::build_distribution() == "ea") {
        backend = Backend::ea_local;
        remote_a = runtime::narrow(saves_dir) + "\\" + ss::EA_DIR_NAME;
        served_a = remote_a + "\\profile";
        swofty::log("[saves] test run %s: the save sandbox is required; the EA save device is pointed at %s", run_id.c_str(),
                    remote_a.c_str());
        return;
    }
    std::wstring rem = saves_dir + L"\\" + runtime::wide(ss::REMOTE);
    remote_w = rem;
    remote_a = runtime::narrow(rem);
    served_a = remote_a;
    if (!make_dir(rem))
        fail_closed("the sandbox folder " + remote_a + " could not be created");
    build_proxy();
    swofty::log("[saves] test run %s: the save sandbox is required; saves go to %s", run_id.c_str(),
                runtime::narrow(saves_dir).c_str());
}

}

namespace runtime {

bool save_sandbox_test_mode() { return mode == Mode::on && !launcher_on; }

bool save_sandbox_launcher_mode() { return mode == Mode::on && launcher_on; }

std::string save_sandbox_source()
{
    if (launcher_on && mode == Mode::on)
        return "launcher saves (profile " + run_id + ", " + served_a + ")";
    if (test_on && mode == Mode::on)
        return "test sandbox (run " + run_id + ")";
    return runtime::build_distribution() == "ea" ? "the EA copy's own save folder" : "Steam native";
}

std::string save_sandbox_file()
{
    const bool ea = runtime::build_distribution() == "ea";
    std::lock_guard<std::mutex> g(lock);
    if (!last_file.empty())
        return last_file;
    return ea ? "the EA save device reads the profile folder in place" : "save file not observed (Steam reads it natively)";
}

bool save_sandbox_armed() { return armed; }

uint32_t save_sandbox_writes()
{
    if (backend != Backend::ea_local)
        return calls[ss::FileWrite].load();
    if (!armed)
        return 0;
    std::lock_guard<std::mutex> g(lock);
    uint32_t before = ea_saves.saves;
    ss::FolderStamp now = ss::stamp_of(std::filesystem::path(ea_profile_w));
    uint32_t n = ea_saves.observe(now, GetTickCount64());
    if (n > before)
        swofty::log("[saves] %s: the profile save in %s was written in place (%u file(s), %llu bytes)",
                    launcher_on ? "launcher saves" : "test sandbox", runtime::narrow(ea_profile_w).c_str(), now.files,
                    static_cast<unsigned long long>(now.bytes));
    return n;
}

const char *save_sandbox_writes_what()
{
    return backend == Backend::ea_local ? "profile save(s) written in the EA title folder" : "FileWrite(s)";
}

const TestRun *test_run()
{
    static TestRun t;
    read_run();
    if (!test_on || !run_info.ok)
        return nullptr;
    t.dir = run_dir;
    t.id = run_info.id;
    t.token = run_info.token;
    t.sandbox = run_info.sandbox;
    t.agent_v = run_info.agent_v;
    t.dlls = run_info.dlls;
    return &t;
}

bool test_run_live()
{
    const TestRun *t = test_run();
    return t && ss::still_armed(runtime::read_file(t->dir + L"\\" + runtime::wide(ss::RUN_FILE), 1 << 16), t->token);
}

static std::vector<CoreMixins> save_sandbox_mixins()
{
    std::vector<CoreMixins> out;
    if (offered)
        return out;
    offered = true;
    read_run();
    if (mode != Mode::on)
        return out;
    if (!code_ready())
        fail_closed("this build's game code still reads encrypted when the core commits; the sandbox installs only "
                    "where the save device's start can be hooked before it runs (the Steam build)");
    const bool ea = backend == Backend::ea_local;
    for (const char *id : {START, MOUNT, UPLOAD})
        if (!(ea && id == UPLOAD) && !swofty::api->resolve(id))
            fail_closed(std::string(id) + " does not resolve on this build (no verified binding for it in bindings.json)");
    start_addr = swofty::api->resolve(START);
    if (ea) {
        ea_vtable_addr = swofty::api->resolve(EA_VTABLE_ID);
        if (!ea_vtable_addr)
            fail_closed(std::string(EA_VTABLE_ID) +
                        " does not resolve on this build (no verified binding for it in bindings.json)");
    }
    CoreMixins m{MIXIN,
                 {{START, SWOFTY_MIXIN_WRAP, 1000, (void *)&start_entry, (void **)&start_orig},
                  {MOUNT, SWOFTY_MIXIN_WRAP, 1000, (void *)&mount_entry, (void **)&mount_orig}}};
    if (!ea)
        m.mixins.push_back({UPLOAD, SWOFTY_MIXIN_WRAP, 1000, (void *)&upload_entry, (void **)&upload_orig});
    out.push_back(std::move(m));
    return out;
}

static void save_sandbox_commit()
{
    if (!offered || settled || mode != Mode::on)
        return;
    settled = true;
    const bool ea = backend == Backend::ea_local;
    const std::string wraps = ea ? std::string(START) + " and " + MOUNT : std::string(START) + ", " + MOUNT + " and " + UPLOAD;
    if (!core_mixins_active(MIXIN))
        fail_closed("the wraps of " + wraps + " did not install (see the [core] lines above)");
    swofty::log("[saves] %s hooked: %s are wrapped; the sandbox arms when the game starts its save device",
                launcher_on ? "launcher saves" : "test sandbox", wraps.c_str());
}

static loader::FunctionSet save_sandbox_core_set{loader::CoreSetId::save_sandbox, save_sandbox_mixins, save_sandbox_commit};

}
