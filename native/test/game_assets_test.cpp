#include "core/assets/game_files.hpp"

#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>

namespace gf = swofty_core::assets::game_files;
namespace erp = swofty_core::apply::content::erpfile;
namespace fs = std::filesystem;

static int failures = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failures++;
}

template <class T> static void put(std::string &s, T v) { s.append(reinterpret_cast<const char *>(&v), sizeof v); }

struct Res {
    std::string name;
    std::vector<std::string> frags;
};

static std::string make_erp(const std::vector<Res> &list)
{
    std::string index, data;
    put(index, uint32_t(list.size()));
    put(index, uint32_t(list.size()));
    for (auto &r : list) {
        std::string entry(4, '\0');
        put(entry, uint16_t(r.name.size() + 1));
        entry += r.name;
        entry += '\0';
        entry.append(20, '\0');
        entry += char(r.frags.size());
        for (auto &f : r.frags) {
            entry += "temp";
            put(entry, uint64_t(data.size()));
            put(entry, uint64_t(f.size()));
            put(entry, uint32_t(16));
            entry += '\x10';
            put(entry, uint64_t(f.size()));
            data += f;
        }
        entry.append(16, '\0');
        uint32_t length = uint32_t(entry.size() - 4);
        std::memcpy(entry.data(), &length, 4);
        index += entry;
    }
    std::string bytes = "ERPK";
    put(bytes, uint32_t(3));
    bytes.append(8, '\0');
    put(bytes, uint64_t(48));
    put(bytes, uint64_t(index.size()));
    put(bytes, uint64_t(48 + index.size()));
    bytes.append(8, '\0');
    return bytes + index + data;
}

static gf::Env disk_env(const fs::path &root)
{
    gf::Env env;
    env.list = [root](const std::string &folder) {
        std::vector<std::string> out;
        std::error_code ec;
        for (fs::recursive_directory_iterator it(root / folder, ec), end; !ec && it != end; it.increment(ec))
            if (it->is_regular_file(ec) && gf::archive_name(it->path().filename().generic_string()))
                out.push_back(it->path().lexically_relative(root).generic_string());
        std::sort(out.begin(), out.end());
        return out;
    };
    env.open = [root](const std::string &rel) -> std::shared_ptr<erp::Source> {
        std::shared_ptr<std::FILE> f(std::fopen((root / rel).string().c_str(), "rb"), [](std::FILE *p) {
            if (p)
                std::fclose(p);
        });
        if (!f)
            return nullptr;
        auto src = std::make_shared<erp::Source>();
        std::error_code ec;
        src->size = fs::file_size(root / rel, ec);
        src->read = [f](uint64_t off, size_t n, char *out) {
            return std::fseek(f.get(), long(off), SEEK_SET) == 0 && std::fread(out, 1, n, f.get()) == n;
        };
        return src;
    };
    return env;
}

static void write(const fs::path &p, const std::string &bytes)
{
    fs::create_directories(p.parent_path());
    std::ofstream(p, std::ios::binary) << bytes;
}

static void apple_double(const fs::path &dir)
{
    expect(gf::archive_name("2025_asset_groups/p/a.erp") && gf::archive_name("2025_asset_groups/p/A.ERP"),
           "an .erp in either case is an archive");
    expect(!gf::archive_name("2025_asset_groups/p/._a.erp") && !gf::archive_name("._a.erp") && !gf::archive_name("a.bdl"),
           "an AppleDouble file is not an archive");
    expect(gf::auto_group("2025_asset_groups/p/a.erp") == "asset_groups/p/a.assetgroup", "a loose archive gets its group");
    expect(gf::auto_group("2025_asset_groups/p/._a.erp").empty(), "an auto rule makes no group of an AppleDouble file");
    fs::remove_all(dir);
    write(dir / "2025_asset_groups/p/a.erp", make_erp({{"eaid://p/a.bin", {"a"}}}));
    write(dir / "2025_asset_groups/p/._a.erp", std::string("\0\x05\x16\x07", 4));
    expect(disk_env(dir).list("2025_asset_groups/p/") == std::vector<std::string>{"2025_asset_groups/p/a.erp"},
           "the file beside a good archive is not listed");
    expect(fs::exists(dir / "2025_asset_groups/p/._a.erp"), "the AppleDouble file is left where it is");
    fs::remove_all(dir);
}

