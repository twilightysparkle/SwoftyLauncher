// Host unit test for the user folder names loader.log leaves out (log_scrub.h). native/test/run_tests.sh log_scrub
// builds and runs it.
#include "../src/loader/log_scrub.h"

#include <cstdio>
#include <string>

static int fails;

static std::string scrubbed(const std::string &text, size_t cap = 512)
{
    char out[512];
    scrub_users(out, cap, text.c_str());
    return out;
}

static void expect(const std::string &in, const std::string &want)
{
    std::string got = scrubbed(in);
    bool ok = got == want;
    printf("%s: %s -> %s\n", ok ? "ok  " : "FAIL", in.c_str(), got.c_str());
    fails += !ok;
}

static void kept(const std::string &line) { expect(line, line); }

int main()
{
    expect("[storage] writing C:\\Users\\Some Body\\AppData\\Local\\Swofty\\addon-data\\a\\b.json",
           "[storage] writing C:\\Users\\<user>\\AppData\\Local\\Swofty\\addon-data\\a\\b.json");
    expect("in c:/users/bob/AppData/Local/Swofty/", "in c:/users/<user>/AppData/Local/Swofty/");
    expect("{\"dir\":\"C:\\\\Users\\\\bob\\\\x\"}", "{\"dir\":\"C:\\\\Users\\\\<user>\\\\x\"}");
    expect("[state] in Z:\\home\\bob\\.local\\share\\swofty\\state\\ (from state.json)",
           "[state] in Z:\\home\\<user>\\.local\\share\\swofty\\state\\ (from state.json)");
    expect("Z:\\run\\media\\bob\\Games\\F1 25 and Z:\\media\\bob\\x",
           "Z:\\run\\media\\<user>\\Games\\F1 25 and Z:\\media\\<user>\\x");
    expect("moved from /home/bob/a to /home/bob/b", "moved from /home/<user>/a to /home/<user>/b");
    expect("two: C:\\Users\\a\\x and D:\\Users\\bob\\y", "two: C:\\Users\\<user>\\x and D:\\Users\\<user>\\y");
    expect("C:\\Users\\O'Brien\\x", "C:\\Users\\<user>\\x");
    expect("C:\\Users\\bob", "C:\\Users\\<user>");
    expect("\"C:\\Users\\bob\": gone", "\"C:\\Users\\<user>\": gone");
    expect("\\Device\\HarddiskVolume3\\Users\\bob\\x.dll", "\\Device\\HarddiskVolume3\\Users\\<user>\\x.dll");
    expect("\\\\?\\C:\\Documents and Settings\\bob\\x", "\\\\?\\C:\\Documents and Settings\\<user>\\x");

    expect("[/home/bob/a]\t/home/bob/b unix:/home/bob/c", "[/home/<user>/a]\t/home/<user>/b unix:/home/<user>/c");

    kept("C:\\users\\steamuser\\AppData\\Local\\Swofty");
    kept("C:\\Users\\Public\\Documents");
    kept("C:\\Users\\<user>\\x");
    kept("GET http://127.0.0.1:80/users/list");
    kept("ui_package/home/screen.gfx and game\\frontend\\home\\a and data\\media\\logo.bk2");
    kept("http://home/x");
    kept("C:\\Games\\Users");
    kept("C:\\Users\\");
    kept("no path at all");
    kept("");

    kept("state in E:\\Stuff\\jane\\Swofty");
    scrub_know("C:\\Users\\Jane Doe\\");
    scrub_know("jane");
    scrub_know("C:\\Users\\steamuser");
    expect("C:\\Users\\Jane Doe is not writable", "C:\\Users\\<user> is not writable");
    expect("state in E:\\Stuff\\JANE\\Swofty and E:\\Stuff\\jane, moved",
           "state in E:\\Stuff\\<user>\\Swofty and E:\\Stuff\\<user>, moved");
    kept("E:\\Stuff\\janet\\x and E:\\jane.txt and E:\\my-jane\\y");
    kept("jane said: no path");

    std::string cut = scrubbed("C:\\Users\\ab\\file", 14);
    bool ok = cut == "C:\\Users\\<use";
    printf("%s: a line with no room left is cut, never past its buffer (%s)\n", ok ? "ok  " : "FAIL", cut.c_str());
    fails += !ok;

    printf(fails ? "%d log_scrub checks failed\n" : "all log_scrub checks passed\n", fails);
    return fails ? 1 : 0;
}
