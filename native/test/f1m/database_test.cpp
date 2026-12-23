// Compares SQLite images made by database_images.py (the folder is the first argument) by what their tables hold.
#include <string>

#include "check.hpp"
#include "database.hpp"

using check::expect;
using check::has;

int main(int argc, char **argv)
{
    if (argc < 2)
        return 2;
    const std::filesystem::path dir = argv[1];
    auto image = [&](const char *name) { return check::read(dir / (std::string(name) + ".db")); };
    const std::string base = image("base"), other_layout = image("layout");
    auto same = [&](const std::string &a, const std::string &b) {
        const auto one = f1m::compare_tables(a, b), two = f1m::compare_tables(b, a);
        expect(one.same == two.same, "the order of the two does not matter");
        expect(one.same == one.why.empty(), "a difference has its reason");
        return one;
    };
    expect(base.size() > 1000000, "the test's career has rows that need more than a page");
    expect(same(base, base).same, "an image is the same as itself");
    for (const char *name : {"layout", "pages", "large"}) {
        const std::string other = image(name);
        const auto d = same(base, other);
        expect(other != base && d.same, std::string(name) + ": the same rows in other pages are the same career: " + d.why);
    }
    const std::pair<const char *, const char *> changed[] = {{"row", "1 differ: table Player"},
                                                             {"long", "1 differ: table Staff"},
                                                             {"pair", "1 differ: table Pair"},
                                                             {"table", "1 differ: table Extra"},
                                                             {"column", "1 differ: table Player"}};
    for (const auto &[name, why] : changed) {
        const auto d = same(base, image(name));
        expect(!d.same && d.why == why, std::string(name) + ": one change is a difference: " + d.why);
        expect(d.read && d.tables.size() == 1 && has(d.why, "table " + d.tables[0]),
               std::string(name) + ": and its table is named");
    }
    for (const std::string &bad : {std::string(), std::string("SQLite format 3"), std::string(4096, 'x')}) {
        const auto d = same(base, bad);
        expect(!d.same && !d.read && d.tables.empty(), "what is not a database is not the same career, and names no table");
        expect(!f1m::compare_tables(bad, bad).same, "nor the same as itself");
    }
    const auto began = std::chrono::steady_clock::now();
    for (int i = 0; i < 10; i++)
        f1m::compare_tables(base, other_layout);
    const auto each =
        std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now() - began).count() / 10;
    expect(each < 100000, "two careers of " + std::to_string(base.size()) + " bytes are compared in " + std::to_string(each) +
                              " us, no frame the player would notice");
    std::string cut = base.substr(0, base.size() / 2);
    cut.resize(cut.size() / 4096 * 4096);
    expect(!same(base, cut).same, "half an image is not");
    // Every page of this image is some table's; the other layout has free ones, whose bytes are nobody's.
    bool safe = true;
    for (size_t i = 0; i < 400; i++) {
        std::string broken = base;
        const size_t page = i * 7919 % (broken.size() / 4096);
        for (size_t at = page * 4096 + (page ? 0 : 100), n = 0; n < 24; n++)
            broken[at + n] = static_cast<char>(i * 31 + n * 17);
        safe = safe && !f1m::compare_tables(base, broken).same;
    }
    expect(safe, "an image with a broken page reads as different and never past its end");
    return check::done("f1m database");
}