static void synthetic(const fs::path &dir)
{
    fs::remove_all(dir);
    std::string head(32, '\0');
    uint32_t fields[] = {52, 8, 4, 0, 1, 2};
    std::memcpy(&head[8], &fields[0], 12);
    std::memcpy(&head[24], &fields[4], 8);
    std::string red = std::string("\x00\xf8\x00\xf8", 4) + std::string(4, '\0');
    std::string blue = std::string("\x1f\x00\x1f\x00", 4) + std::string(4, '\0');
    std::string pixels = red + blue + blue + red;
    write(dir / "2025_asset_groups/test_package/a.erp",
          make_erp({{"eaid://test_package/tex.image", {head, pixels}}, {"eaid://test_package/two.bin", {"abc", "defg"}}}));
    write(dir / "2025_asset_groups/test_package/sub/b.erp", make_erp({{"eaid://test_package/only_b.bin", {"bee"}}}));
    write(dir / "swofty/over.erp", make_erp({{"eaid://test_package/two.bin", {"over"}}}));

    gf::Env env = disk_env(dir);
    env.overlays = [](const std::string &rel) {
        return rel == "2025_asset_groups/test_package/a.erp" ? std::vector<std::string>{"swofty/over.erp"}
                                                             : std::vector<std::string>{};
    };
    gf::Files files(env);
    std::string out, why;
    expect(files.read("eaid://test_package/only_b.bin", ~0u, out, why) && out == "bee",
           "a resource in a subfolder's archive reads");
    expect(files.read("eaid://test_package/two.bin", ~0u, out, why) && out == "over",
           "an overlay archive wins over the game archive");
    expect(!files.read("eaid://test_package/missing.bin", ~0u, out, why) && why.find("is in no archive") != std::string::npos,
           "a URI no archive carries is refused with a reason");
    expect(!files.read("eaid://test_package/only_b.bin", 3, out, why), "a fragment past the last is refused");
    expect(!files.read("file://x", ~0u, out, why) && !files.read("eaid://", ~0u, out, why),
           "a URI that is not eaid:// is refused");
    gf::Texture t;
    std::vector<uint8_t> rgba;
    expect(files.rgba("eaid://test_package/tex.image", 1, 0, t, rgba, why) && t.format == 52 && t.width == 8 && t.height == 4 &&
               t.layers == 2 && rgba.size() == 8 * 4 * 4,
           "a BC1 array layer decodes to RGBA8");
    expect(rgba.size() == 128 && rgba[0] < 8 && rgba[2] > 240 && rgba[3] == 255 && rgba[4 * 4] > 240 && rgba[4 * 4 + 2] < 8,
           "layer 1 is blue then red");
    expect(!files.rgba("eaid://test_package/tex.image", 2, 0, t, rgba, why), "a layer past the last is refused");
    expect(files.archives_opened() == 3, "each archive's index opens once");
    fs::remove_all(dir);
}

// The core's read of the team picker's routes at start: from the one archive that carries them, and never another answer
// than the package's index gives.
static void known_archive(const fs::path &dir)
{
    const std::string folder = "2025_asset_groups/ui_package/", home = folder + "persistent.erp", other = folder + "a.erp",
                      uri = "eaid://ui_package/routes/r.uir";
    std::map<std::string, std::vector<std::string>> overlays;
    auto game = [&](const std::string &in_home, const std::string &in_other) {
        fs::remove_all(dir);
        overlays.clear();
        write(dir / home,
              make_erp({{"eaid://ui_package/x.bin", {"x"}}, {in_home.empty() ? "eaid://ui_package/y" : uri, {in_home, "!"}}}));
        write(dir / other, make_erp({{in_other.empty() ? "eaid://ui_package/z" : uri, {in_other, "!"}}}));
        for (int i = 0; i < 20; i++)
            write(dir / (folder + "screens/s" + std::to_string(i) + ".erp"), make_erp({{"eaid://ui_package/s", {"s"}}}));
    };
    auto overlay = [&](const std::string &name, const std::string &archive, const std::string &bytes) {
        write(dir / name, make_erp({{bytes.empty() ? "eaid://ui_package/o" : uri, {bytes, "!"}}}));
        overlays[archive].push_back(name);
    };
    auto env = [&] {
        gf::Env e = disk_env(dir);
        e.overlays = [&](const std::string &rel) { return overlays.contains(rel) ? overlays[rel] : std::vector<std::string>{}; };
        e.overlaid = [&](const std::string &in) {
            std::vector<std::string> out;
            for (auto &[archive, files] : overlays)
                if (archive.starts_with(in))
                    out.push_back(archive);
            return out;
        };
        return e;
    };
    // Reads directly as told, and either way ends with what the index alone gives.
    auto check = [&](bool direct, size_t opened, const std::string &want, const char *what) {
        gf::Files files(env()), index(env());
        std::string out, today, why;
        bool got = files.read_from(home, uri, out, why);
        bool same = got == direct && files.archives_opened() == opened;
        if (!got)
            got = files.read(uri, ~0u, out, why);
        bool stock = index.read(uri, ~0u, today, why);
        expect(same && got == stock && got == !want.empty() && (!got || (out == want && today == want)), what);
    };

    game("home", "");
    check(true, 1, "home!", "found directly: one archive opens, not the package's 22");
    game("home", "");
    overlay("swofty/one.erp", home, "one");
    overlay("swofty/two.erp", home, "two");
    overlay("swofty/none.erp", home, "");
    check(true, 4, "two!", "found through an overlay: the last one that carries it wins");
    game("", "");
    overlay("swofty/one.erp", home, "one");
    check(true, 2, "one!", "found through an overlay that adds it to the archive");
    game("home", "");
    overlay("swofty/one.erp", home, "one");
    overlays[other].push_back("swofty/one.erp");
    check(true, 2, "one!", "one overlay on two archives is no second copy");
    game("home", "");
    overlay("swofty/one.erp", home, "one");
    overlay("swofty/zed.erp", folder + "screens/s1.erp", "zed");
    check(false, 3, "zed!", "an overlay of another archive that carries it too goes through the index");
    game("home", "");
    overlay("swofty/bad.erp", home, "bad");
    write(dir / "swofty/bad.erp", "no archive");
    check(true, 2, "home!", "an overlay that does not read is passed over");
    game("", "other");
    check(false, 1, "other!", "missing there, present in another archive: the index finds it");
    game("", "");
    check(false, 1, "", "in no archive: the index says so too");
    game("home", "other");
    write(dir / home, "no archive");
    check(false, 1, "other!", "an unreadable archive goes through the index");
    game("home", "");
    write(dir / home, "no archive");
    check(false, 1, "", "an unreadable archive with the only copy does not read either way");
    game("home", "");
    fs::remove(dir / home);
    check(false, 1, "", "an archive that is not there goes through the index");
    game("home", "");
    std::string cut = make_erp({{uri, {std::string(400, 'c'), "!"}}});
    write(dir / home, cut.substr(0, cut.size() - 200));
    check(false, 1, "", "an archive cut off in its data goes through the index");
    fs::remove_all(dir);
}

