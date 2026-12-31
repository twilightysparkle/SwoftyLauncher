// Host unit test for the storage path logic (storage_logic.hpp): the relative paths an addon may name, the
// data folder root its files move to when the game can't create files in its addon folder, and the
// listing of a folder split between that root and the game folder. native/test/run_tests.sh storage_logic builds and runs it.
#include "core/runtime/storage_logic.hpp"

#include <cstdio>
#include <string>
#include <utility>
#include <vector>

namespace sl = runtime::storage_logic;

static int fails;

static void expect(bool ok, const std::string &what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    fails += !ok;
}

static std::string rel(const char *path, bool allow_root = false)
{
    std::string out;
    return sl::inside(path, allow_root, out) ? out : "(refused: " + out + ")";
}

int main()
{
    expect(rel("careers.json") == "careers.json", "a plain name stays as it is");
    expect(rel("slots\\1\\state.json") == "slots/1/state.json", "backslashes become slashes");
    expect(rel("a/..b/c") == "a/..b/c", "a name starting with two dots is not a climb");
    expect(rel("../escape.txt") == "(refused: ../escape.txt)", "a climb above the folder is refused");
    expect(rel("a\\..\\..\\b") == "(refused: a/../../b)", "a backslash climb is refused");
    expect(rel("save/..") == "(refused: save/..)", "a trailing climb is refused");
    expect(rel("/abs.txt") == "(refused: /abs.txt)", "an absolute path is refused");
    expect(rel("Z:\\drive.txt") == "(refused: Z:/drive.txt)", "a drive letter is refused");
    expect(rel("") == "(refused: )", "an empty path is refused for a file");
    expect(rel(nullptr) == "(refused: )", "a null path is refused for a file");
    expect(rel("", true).empty() && rel(".", true).empty() && rel(nullptr, true).empty(),
           "the folder itself is the empty path where a folder is allowed");
    expect(rel("inbox", true) == "inbox", "a subfolder lists as itself");
    expect(rel(sl::MARK) == std::string("(refused: ") + sl::MARK + ")", "the data folder mark is not an addon's file");
    expect(rel(sl::PROBE) == std::string("(refused: ") + sl::PROBE + ")", "the write test file is not an addon's file");
    expect(rel("slots/.swofty-data-folder") == "slots/.swofty-data-folder", "the mark's name in a subfolder is a file");

    expect(sl::data_root(L"C:\\Users\\player\\AppData\\Local\\Swofty", L"swofty.progressive") ==
               L"C:\\Users\\player\\AppData\\Local\\Swofty\\addon-storage\\swofty.progressive\\",
           "the data root is addon-storage/<id>/ in the data folder");
    expect(sl::data_root(L"C:\\Users\\player\\AppData\\Local\\Swofty\\", L"a.b") ==
               L"C:\\Users\\player\\AppData\\Local\\Swofty\\addon-storage\\a.b\\",
           "a trailing backslash on the data folder is dropped");
    expect(sl::data_root(L"", L"a.b").empty(), "no data folder, no data root");
    expect(sl::data_root(L"C:\\x", L"").empty(), "no addon, no data root");

    expect(sl::join(L"C:\\d\\", L"slots/1/state.json") == L"C:\\d\\slots\\1\\state.json",
           "a relative path joins its root with backslashes");
    expect(sl::join(L"C:\\d\\", L"") == L"C:\\d\\", "the empty path is the root");

    expect(sl::merge_listing("careers.json\nslots/\n", "careers.json\ndata/\nnative/\n") ==
               "careers.json\nslots/\ndata/\nnative/\n",
           "the listing has the data folder's names, then the game folder's others");
    expect(sl::merge_listing("", "a.txt\nb/\n") == "a.txt\nb/\n", "an empty data folder lists the game folder");
    expect(sl::merge_listing("a.txt\n", "") == "a.txt\n", "an empty game folder lists the data folder");
    expect(sl::merge_listing("x/\n", "x\ny\n") == "x/\ny\n", "a name in both is listed once, as the data folder has it");
    expect(sl::merge_listing("", std::string(sl::PROBE) + "\nz\n") == "z\n", "the write test file is never listed");
    expect(sl::merge_listing(std::string(sl::MARK) + "\nseasons.json\n", "data/\n") == "seasons.json\ndata/\n",
           "the data folder mark is never listed");

    expect(rel("./a") == "a" && rel("a//b") == "a/b" && rel("a/.") == "a" && rel("a/./b") == "a/b",
           "one file has one spelling: dot parts and repeated slashes are gone");
    expect(rel("a./b. ") == "a/b" && rel("a...") == "a", "and the dots and spaces Windows drops");
    expect(rel("a/") == "a/" && rel("d/", true) == "d", "a file name ending in a slash stays one, a folder's does not matter");
    expect(rel(". /x") != "x" && rel(".. /x").starts_with("(refused"), "a name that is only dots and spaces is refused");

    {
        struct Child {
            std::wstring name;
            bool folder, gone;
        };
        std::vector<std::pair<std::wstring, bool>> names{{L"a.json", false}, {L"b.json", false}, {L"new.json.tmp", false}};
        sl::with_pending(names, std::vector<Child>{{L"B.json", false, true}, {L"new.json", false, false}, {L"sub", true, false}});
        expect(names == std::vector<std::pair<std::wstring, bool>>{{L"a.json", false}, {L"new.json", false}, {L"sub", true}},
               "a listing shows the writes not on disk yet, without the temporary file or a removed one");
    }

    printf(fails ? "storage logic test: %d FAILED\n" : "storage logic test: ALL PASSED\n", fails);
    return fails ? 1 : 0;
}
