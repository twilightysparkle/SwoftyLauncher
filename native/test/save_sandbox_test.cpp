// Host unit test for the test save sandbox (save_sandbox_logic.hpp): the run token, the device checks
// made before the Steam remote storage interface is replaced, and the folder that stands in for Steam
// remote storage. The profile save's two files are random bytes here, as opaque to the sandbox as the
// game's encrypted data file and its security index. run_save_sandbox_test.sh builds and runs it.
#include "core/testing/save_sandbox_logic.hpp"

#include <cstdio>
#include <cstring>
#include <filesystem>
#include <random>
#include <string>
#include <vector>

namespace ss = runtime::save_sandbox;
namespace fs = std::filesystem;

static int fails;

static void expect(bool ok, const std::string &what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    fails += !ok;
}

static std::vector<uint8_t> noise(size_t n, uint32_t seed)
{
    std::mt19937 r(seed);
    std::vector<uint8_t> v(n);
    for (auto &b : v)
        b = uint8_t(r());
    return v;
}

static const char *TOKEN = "0123456789abcdef0123456789abcdef";

static std::string esc(const char *s)
{
    std::string o;
    for (; *s; s++)
        o += *s == '\\' ? std::string("\\\\") : std::string(1, *s);
    return o;
}

static void run_token()
{
    std::string good =
        std::string(R"({"schema":1,"run":"20261028-1702","token":")") + TOKEN + R"(","saves":"saves","exe_sha256":"d873"})";
    auto r = ss::parse_run(good, TOKEN);
    expect(r.ok && r.saves == "saves" && r.id == "20261028-1702" && r.exe_sha256 == "d873",
           "run.json with the matching token verifies");
    expect(!ss::parse_run(good, "").ok, "no token in the environment: refused");
    expect(!ss::parse_run(good, "ffffffffffffffffffffffffffffffff").ok, "another run's token: refused");
    expect(!ss::parse_run("", TOKEN).ok, "no run.json: refused");
    expect(!ss::parse_run("{not json", TOKEN).ok, "run.json that does not parse: refused");
    expect(!ss::parse_run(R"({"schema":2,"token":"0123456789abcdef0123456789abcdef","saves":"saves"})", TOKEN).ok,
           "another schema: refused");
    for (const char *saves : {"..", "../saves", "a/b", "a\\b", "C:", ""}) {
        std::string doc = std::string(R"({"schema":1,"token":")") + TOKEN + R"(","saves":")" + saves + "\"}";
        expect(!ss::parse_run(doc, TOKEN).ok, std::string("saves '") + saves + "' is not a plain folder name: refused");
    }
    expect(!ss::parse_run(R"({"schema":1,"token":"short","saves":"saves"})", "short").ok, "a short token: refused");
    expect(r.sandbox && r.agent_v == 0 && r.dlls.empty(), "saves asks for the sandbox; no agent object, no DLLs");
    std::string agent =
        std::string(R"({"schema":1,"run":"r2-b1","token":")") + TOKEN + R"(","agent":{"v":1,"dlls":["dll/my.addon.dll"]}})";
    auto a = ss::parse_run(agent, TOKEN);
    expect(a.ok && !a.sandbox && a.saves.empty() && a.agent_v == 1 && a.dlls.size() == 1 && a.dlls[0] == "dll/my.addon.dll",
           "a run without saves is the agent's only, with its test DLLs");
    expect(ss::run_saves(r) == ss::RunSaves::sandbox && ss::run_saves(a) == ss::RunSaves::launcher,
           "a run with saves plays on its sandbox; a run without plays on the session's launcher saves, not Steam's");
    for (const char *dll : {"../x.dll", "/x.dll", "\\x.dll", "C:x.dll", ""}) {
        std::string doc =
            std::string(R"({"schema":1,"run":"r","token":")") + TOKEN + R"(","agent":{"v":1,"dlls":[")" + esc(dll) + "\"]}}";
        expect(!ss::parse_run(doc, TOKEN).ok, std::string("a test DLL '") + dll + "' outside the agent folder: refused");
    }
    expect(!ss::parse_run(std::string(R"({"schema":1,"run":"../r","token":")") + TOKEN + "\"}", TOKEN).ok,
           "a run id with a path: refused");
    expect(ss::still_armed(agent, TOKEN) && !ss::still_armed(R"({"schema":1,"run":"r2-b1"})", TOKEN) &&
               !ss::still_armed("", TOKEN),
           "a retired run.json (no token) stops the agent");
}

static void paths()
{
    expect(ss::windows_path("/home/player/.local/share/x/test-runs/r1/saves/") ==
               "Z:\\home\\player\\.local\\share\\x\\test-runs\\r1\\saves",
           "a Unix path maps to Wine's Z: drive");
    expect(ss::windows_path("C:\\Users\\a\\saves\\") == "C:\\Users\\a\\saves", "a Windows path stays");
    expect(ss::ansi_path("Z:\\home\\a\\local") && !ss::ansi_path("Z:\\h\xc3\xa9") && !ss::ansi_path(""),
           "the user data folder must be plain ASCII");
    for (const char *u : {"C:\\Users\\Pl\xc3\xa4yer\\AppData\\Local\\Swofty\\saves\\default\\remote",
                          "C:\\Users\\\xd0\x98\xd0\xb2\xd0\xb0\xd0\xbd\\AppData\\Local\\Swofty\\saves\\default\\remote",
                          "C:\\Users\\\xe7\x8e\x8b\\AppData\\Local\\Swofty\\saves\\default\\remote"})
        expect(ss::store_path_ok(u, "default"), std::string("a store under a non-ASCII user folder is accepted: ") + u);
    for (const char *u : {"C:\\Users\\Pl\xe4yer\\saves\\default\\remote", "C:\\Users\\a\x01\\saves\\default\\remote",
                          "C:\\Users\\\xe7\x8e\\saves\\default\\remote"})
        expect(!ss::store_path_ok(u, "default"), "a store path that is not clean UTF-8 is refused");
    for (const char *n : {"savegame@profile#NXDSMWW.BWW", "savegame@profile#QKRHMYXE", "corrupt_saves#7656.zip"})
        expect(ss::valid_name(n), std::string("remote name ") + n + " is valid");
    for (const char *n : {"", ".", "..", "../x", "a/b", "a\\b", "C:x", "x.swofty-tmp", "a..b"})
        expect(!ss::valid_name(n), std::string("remote name '") + n + "' is refused");
}

static void device()
{
    ss::Device d;
    d.readable = true;
    d.vtable = 0x145a5c640;
    d.start = d.start_slot = 0x14413af70;
    d.helper = 0x1000;
    d.iface = 0x2000;
    d.iface_vtable = 0x7ff000;
    d.iface_slots_ok = true;
    d.store_in_cloud = 1;
    d.user_data_len = 60;
    expect(ss::check_device(d).empty(), "the Steam save device passes");
    auto bad = [&](auto change, const char *what) {
        ss::Device x = d;
        change(x);
        std::string why = ss::check_device(x);
        printf("      %s -> %s\n", what, why.c_str());
        expect(!why.empty(), std::string("refused: ") + what);
    };
    bad([](ss::Device &x) { x.readable = false; }, "an unreadable device");
    bad([](ss::Device &x) { x.start_slot = 0x14413b000; }, "a device whose slot +0x08 is another function");
    bad([](ss::Device &x) { x.start = x.start_slot = 0; }, "no resolved start");
    bad([](ss::Device &x) { x.helper = 0; }, "no Steam helper (local saves)");
    bad([](ss::Device &x) { x.store_in_cloud = 0; }, "m_storeInCloud off (local saves in the player's folder)");
    bad([](ss::Device &x) { x.iface = 0; }, "no remote storage interface");
    bad([](ss::Device &x) { x.iface_vtable_in_game = true; }, "an interface whose vtable is in the game");
    bad([](ss::Device &x) { x.iface_slots_ok = false; }, "an interface whose slots are not code");
    bad([](ss::Device &x) { x.user_data_len = ss::USER_DATA_CAP; }, "an unterminated user data folder");
}

static void slots()
{
    int n = 0;
    for (int i = 0; i < ss::SLOTS; i++)
        n += ss::served(i);
    expect(n == 19, "19 slots are served from the folder, the rest answer 0");
    for (int i : {ss::FileWrite, ss::FileRead, ss::FileDelete, ss::FileExists, ss::GetFileSize, ss::GetFileTimestamp,
                  ss::GetFileCount, ss::GetFileNameAndSize})
        expect(ss::served(i), std::string("the save device's slot ") + ss::slot_name(i) + " is served");
    for (int i : {int(ss::FileWriteAsync), int(ss::FileReadAsync), int(ss::FileShare), int(ss::FileWriteStreamOpen), 24, 40})
        expect(!ss::served(i), std::string("slot ") + ss::slot_name(i) + " is not served");
    expect(std::string(ss::slot_name(ss::GetFileNameAndSize)) == "GetFileNameAndSize" &&
               std::string(ss::slot_name(ss::EndFileWriteBatch)) == "EndFileWriteBatch",
           "slot names follow the v016 declaration order");
}

static void folder(const fs::path &tmp)
{
    fs::remove_all(tmp);
    ss::RemoteDir dir(tmp / "remote");
    expect(dir.count() == 0, "an empty sandbox lists no files, even before its folder exists");
    auto data = noise(894408, 1), index = noise(416, 2);
    expect(dir.write("savegame@profile#NXDSMWW.BWW", data.data(), int32_t(data.size())), "FileWrite of the data file");
    expect(dir.write("savegame@profile#QKRHMYXE", index.data(), int32_t(index.size())), "FileWrite of the index");
    std::vector<uint8_t> back(data.size() + 100);
    expect(dir.read("savegame@profile#NXDSMWW.BWW", back.data(), int32_t(back.size())) == int32_t(data.size()) &&
               std::equal(data.begin(), data.end(), back.begin()),
           "FileRead returns the data file byte for byte");
    std::vector<uint8_t> small(100);
    expect(dir.read("savegame@profile#QKRHMYXE", small.data(), 100) == 100 &&
               std::equal(small.begin(), small.end(), index.begin()),
           "FileRead into a short buffer returns its first bytes");
    expect(dir.size("savegame@profile#QKRHMYXE") == 416 && dir.size("missing") == 0, "GetFileSize");
    expect(dir.exists("savegame@profile#QKRHMYXE") && !dir.exists("savegame@profile#X"), "FileExists");
    int64_t now = std::chrono::duration_cast<std::chrono::seconds>(std::chrono::system_clock::now().time_since_epoch()).count();
    int64_t ts = dir.timestamp("savegame@profile#QKRHMYXE");
    expect(ts > now - 120 && ts < now + 120, "GetFileTimestamp is the file's write time in Unix seconds");
    expect(dir.count() == 2, "GetFileCount lists both files");
    int32_t sz = -1;
    std::string first = dir.name_at(0, &sz);
    expect(first == "savegame@profile#NXDSMWW.BWW" && sz == int32_t(data.size()), "GetFileNameAndSize(0)");
    expect(std::string(dir.name_at(1, &sz)) == "savegame@profile#QKRHMYXE" && sz == 416, "GetFileNameAndSize(1)");
    expect(std::string(dir.name_at(2, &sz)).empty() && sz == 0, "GetFileNameAndSize past the end is empty");
    auto index2 = noise(416, 3);
    expect(dir.write("savegame@profile#QKRHMYXE", index2.data(), 416), "FileWrite over an existing file");
    expect(dir.read("savegame@profile#QKRHMYXE", small.data(), 100) == 100 &&
               std::equal(small.begin(), small.end(), index2.begin()),
           "the rewrite replaced the bytes");
    expect(!fs::exists(tmp / "remote" / "savegame@profile#QKRHMYXE.swofty-tmp"), "no temporary file is left");
    fs::create_directories(tmp / "remote" / "sub");
    std::ofstream(tmp / "remote" / "stray.swofty-tmp") << "x";
    expect(dir.count() == 2, "folders and temporary files are not listed");
    expect(!dir.write("../escape", data.data(), 10) && !fs::exists(tmp / "escape"), "a name that leaves the folder is refused");
    expect(!dir.write("a\\b", data.data(), 10), "a name with a separator is refused");
    expect(dir.write("empty", nullptr, 0) && dir.exists("empty") && dir.size("empty") == 0, "an empty file round-trips");
    expect(dir.remove("empty") && !dir.exists("empty") && !dir.remove("empty"), "FileDelete, twice");
    expect(dir.used() == data.size() + 416, "the quota counts the files' bytes");
    const std::string left = "savegame@profile#NXDSMWW.BWW.stmp", alone = "savegame@profile#D1990.UEL.stmp";
    std::ofstream(tmp / "remote" / left);
    std::ofstream(tmp / "remote" / alone) << "half";
    expect(dir.count() == 2, "Steam's leftovers are not listed, with or without their save file");
    expect(std::string(dir.name_at(2, &sz)).empty(), "GetFileNameAndSize has none of them either");
    expect(dir.exists(left) && dir.size(alone) == 4 && dir.read(alone, small.data(), 100) == 4,
           "a leftover is still there by its exact name");
    auto reported = dir.new_leftovers();
    expect(reported.size() == 1 && reported[0].first == alone && reported[0].second == 4,
           "only a leftover with bytes is named for the log");
    expect(dir.new_leftovers().empty(), "and only once");
    expect(fs::exists(tmp / "remote" / left) && fs::exists(tmp / "remote" / alone), "nothing is deleted");
    std::ofstream(tmp / "remote" / "notes.stmp") << "x";
    expect(dir.count() == 3, "a .stmp that is not a profile save file's is listed");
    fs::remove_all(tmp);
}

static std::string settings_with(const std::string &block)
{
    return std::string("{\"schema\":1,\"profile\":\"default\",\"addons\":[]") + (block.empty() ? "" : "," + block) + "}";
}

static const char *GOOD = "{\"launcher_saves\":{\"profile\":\"default\",\"remote\":\"Z:\\\\home\\\\me\\\\."
                          "local\\\\share\\\\swofty\\\\saves\\\\default\\\\remote\"}}";

static void launcher()
{
    std::string good = std::string(GOOD).substr(1, std::string(GOOD).size() - 2);
    ss::Launcher l = ss::parse_launcher(settings_with(good));
    expect(l.present && l.ok && l.profile == "default", "launcher saves: a settings block names the profile and its store");
    expect(l.remote == "Z:\\home\\me\\.local\\share\\swofty\\saves\\default\\remote",
           "launcher saves: the store path is kept as written");
    expect(!ss::parse_launcher(settings_with("")).present, "launcher saves: no block, no launcher mode");
    expect(!ss::parse_launcher("").present && !ss::parse_launcher("not json").present,
           "launcher saves: no readable settings, no launcher mode");

    auto bad = [&](const std::string &block, const char *what) {
        ss::Launcher b = ss::parse_launcher(settings_with(block));
        expect(b.present && !b.ok && !b.why.empty(), what);
    };
    bad("\"launcher_saves\":3", "launcher saves: a block that is not an object fails");
    bad("\"launcher_saves\":{\"remote\":\"Z:\\\\x\\\\saves\\\\default\\\\remote\"}",
        "launcher saves: a block without a profile fails");
    bad("\"launcher_saves\":{\"profile\":\"default\"}", "launcher saves: a block without a store fails");
    bad("\"launcher_saves\":{\"profile\":\"..\",\"remote\":\"Z:\\\\x\\\\saves\\\\..\\\\remote\"}",
        "launcher saves: a profile that is not a plain name fails");
    bad("\"launcher_saves\":{\"profile\":\"default\",\"remote\":\"Z:\\\\x\\\\saves\\\\other\\\\remote\"}",
        "launcher saves: a store of another profile fails");
    bad("\"launcher_saves\":{\"profile\":\"default\",\"remote\":\"Z:\\\\x\\\\saves\\\\default\\\\remote\\\\..\\\\..\"}",
        "launcher saves: a store that climbs out fails");
    bad("\"launcher_saves\":{\"profile\":\"default\",\"remote\":\"Z:\\\\x\\\\default\\\\remote\"}",
        "launcher saves: a store outside saves/ fails");
    bad("\"launcher_saves\":{\"profile\":\"default\",\"remote\":\"\"}", "launcher saves: an empty store path fails");

    ss::Launcher on = ss::parse_launcher(settings_with(good));
    ss::Launcher none;
    ss::Launcher broken = ss::parse_launcher(settings_with("\"launcher_saves\":3"));
    using M = ss::Mode;
    expect(ss::select_mode(false, on, false, "steam", false).mode == M::launcher, "mode: launcher saves on a Steam copy");
    expect(ss::select_mode(false, on, false, "unknown", false).mode == M::launcher,
           "mode: launcher saves on a build the set does not name");
    expect(ss::select_mode(false, none, false, "steam", false).mode == M::off, "mode: no block is off");
    expect(ss::select_mode(false, on, true, "steam", false).mode == M::off, "mode: the once-on-Steam opt-out is off");
    auto ea = ss::select_mode(false, on, false, "ea", false);
    expect(ea.mode == M::off && ea.why.find("EA copy") != std::string::npos,
           "mode: the EA copy keeps its own saves until its backend lands");
    expect(ss::select_mode(false, on, false, "ea", true).mode == M::launcher,
           "mode: the EA copy joins once its backend is there");
    expect(ss::select_mode(false, broken, false, "steam", false).mode == M::fail, "mode: a broken block fails closed");
    expect(ss::select_mode(false, broken, false, "ea", false).mode == M::off,
           "mode: a broken block on the EA copy stays off with it");
    expect(ss::select_mode(true, on, false, "steam", false).mode == M::test, "mode: a test run keeps its own sandbox");
    expect(ss::select_mode(true, none, true, "ea", false).mode == M::test, "mode: a test run ignores the launcher's inputs");
    expect(ss::EXIT_LAUNCHER == 93 && ss::EXIT_LAUNCHER != ss::EXIT_TEST, "the launcher saves ending has its own exit code");
}

static void launcher_store(const fs::path &tmp)
{
    fs::path store = tmp / "saves" / "default" / "remote";
    ss::RemoteDir dir(store);
    auto data = noise(70000, 5);
    expect(dir.write("savegame@profile#NXDSMWW.BWW", data.data(), int32_t(data.size())),
           "launcher store: a first write creates saves/<profile>/remote");
    expect(fs::is_regular_file(store / "savegame@profile#NXDSMWW.BWW"), "launcher store: the file lands in the store folder");
    expect(dir.count() == 1 && dir.exists("savegame@profile#NXDSMWW.BWW"),
           "launcher store: it lists what the launcher copied in");
    fs::remove_all(tmp / "saves");
}

// The EA copy's save device as Game_Read_GameConfig and Ne_SaveSystem_InitDevice lay it out: the device (vtable,
// user interface +0x10, config +0x18), the save system's title config and the user interface's copy of it at +0xa8.
struct FakeEa {
    alignas(16) uint8_t mem[0x1000] = {};
    static constexpr size_t VTABLE = 0x40, CONFIG = 0x100, UI = 0x500, NAME = 0xa00, UI_NAME = 0xa80;
    static constexpr uintptr_t START = 0x140001000;

    uintptr_t at(size_t off) { return reinterpret_cast<uintptr_t>(mem + off); }
    template <class T> void put(size_t off, T v) { memcpy(mem + off, &v, sizeof v); }
    void wide(size_t off, const std::wstring &s)
    {
        for (size_t i = 0; i <= s.size(); i++)
            put<uint16_t>(off + 2 * i, i < s.size() ? uint16_t(s[i]) : 0);
    }
    void config(size_t off, size_t name_off, const std::wstring &title)
    {
        put<uint64_t>(off + 0x08, ss::EA_NAME_CAP);
        put<uintptr_t>(off + ss::EA_CONFIG_NAME_PTR, at(name_off));
        memcpy(mem + name_off, "F1 25", 6);
        put<uint64_t>(off + ss::EA_CONFIG_CAP, ss::EA_TITLE_CAP);
        put<uintptr_t>(off + ss::EA_CONFIG_PTR, at(off + ss::EA_CONFIG_INLINE));
        wide(off + ss::EA_CONFIG_INLINE, title);
    }
    FakeEa(const std::wstring &title)
    {
        put<uintptr_t>(0, at(VTABLE));
        put<uintptr_t>(VTABLE + 8, START);
        put<uintptr_t>(ss::EA_DEVICE_UI, at(UI));
        put<uintptr_t>(ss::EA_DEVICE_CONFIG, at(CONFIG));
        config(CONFIG, NAME, title);
        config(UI + ss::EA_UI_CONFIG, UI_NAME, title);
    }
    uintptr_t device() { return at(0); }
    std::wstring title_at(size_t config_off)
    {
        std::wstring s;
        for (size_t i = 0;; i++) {
            uint16_t c = 0;
            memcpy(&c, mem + config_off + ss::EA_CONFIG_INLINE + 2 * i, 2);
            if (!c)
                return s;
            s += wchar_t(c);
        }
    }
};

static bool host_read(uintptr_t at, void *out, size_t n)
{
    memcpy(out, reinterpret_cast<const void *>(at), n);
    return true;
}

static bool host_write(uintptr_t at, const void *in, size_t n)
{
    memcpy(reinterpret_cast<void *>(at), in, n);
    return true;
}

// The user interface's prompt before a load (vt+0x10): the load's config against its own copy, by name and title.
static bool asks_import(FakeEa &f)
{
    ss::EaDevice d = ss::read_ea_device(f.device(), FakeEa::START, host_read);
    return d.config.name != d.ui_config.name || d.config.title != d.ui_config.title;
}

static void ea_device_mapping()
{
    const std::wstring own = L"C:\\users\\steamuser\\AppData\\Local\\F1 25\\savegame\\ea";
    const std::wstring store = L"Z:\\home\\u\\.local\\share\\swofty\\saves\\default\\ea";
    FakeEa f(own);
    uintptr_t vt = f.at(FakeEa::VTABLE);
    ss::EaDevice d = ss::read_ea_device(f.device(), FakeEa::START, host_read);
    expect(d.readable && d.config.title == own && d.config.name == "F1 25" && d.ui == f.at(FakeEa::UI) &&
               d.ui_config.title == own && d.ui_config.name == "F1 25",
           "ea device: the device's title config and its user interface's copy are read");
    expect(ss::check_ea_device(d, vt).empty(), "ea device: the expected layout passes");
    expect(!asks_import(f), "ea device: the game's own folder in both copies asks nothing before a load");

    FakeEa only_device(own);
    ss::EaDevice od = ss::read_ea_device(only_device.device(), FakeEa::START, host_read);
    expect(ss::write_ea_title(od.config, store, host_write) && asks_import(only_device),
           "ea device: pointing only the save system at the store makes the prompt ask to import profile data");

    std::vector<uint8_t> before(f.mem, f.mem + sizeof f.mem);
    expect(ss::point_ea_device(d, store, host_read, host_write).empty(), "ea device: both copies take the store");
    expect(f.title_at(FakeEa::CONFIG) == store && f.title_at(FakeEa::UI + ss::EA_UI_CONFIG) == store,
           "ea device: the save system and its user interface both name the store");
    expect(!asks_import(f), "ea device: with both copies on the store the game asks nothing before a load");
    size_t changed_outside = 0;
    for (size_t i = 0; i < sizeof f.mem; i++) {
        bool in_title =
            (i >= FakeEa::CONFIG + ss::EA_CONFIG_INLINE && i < FakeEa::CONFIG + ss::EA_CONFIG_INLINE + 2 * ss::EA_TITLE_CAP) ||
            (i >= FakeEa::UI + ss::EA_UI_CONFIG + ss::EA_CONFIG_INLINE &&
             i < FakeEa::UI + ss::EA_UI_CONFIG + ss::EA_CONFIG_INLINE + 2 * ss::EA_TITLE_CAP);
        changed_outside += !in_title && f.mem[i] != before[i];
    }
    expect(changed_outside == 0, "ea device: nothing outside the two title buffers is written");
    expect(!ss::point_ea_device(d, std::wstring(ss::EA_TITLE_CAP, L'a'), host_read, host_write).empty() &&
               f.title_at(FakeEa::CONFIG) == store,
           "ea device: a folder that does not fit the buffer is refused before anything is written");
    expect(ss::point_ea_device(d, std::wstring(ss::EA_TITLE_CAP - 1, L'a'), host_read, host_write).empty(),
           "ea device: a folder of 259 characters fits");

    auto bad = [&](auto edit, const char *what) {
        FakeEa e(own);
        edit(e);
        expect(!ss::check_ea_device(ss::read_ea_device(e.device(), FakeEa::START, host_read), vt).empty(), what);
    };
    bad([](FakeEa &e) { e.put<uintptr_t>(ss::EA_DEVICE_UI, 0); }, "ea device: no user interface fails closed");
    bad([](FakeEa &e) { e.put<uint64_t>(FakeEa::UI + ss::EA_UI_CONFIG + ss::EA_CONFIG_CAP, 0x80); },
        "ea device: a user interface copy of another buffer size fails closed");
    bad([](FakeEa &e) { e.put<uintptr_t>(FakeEa::UI + ss::EA_UI_CONFIG + ss::EA_CONFIG_PTR, e.at(0x900)); },
        "ea device: a user interface copy held outside the interface fails closed");
    bad([](FakeEa &e) { e.wide(FakeEa::UI + ss::EA_UI_CONFIG + ss::EA_CONFIG_INLINE, L"C:\\other\\savegame\\ea"); },
        "ea device: a user interface naming another folder fails closed");
    bad([](FakeEa &e) { memcpy(e.mem + FakeEa::UI_NAME, "F1 24", 6); },
        "ea device: a user interface naming another title fails closed");
    bad([](FakeEa &e) { e.put<uintptr_t>(FakeEa::VTABLE + 8, FakeEa::START + 0x10); },
        "ea device: a vtable slot that is not Start fails closed");
}

static void ea_backend(const fs::path &tmp)
{
    ss::EaDevice d;
    d.readable = true;
    d.vtable = 0x1000;
    d.start = d.start_slot = 0x2000;
    d.config.cap = d.ui_config.cap = 0x104;
    d.config.inline_at = d.config.ptr = 0x5000;
    d.ui = 0x6000;
    d.ui_config.readable = true;
    d.ui_config.inline_at = d.ui_config.ptr = 0x6120;
    d.config.title = d.ui_config.title = L"C:\\users\\steamuser\\AppData\\Local\\F1 25\\savegame\\ea";
    d.config.name = d.ui_config.name = "F1 25";
    expect(ss::check_ea_device(d, 0x1000).empty(), "ea device: the expected layout passes");
    auto bad = [&](auto edit, const char *what) {
        ss::EaDevice e = d;
        edit(e);
        expect(!ss::check_ea_device(e, 0x1000).empty(), what);
    };
    bad([](ss::EaDevice &e) { e.readable = false; }, "ea device: unreadable fails closed");
    bad([](ss::EaDevice &e) { e.start_slot = 0x3000; }, "ea device: a vtable slot that is not Start fails closed");
    bad([](ss::EaDevice &e) { e.vtable = 0x1008; }, "ea device: another vtable fails closed");
    bad([](ss::EaDevice &e) { e.config.cap = 0x80; }, "ea device: another buffer size fails closed");
    bad([](ss::EaDevice &e) { e.config.ptr = 0x9000; }, "ea device: a title folder held outside the save system fails closed");
    bad([](ss::EaDevice &e) { e.config.title = e.ui_config.title = L"C:\\users\\x\\savegame"; },
        "ea device: a title folder that is not savegame\\ea fails closed");
    bad([](ss::EaDevice &e) { e.config.title.clear(); }, "ea device: an unterminated or empty title folder fails closed");
    bad([](ss::EaDevice &e) { e.ui_config.readable = false; }, "ea device: an unreadable user interface fails closed");
    bad([](ss::EaDevice &e) { e.config.name = e.ui_config.name = ""; }, "ea device: a title config with no name fails closed");
    d.config.title = d.ui_config.title = L"C:\\USERS\\X\\SAVEGAME\\EA";
    expect(ss::check_ea_device(d, 0x1000).empty(), "ea device: the folder match ignores case");

    expect(ss::ea_title_dir("Z:\\home\\u\\saves\\default\\remote", "default") == "Z:\\home\\u\\saves\\default\\ea",
           "ea title: the store's sibling ea folder");
    expect(ss::ea_title_dir("Z:\\home\\u\\saves\\default\\remote\\", "default") == "Z:\\home\\u\\saves\\default\\ea",
           "ea title: a trailing separator is dropped");
    expect(ss::ea_title_dir("Z:\\home\\u\\saves\\other\\remote", "default").empty(),
           "ea title: another profile's store is refused");
    expect(ss::ea_title_dir("Z:\\home\\u\\..\\saves\\default\\remote", "default").empty(), "ea title: a parent step is refused");
    expect(ss::ea_title_dir("Z:\\" + std::string(300, 'a') + "\\saves\\default\\remote", "default").empty(),
           "ea title: a folder longer than the device's buffer is refused");
    expect(ss::select_mode(
               false,
               ss::parse_launcher(
                   "{\"launcher_saves\":{\"profile\":\"default\",\"remote\":\"Z:\\\\h\\\\saves\\\\default\\\\remote\"}}"),
               false, "ea", true)
                   .mode == ss::Mode::launcher,
           "mode: the EA copy runs launcher saves once its backend is on");
    expect(ss::select_mode(
               false,
               ss::parse_launcher(
                   "{\"launcher_saves\":{\"profile\":\"default\",\"remote\":\"Z:\\\\h\\\\saves\\\\default\\\\remote\"}}"),
               false, "ea", false)
                   .mode == ss::Mode::off,
           "mode: with the EA backend off the EA copy keeps its own saves");

    fs::path title = tmp / "saves" / "default" / "ea";
    fs::create_directories(title / "profile");
    expect(fs::is_directory(title / "profile"), "ea store: the title folder holds profile/ for the device to mount in place");
    fs::remove_all(tmp / "saves");
}

static void ea_test_run(const fs::path &tmp)
{
    expect(ss::run_ea_title_dir("Z:\\h\\test-runs\\r1\\saves") == "Z:\\h\\test-runs\\r1\\saves\\ea",
           "ea test run: the title folder is the run's saves\\ea");
    expect(ss::run_ea_title_dir("Z:\\h\\test-runs\\r1\\saves\\") == "Z:\\h\\test-runs\\r1\\saves\\ea",
           "ea test run: a trailing separator is dropped");
    expect(ss::run_ea_title_dir("/h/test-runs/r1/saves") == "/h/test-runs/r1/saves/ea",
           "ea test run: the folder keeps its separator");
    expect(ss::run_ea_title_dir("Z:\\h\\..\\r1\\saves").empty(), "ea test run: a parent step is refused");
    expect(ss::run_ea_title_dir("saves").empty(), "ea test run: a bare folder name is refused");
    expect(ss::run_ea_title_dir("").empty(), "ea test run: no folder is refused");
    expect(ss::run_ea_title_dir("Z:\\" + std::string(300, 'a') + "\\saves").empty(),
           "ea test run: a folder longer than the device's buffer is refused");

    fs::path profile = tmp / "ea-run" / "saves" / "ea" / "profile";
    fs::remove_all(tmp / "ea-run");
    fs::create_directories(profile);
    ss::FolderStamp empty = ss::stamp_of(profile);
    expect(empty.files == 0 && empty.bytes == 0, "ea save: an empty profile folder stamps as empty");
    expect(ss::stamp_of(tmp / "ea-run" / "missing").files == 0, "ea save: a missing folder stamps as empty without throwing");
    auto data = noise(4096, 9);
    FILE *f = fopen((profile / "NXDSMWW.BWW").string().c_str(), "wb");
    fwrite(data.data(), 1, data.size(), f);
    fclose(f);
    ss::FolderStamp one = ss::stamp_of(profile);
    expect(one.files == 1 && one.bytes == 4096 && !(one == empty), "ea save: a written file changes the stamp");
    fs::create_directories(profile / "sub");
    expect(ss::stamp_of(profile) == one, "ea save: a folder inside the profile folder is not a save file");
    fs::remove_all(tmp / "ea-run");

    ss::SaveSettle w;
    w.start(empty, 1000);
    expect(w.observe(empty, 1500) == 0, "ea save: no change, no save");
    expect(w.observe(one, 2000) == 0, "ea save: a change starts a save but does not end it");
    ss::FolderStamp grown = one;
    grown.bytes += 100;
    expect(w.observe(grown, 2600) == 0, "ea save: a file still growing keeps the save open");
    expect(w.observe(grown, 3599) == 0, "ea save: under the settle time the save is still open");
    expect(w.observe(grown, 3600) == 1, "ea save: unchanged for the settle time ends the save");
    expect(w.observe(grown, 9000) == 1, "ea save: a settled folder counts its save once");
    ss::FolderStamp later = grown;
    later.newest += 1;
    expect(w.observe(later, 9100) == 1 && w.observe(later, 10100) == 2, "ea save: the next save counts again");
}

static std::vector<uint8_t> read_all(const ss::RemoteDir &d, const std::string &name)
{
    std::vector<uint8_t> out(2 << 20);
    out.resize(size_t(d.read(name, out.data(), int32_t(out.size()))));
    return out;
}

static void pair(const fs::path &tmp)
{
    const std::string data = "savegame@profile#NXDSMWW.BWW", index = "savegame@profile#QKRHMYXE";
    fs::remove_all(tmp);
    auto d1 = noise(5000, 11), i1 = noise(416, 12), d2 = noise(6000, 13), i2 = noise(416, 14);
    {
        ss::RemoteDir dir(tmp / "remote");
        expect(dir.write(data, d1.data(), int32_t(d1.size())) && dir.write(index, i1.data(), 416),
               "pair: the first pair is written");
        expect(dir.commit(), "pair: a whole pair commits");
        expect(!fs::exists(tmp / "remote" / ss::PENDING_NAME) && !fs::exists(tmp / "remote" / (data + ss::PREV_SUFFIX)),
               "pair: a committed pair leaves no pending record and no previous copy");
    }
    {
        ss::RemoteDir dir(tmp / "remote");
        expect(dir.write(data, d2.data(), int32_t(d2.size())), "pair: the new data file is written");
        expect(fs::exists(tmp / "remote" / ss::PENDING_NAME) && fs::exists(tmp / "remote" / (data + ss::PREV_SUFFIX)),
               "pair: the old data file is kept and a pending record names it");
        expect(!dir.commit(), "pair: a batch with the data file only does not commit");
        int32_t n = dir.count();
        expect(n == 2, "pair: the pending record and the previous copy are not listed as saves");
    }
    {
        ss::RemoteDir after_crash(tmp / "remote");
        auto r = after_crash.recover(true);
        expect(r.kind == ss::RemoteDir::Recovery::rolled_back, "pair: a torn pair rolls back at the next mount");
        expect(read_all(after_crash, data) == d1 && read_all(after_crash, index) == i1,
               "pair: the old data file and index are back");
        expect(!fs::exists(tmp / "remote" / ss::PENDING_NAME) && !fs::exists(tmp / "remote" / (data + ss::PREV_SUFFIX)),
               "pair: recovery clears the record and the previous copies");
        expect(after_crash.recover(true).kind == ss::RemoteDir::Recovery::none, "pair: nothing is left to recover");
    }
    {
        ss::RemoteDir dir(tmp / "remote");
        dir.write(index, i2.data(), 416);
        dir.write(data, d2.data(), int32_t(d2.size()));
    }
    {
        ss::RemoteDir after_crash(tmp / "remote");
        auto r = after_crash.recover(true);
        expect(r.kind == ss::RemoteDir::Recovery::rolled_forward, "pair: a whole pair with a record left is kept");
        expect(read_all(after_crash, data) == d2 && read_all(after_crash, index) == i2,
               "pair: the new pair stands, index written first or last");
        expect(!fs::exists(tmp / "remote" / (index + ss::PREV_SUFFIX)), "pair: the previous copies go");
    }
    fs::remove_all(tmp);
    {
        ss::RemoteDir dir(tmp / "remote");
        dir.write(data, d1.data(), int32_t(d1.size()));
    }
    {
        ss::RemoteDir after_crash(tmp / "remote");
        expect(after_crash.recover(true).kind == ss::RemoteDir::Recovery::rolled_back && !after_crash.exists(data),
               "pair: a first save cut off before its index leaves no file");
    }
    {
        ss::RemoteDir dir(tmp / "remote");
        dir.write(data, d1.data(), int32_t(d1.size()));
        dir.write(index, i1.data(), 416);
        dir.commit();
        expect(dir.remove(data) && dir.remove(index) && dir.commit(), "pair: a batch of only deletions commits");
        expect(!dir.exists(data) && !fs::exists(tmp / "remote" / ss::PENDING_NAME), "pair: deleted files stay deleted");
    }
    {
        ss::RemoteDir dir(tmp / "remote");
        dir.write(data, d1.data(), int32_t(d1.size()));
        dir.write(index, i1.data(), 416);
        dir.commit();
        dir.remove(data);
    }
    {
        ss::RemoteDir after_crash(tmp / "remote");
        expect(after_crash.recover(true).kind == ss::RemoteDir::Recovery::rolled_back && read_all(after_crash, data) == d1,
               "pair: a delete cut off with the batch open puts the file back");
    }
    {
        ss::RemoteDir dir(tmp / "remote");
        dir.write(data, d1.data(), int32_t(d1.size()));
        dir.write(index, i1.data(), 416);
        dir.commit();
        expect(dir.write("backup", d1.data(), 8) && dir.settle_lone() && dir.remove("backup") && dir.settle_lone(),
               "pair: a write and a delete outside a batch settle at once");
    }
    {
        ss::RemoteDir after(tmp / "remote");
        expect(!after.exists("backup") && !fs::exists(tmp / "remote" / ss::PENDING_NAME) &&
                   !fs::exists(tmp / "remote" / ("backup" + std::string(ss::PREV_SUFFIX))) &&
                   after.recover(true).kind == ss::RemoteDir::Recovery::none && read_all(after, data) == d1,
               "pair: a delete outside a batch leaves no record and stays deleted at the next mount");
    }
    expect(!ss::valid_name("a" + std::string(ss::PREV_SUFFIX)) && !ss::valid_name(ss::PENDING_NAME) &&
               ss::RemoteDir::is_index(index) && !ss::RemoteDir::is_index(data),
           "pair: bookkeeping files are not valid remote names; the index is told by its tail");
    fs::remove_all(tmp);
}

int main(int argc, char **argv)
{
    fs::path tmp = argc > 1 ? fs::path(argv[1]) : fs::temp_directory_path() / "save_sandbox_test";
    run_token();
    paths();
    device();
    slots();
    folder(tmp);
    launcher();
    launcher_store(tmp);
    pair(tmp / "pair");
    ea_device_mapping();
    ea_backend(tmp);
    ea_test_run(tmp);
    printf("%s (%d failure(s))\n", fails ? "SOME FAILED" : "ALL PASSED", fails);
    return fails ? 1 : 0;
}