// A font read before its package is indexed opens the fonts_*.erp archives alone, and gives what the index gives.
static void fonts(const fs::path &dir)
{
    const std::string folder = "2025_asset_groups/ui_package/", uri = "eaid://ui_package/art/fonts/f.font";
    std::map<std::string, std::vector<std::string>> overlays;
    auto game = [&] {
        fs::remove_all(dir);
        overlays.clear();
        for (int i = 0; i < 40; i++)
            write(dir / (folder + "screens/s" + std::to_string(i) + ".erp"), make_erp({{"eaid://ui_package/s", {"s"}}}));
        write(dir / (folder + "fonts_a.erp"), make_erp({{"eaid://ui_package/art/fonts/a.font", {"a"}}}));
        write(dir / (folder + "fonts_b.erp"), make_erp({{uri, {"first"}}}));
        write(dir / (folder + "fonts_c.erp"), make_erp({{uri, {"second"}}}));
        write(dir / (folder + "fonts_d.erp"), "no archive");
    };
    auto overlay = [&](const std::string &name, const std::string &archive, const std::string &bytes) {
        write(dir / name, make_erp({{uri, {bytes}}}));
        overlays[archive].push_back(name);
    };
    auto env = [&] {
        gf::Env e = disk_env(dir);
        e.overlays = [&](const std::string &rel) {
            auto it = overlays.find(rel);
            return it == overlays.end() ? std::vector<std::string>{} : it->second;
        };
        e.overlaid = [&](const std::string &in) {
            std::vector<std::string> out;
            for (auto &[archive, files] : overlays)
                if (archive.starts_with(in))
                    out.push_back(archive);
            return out;
        };
        return e;
    };
    auto check = [&](size_t opened, const std::string &want, const char *what) {
        gf::Files files(env()), index(env());
        std::string out, today, why;
        bool got = files.read(uri, ~0u, out, why);
        size_t opens = files.archives_opened();
        bool indexed = index.read("eaid://ui_package/s", ~0u, today, why) && index.read(uri, ~0u, today, why);
        if (opened && opens != opened)
            std::printf("     %zu archive(s) opened, not %zu\n", opens, opened);
        expect((!opened || opens == opened) && got == indexed && got == !want.empty() && (!got || (out == want && today == want)),
               what);
    };
    game();
    check(4, "first", "a font opens the four font archives, not the package's 44");
    overlay("swofty/one.erp", folder + "fonts_a.erp", "one");
    overlay("swofty/two.erp", folder + "fonts_c.erp", "two");
    check(6, "two", "a font from an overlay: the last one that carries it wins");
    overlay("swofty/zed.erp", folder + "screens/s1.erp", "zed");
    check(0, "zed", "a font in an overlay of another archive goes through the index");
    game();
    fs::remove(dir / (folder + "fonts_b.erp"));
    fs::remove(dir / (folder + "fonts_c.erp"));
    check(0, "", "a font in no archive: the index says so");
    write(dir / (folder + "z.erp"), make_erp({{uri, {"else"}}}));
    check(0, "else", "a font outside the font archives: the index finds it");
    fs::remove_all(dir);
}

