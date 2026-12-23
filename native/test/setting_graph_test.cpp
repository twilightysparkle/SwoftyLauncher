#include "core/frontend/setting_graph_paint.hpp"
#include <swofty/setting_graphs.hpp>

#include <cassert>
#include <limits>

namespace graphs = frontend::graphs;
namespace dl = hud::drawlist;

int main()
{
    assert(graphs::percent_tenths(.3125f) == 313);
    assert(graphs::percent_tenths(.3124f) == 312);
    assert(graphs::percent_tenths(1.f) == 1000);
    using swofty::setting_graphs::detail::usable;
    SwoftySettingGraphs table{sizeof(SwoftySettingGraphs), SWOFTY_SETTING_GRAPHS_VERSION, nullptr, nullptr};
    assert(!usable(nullptr) && !usable(&table));
    table.request = [](SwoftySettingGraphRequest *) { return 0; };
    assert(!usable(&table));
    table.publish = [](uint64_t, uint32_t, const float *, uint32_t) { return 0; };
    assert(usable(&table));
    --table.size;
    assert(!usable(&table));
    ++table.size;
    ++table.version;
    assert(!usable(&table));
    assert(!swofty::setting_graphs::available() && !swofty::setting_graphs::request());
    graphs::Store store;
    int page = 1, other = 2;
    graphs::Spec spec{"throttle", "Throttle", true, 0x54f0aaff};
    SwoftySettingGraphRequest r{};
    r.size = sizeof(r);
    assert(!store.request("a.grid", &r, 0));
    store.select(&page, "a.grid", spec, 10);
    assert(store.showing() && !store.snapshot(0));
    assert(!store.request("b.grid", &r, 0));
    assert(!store.request("a.grid", nullptr, 0));
    auto bad = r;
    --bad.size;
    assert(!store.request("a.grid", &bad, 0));
    assert(store.request("a.grid", &r, 0));
    assert(r.milliseconds && std::string(r.id) == "throttle");

    std::array<float, 66> y{};
    y[1] = 1;
    assert(!store.publish("b.grid", r.ticket, 500, y.data(), 2, 0));
    assert(!store.publish("a.grid", r.ticket, 500, nullptr, 2, 0));
    for (auto count : {0, 1, 66})
        assert(!store.publish("a.grid", r.ticket, 500, y.data(), count, 0));
    for (float value : {-1.f, 1.01f, std::numeric_limits<float>::infinity(), std::numeric_limits<float>::quiet_NaN()}) {
        y[2] = value;
        assert(!store.publish("a.grid", r.ticket, 500, y.data(), 3, 0));
    }
    assert(!store.publish("a.grid", r.ticket, 60001, y.data(), 2, 0));
    assert(store.publish("a.grid", r.ticket, 60000, y.data(), 2, 0));
    y[1] = 0;
    auto s = store.snapshot(0);
    assert(s && s->at(0.f) == 0.f && s->at(.5f) == .5f && s->at(1.f) == 1.f);
    assert(!store.request("a.grid", &r, 99));
    assert(!store.publish("a.grid", r.ticket, 1000, y.data(), 2, 100));
    assert(store.request("a.grid", &r, 100));
    store.select(&page, "a.grid", spec, 11);
    assert(!store.publish("a.grid", r.ticket, 1000, y.data(), 2, 100));
    assert(store.request("a.grid", &r, 100));
    for (unsigned i = 0; i <= 64; ++i)
        y[i] = i * i / 4096.f;
    assert(store.publish("a.grid", r.ticket, 250, y.data(), 65, 100));
    s = store.snapshot(1099);
    assert(s && s->at(.5f) == .25f && s->span == 250);
    assert(!store.snapshot(1100));
    store.select(&other, "b.grid", {"brake", "Brake", false}, 12);
    store.close(&page);
    assert(!store.snapshot(1101) && store.request("b.grid", &r, 1101) && !r.milliseconds);
    assert(!store.publish("b.grid", r.ticket, 250, y.data(), 65, 1101));
    assert(store.publish("b.grid", r.ticket, 100, y.data(), 65, 1101));
    store.close(&other);
    assert(!store.showing() && !store.snapshot(1102));

    dl::Frame frame;
    for (auto [w, h] : {std::pair{1280, 720}, {1920, 1080}, {3440, 1440}, {1024, 768}}) {
        dl::begin(frame, float(w), float(h));
        auto b = graphs::panel(frame);
        assert(b.x > w / 2 && b.x + b.width * b.scale <= w && b.y + b.height * b.scale <= h);
        graphs::draw(frame, *s);
        assert(!frame.verts.empty() && frame.dropped == 0 && frame.clips.empty() && frame.xforms.empty());
        assert(frame.verts.size() < 4096);
        for (auto &v : frame.verts)
            assert(std::isfinite(v.x) && std::isfinite(v.y) && v.x >= w / 2 && v.x < w && v.y >= h / 2 && v.y < h);
    }
    dl::begin(frame, 1920, 1080);
    s->span = 0;
    graphs::draw(frame, *s);
    assert(!frame.verts.empty() && !frame.dropped);
    std::puts("setting graphs: all checks passed");
}
