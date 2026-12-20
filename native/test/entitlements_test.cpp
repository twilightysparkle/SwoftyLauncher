#include "core/assets/entitlements_logic.hpp"

#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <map>
#include <string>
#include <vector>
#include <sys/stat.h>
#include <unistd.h>

namespace ent = runtime::entitlements;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::fprintf(stderr, "%s:%d: CHECK failed: %s\n", __FILE__, __LINE__, #c);                                           \
            std::exit(1);                                                                                                        \
        }                                                                                                                        \
    } while (0)

struct Mem {
    std::map<uint64_t, uint64_t> words;
    bool u64(uint64_t a, uint64_t &out)
    {
        auto it = words.find(a);
        if (it == words.end())
            return false;
        out = it->second;
        return true;
    }
};

int main()
{
    CHECK(ent::tracked("f1_2026") && !ent::tracked("f1_2025") && !ent::tracked(nullptr) && !ent::tracked(""));

    Mem m;
    CHECK(!ent::ctx_ready(m, 0));
    CHECK(!ent::ctx_ready(m, 0x1000));
    m.words[0x1000 + 0x228] = 0x2000;
    CHECK(!ent::ctx_ready(m, 0x1000));
    m.words[0x2000 + 0x560] = 0x3000;
    m.words[0x2000 + 0x568] = 0x3000;
    CHECK(!ent::ctx_ready(m, 0x1000));
    m.words[0x2000 + 0x568] = 0x3010;
    CHECK(!ent::ctx_ready(m, 0x1000));
    m.words[0x1000 + 0x238] = 0;
    CHECK(!ent::ctx_ready(m, 0x1000));
    m.words[0x1000 + 0x238] = 0x4000;
    CHECK(ent::ctx_ready(m, 0x1000));
    m.words[0x1000 + 0x238] = 0;
    CHECK(!ent::ctx_ready(m, 0x1000));
    m.words[0x1000 + 0x238] = 0x4000;
    m.words[0x1000 + 0x228] = 0;
    CHECK(!ent::ctx_ready(m, 0x1000));

    ent::Settle owner;
    CHECK(owner.state() == ent::UNKNOWN);
    CHECK(owner.read(true) && owner.state() == ent::OWNED);
    CHECK(!owner.read(false) && !owner.read(true) && owner.state() == ent::OWNED);

    ent::Settle none;
    for (int i = 0; i < ent::NOT_OWNED_AFTER - 1; i++)
        CHECK(!none.read(false) && none.state() == ent::UNKNOWN);
    CHECK(none.read(false) && none.state() == ent::NOT_OWNED);
    CHECK(!none.read(false) && none.state() == ent::NOT_OWNED);
    CHECK(none.read(true) && none.state() == ent::OWNED);

    CHECK(uint64_t(ent::NOT_OWNED_AFTER) * ent::READ_EVERY_MS >= 60000);

    CHECK(ent::read_due(ent::UNKNOWN, false, 0, 1000));
    CHECK(!ent::read_due(ent::UNKNOWN, false, 1000, 1000 + ent::READ_EVERY_MS - 1));
    CHECK(ent::read_due(ent::UNKNOWN, false, 1000, 1000 + ent::READ_EVERY_MS));
    CHECK(!ent::read_due(ent::UNKNOWN, true, 0, 1000) && !ent::read_due(ent::NOT_OWNED, true, 0, 100000));
    CHECK(!ent::read_due(ent::OWNED, false, 0, 100000));
    CHECK(!ent::read_due(ent::NOT_OWNED, false, 1000, 1000 + ent::RECHECK_EVERY_MS - 1));
    CHECK(ent::read_due(ent::NOT_OWNED, false, 1000, 1000 + ent::RECHECK_EVERY_MS));
    CHECK(ent::read_due(ent::UNKNOWN, false, 5000, 4000));

    ent::Settle late;
    for (int i = 0; i < ent::NOT_OWNED_AFTER - 1; i++)
        late.read(false);
    CHECK(late.read(true) && late.state() == ent::OWNED);

    CHECK(!ent::frontend_settled(0, 100000));
    CHECK(!ent::frontend_settled(1000, 1000 + ent::FRONTEND_SETTLE_MS - 1));
    CHECK(ent::frontend_settled(1000, 1000 + ent::FRONTEND_SETTLE_MS));
    CHECK(!ent::frontend_settled(5000, 4000));

    CHECK(ent::json(ent::UNKNOWN).empty());
    CHECK(ent::json(ent::OWNED) == "{\"f1_2026\": true}\n");
    CHECK(ent::json(ent::NOT_OWNED) == "{\"f1_2026\": false}\n");
    CHECK(std::string(ent::word(ent::NOT_OWNED)) == "not owned");

    {
        const std::string body = ent::json(ent::OWNED);
        std::vector<std::wstring> tried;
        auto refuse_game = [&](const std::wstring &root) {
            tried.push_back(root);
            return root != L"game\\";
        };
        CHECK(ent::write_answer(body, L"game\\", L"state\\", refuse_game) == ent::Where::STATE);
        CHECK(tried.size() == 2 && tried[0] == L"game\\" && tried[1] == L"state\\");
        tried.clear();
        CHECK(ent::write_answer(body, L"game\\", L"state\\", [&](const std::wstring &r) {
                  tried.push_back(r);
                  return true;
              }) == ent::Where::GAME);
        CHECK(tried.size() == 1);
        CHECK(ent::write_answer(body, L"game\\", L"", [](const std::wstring &) { return false; }) == ent::Where::NONE);
        CHECK(ent::write_answer(body, L"", L"state\\", [](const std::wstring &) { return true; }) == ent::Where::STATE);
        CHECK(ent::write_answer("", L"game\\", L"state\\", [](const std::wstring &) { return true; }) == ent::Where::NONE);
        CHECK(std::string(ent::where_word(ent::Where::STATE)) == "the state folder");

        CHECK(!ent::prefer_second(false, 0, false, 0));
        CHECK(!ent::prefer_second(true, 5, false, 0));
        CHECK(ent::prefer_second(false, 0, true, 5));
        CHECK(ent::prefer_second(true, 5, true, 6));
        CHECK(!ent::prefer_second(true, 6, true, 5));
        CHECK(!ent::prefer_second(true, 5, true, 5));
    }

    {
        char tmpl[] = "/tmp/ent-readonly-XXXXXX";
        const char *root = mkdtemp(tmpl);
        CHECK(root);
        std::string ro = std::string(root) + "/game", rw = std::string(root) + "/state";
        CHECK(mkdir(ro.c_str(), 0755) == 0 && mkdir(rw.c_str(), 0755) == 0);
        CHECK(chmod(ro.c_str(), 0555) == 0);
        auto put = [](const std::string &dir, const std::string &body) {
            std::ofstream f(dir + "/entitlements.json", std::ios::binary);
            f << body;
            return bool(f);
        };
        auto write = [&](const std::wstring &key) { return put(key == L"game" ? ro : rw, ent::json(ent::OWNED)); };
        if (geteuid() != 0) {
            CHECK(ent::write_answer(ent::json(ent::OWNED), L"game", L"state", write) == ent::Where::STATE);
            std::ifstream got(rw + "/entitlements.json");
            std::string text((std::istreambuf_iterator<char>(got)), std::istreambuf_iterator<char>());
            CHECK(text == "{\"f1_2026\": true}\n");
            std::ifstream none(ro + "/entitlements.json");
            CHECK(!none);
        }
        chmod(ro.c_str(), 0755);
        std::remove((rw + "/entitlements.json").c_str());
        rmdir(rw.c_str());
        rmdir(ro.c_str());
        rmdir(root);
    }

    std::puts("entitlements_test: ok");
    return 0;
}