// The archives open on several threads; which one wins must not depend on which is done first.
static void order(const fs::path &dir)
{
    fs::remove_all(dir);
    const std::string folder = "2025_asset_groups/ui_package/", uri = "eaid://ui_package/same.bin";
    for (int i = 100; i < 300; i++)
        write(dir / (folder + "s" + std::to_string(i) + ".erp"), make_erp({{uri, {"from " + std::to_string(i)}}}));
    write(dir / "swofty/a.erp", make_erp({{"eaid://ui_package/over.bin", {"a"}}}));
    write(dir / "swofty/b.erp", make_erp({{"eaid://ui_package/over.bin", {"b"}}}));
    bool same = true;
    for (int i = 0; i < 25; i++) {
        gf::Env e = disk_env(dir);
        e.overlays = [&](const std::string &rel) {
            return rel == folder + "s120.erp"   ? std::vector<std::string>{"swofty/a.erp"}
                   : rel == folder + "s280.erp" ? std::vector<std::string>{"swofty/b.erp"}
                                                : std::vector<std::string>{};
        };
        gf::Files files(e);
        std::string out, over, why;
        same = same && files.read(uri, ~0u, out, why) && out == "from 100" &&
               files.read("eaid://ui_package/over.bin", ~0u, over, why) && over == "b" && files.archives_opened() == 202;
    }
    expect(same, "the first game archive and the last overlay win on every run");
    fs::remove_all(dir);
}

static void real(const fs::path &game)
{
    if (!fs::exists(game / "2025_asset_groups/ui_package/databases.erp")) {
        std::printf("skip real game files: %s has no ui_package\n", game.string().c_str());
        return;
    }
    gf::Env env = disk_env(game);
    env.indexed = [](const std::string &folder, size_t archives, size_t uris) {
        std::printf("     %s: %zu archive(s), %zu resource(s) indexed\n", folder.c_str(), archives, uris);
    };
    gf::Files files(env);
    auto started = std::chrono::steady_clock::now();
    std::string font, why;
    bool ok = files.read("eaid://ui_package/art/fonts/formula1-tv-600_bold_web.font", ~0u, font, why);
    double ms = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - started).count();
    std::printf("     ui_package: %zu archive index(es) opened, first read %.0f ms\n", files.archives_opened(), ms);
    expect(ok && font.size() > 10000, ("the F1 TV font reads from the game files: " + why).c_str());
    expect(font.find(std::string("\x00\x01\x00\x00", 4)) != std::string::npos, "it carries a TrueType font");
    expect(files.archives_opened() < 40, "the font opens the font archives alone");
    gf::Catalogue c;
    ok = files.catalogue("overrides.team_logos.driver_career_2024_team_select", c, why);
    expect(ok && c.names.size() >= 60 && c.texture.starts_with("eaid://ui_package/art/texture_arrays/"),
           ("the team logo catalogue lists its names and texture array: " + why).c_str());
    auto it = std::find(c.names.begin(), c.names.end(), "redbull");
    expect(it != c.names.end(), "the catalogue has redbull");
    gf::Texture t;
    std::vector<uint8_t> rgba;
    ok = it != c.names.end() && files.rgba(c.texture, uint32_t(it - c.names.begin()), 0, t, rgba, why);
    size_t opaque = 0;
    for (size_t i = 3; i < rgba.size(); i += 4)
        opaque += rgba[i] > 8;
    std::printf("     %s: format %u, %ux%u, %u level(s), %u layer(s); redbull %zu opaque pixel(s)\n", c.texture.c_str(), t.format,
                t.width, t.height, t.levels, t.layers, opaque);
    expect(ok && t.layers >= c.names.size() && opaque > 1000, ("the redbull layer decodes with an opaque logo: " + why).c_str());
    expect(!files.catalogue("overrides.no_such.list", c, why), "a catalogue the database lacks is refused");
}

int main()
{
    apple_double(fs::temp_directory_path() / ("game_assets_double." + std::to_string(std::rand())));
    synthetic(fs::temp_directory_path() / ("game_assets_test." + std::to_string(std::rand())));
    known_archive(fs::temp_directory_path() / ("game_assets_known." + std::to_string(std::rand())));
    fonts(fs::temp_directory_path() / ("game_assets_fonts." + std::to_string(std::rand())));
    order(fs::temp_directory_path() / ("game_assets_order." + std::to_string(std::rand())));
    const char *dir = std::getenv("F1_25_DIR");
    if (dir && *dir)
        real(dir);
    else
        std::printf("skip real game files: F1_25_DIR is not set\n");
    std::printf("%s\n", failures ? "game_assets_test: FAILED" : "game_assets_test: all passed");
    return failures ? 1 : 0;
}
