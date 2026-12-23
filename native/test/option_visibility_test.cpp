#include "core/frontend/option_visibility.hpp"

#include <cassert>
#include <cstdio>

namespace vis = frontend::option_visibility;

struct Option {
    std::vector<vis::Test> tests;
    std::vector<int> commands{0, 1};
    int current = 0;
};

int main()
{
    std::vector<Option> options(48);
    // Informational row, a main-menu-only source, two complete sections.
    std::vector<vis::Row> page{{vis::none, false}, {0, false}, {1, true}, {2, false}, {3, true}};
    options[1].tests = {{0, 1, false}};
    options[2].tests = {{0, 1, true}};
    options[3].tests = {{1, 0, false}, {0, 1, false}};
    vis::Viewport v;
    v.update(page, 4, options);
    assert((v.visible == std::vector<size_t>{0, 1, 3}));
    assert(!v.rows[2] && v.headings[2] && !v.headings[4]);
    assert(!v.move(2, 0) && !v.move(500, 1));
    assert(v.move(1, 1) && v.cursor == 3);
    options[0].current = 1;
    v.update(page, 4, options);
    assert(v.cursor == 4 && v.shown(4) && v.headings[4]);
    assert(!v.shown(0) && !v.shown(3));
    options[1].current = 1;
    v.update(page, 4, options);
    assert(v.cursor == 2 && v.top == 0 && !v.headings[4]);

    // Even when every paused row is hidden, the source retains its value.
    std::vector<vis::Row> pause{{3, true}};
    v.update(pause, 18, options);
    assert(v.cursor == vis::none && !v.shown(0) && !v.headings[0]);
    options[1].current = 0;
    v.update(pause, 18, options);
    assert(v.cursor == 0 && v.shown(0) && v.headings[0]);
    assert(options[0].current == 1);
    options[3].tests = {{48, 0, true}};
    assert(!vis::matches(options, 3));
    options[3].tests = {{0, 2, true}};
    assert(!vis::matches(options, 3));

    page.clear();
    for (size_t i = 0; i < options.size(); ++i) {
        page.push_back({i, i % 3 == 0});
        options[i].tests.clear();
        if (i % 5 == 2)
            options[i].tests = {{0, 0, false}};
    }
    for (int dir : {1, -1}) {
        v.update(page, 18, options);
        auto expected = v.visible;
        if (dir < 0)
            std::reverse(expected.begin(), expected.end());
        for (auto i : expected) {
            assert(v.cursor == i && v.shown(i));
            auto height = std::count(v.rows.begin(), v.rows.end(), true) + std::count(v.headings.begin(), v.headings.end(), true);
            assert(height <= 18);
            if (page[i].heading)
                assert(v.headings[i]);
            assert(v.move(i, dir));
            v.update(page, 18, options);
        }
    }
    std::puts("option_visibility_test: ok");
}
