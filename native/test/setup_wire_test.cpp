// Host unit test for the car setup messages of a network session (setup_wire.hpp, setup_layout.hpp). The messages are made
// up here, in the form the game writes them.

#include "core/apply/content/setup_layout.hpp"
#include "core/apply/content/setup_wire.hpp"

#include <algorithm>
#include <cstdio>
#include <string>
#include <tuple>
#include <vector>

namespace c = swofty_core::apply::content;

static int fails = 0;
static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    fails += !ok;
}

namespace {

c::SetupSteps stock_steps()
{
    return {50, 50, 18, 18, 18, 10,  10, 10, 10, 20, 15, 40, 40, 20, 20, 20, 20, 20, 20, 8, 8,
            70, 70, 60, 60, 10, 105, 10, 3,  70, 70, 60, 60, 70, 70, 60, 60, 2,  2,  5,  5, 10};
}

c::Layout old_cars()
{
    auto row = [](int slider, int steps) {
        c::LayoutRow r;
        r.slider = slider;
        r.name = "row";
        r.steps = steps;
        return r;
    };
    c::Layout l;
    l.id = "old_cars";
    l.sections = {{0, "Fuel", {row(37, 20), row(38, 20), row(39, 20), row(40, 20)}},
                  {5, "Brakes", {row(17, 4), row(6, 4), row(27, 4), row(41, 4)}}};
    return l;
}

struct Message {
    std::vector<uint8_t> data;
    uint32_t total = 0;
    void put(uint32_t v, uint32_t n)
    {
        for (uint32_t i = 0; i < n; i++, total++) {
            if (total / 8 >= data.size())
                data.push_back(0);
            data[total / 8] = uint8_t(data[total / 8] | (((v >> i) & 1) << (total % 8)));
        }
    }
    void car(const c::SetupSteps &steps, int seed)
    {
        put(3, 3);
        put(0, 1);
        for (int i = 0; i < c::SETUP_SLIDER_COUNT; i++) {
            int s = steps[size_t(i)];
            put(uint32_t((seed * 7 + i * 5) % (s + 1)), c::wire_width(s));
            put(0, 1);
        }
    }
    c::WireBits at(uint32_t pos) const { return {data, total, pos}; }
};

Message session(const c::SetupSteps &steps, int cars, uint32_t kind = 0)
{
    Message m;
    m.put(0, 1);
    m.put(0, 8);
    m.put(uint32_t(cars), 8);
    for (int i = 0; i < cars; i++) {
        m.put(uint32_t(300 + i), 14);
        m.put(i % 5 == 4 ? 2 : kind, 2);
        m.car(steps, i);
    }
    return m;
}

Message one_car(const c::SetupSteps &steps)
{
    Message m;
    m.put(0, 1);
    m.put(0x1234567, 32);
    m.put(1, 14);
    m.put(2, 2);
    m.car(steps, 3);
    return m;
}

std::vector<c::WireTable> tables(const c::SetupSteps &own, const c::SetupSteps &stock, const c::Layout &l)
{
    std::vector<c::WireTable> t;
    c::add_wire_table(t, {"own", own});
    c::add_wire_table(t, {"stock", stock});
    c::add_wire_table(t, {l.id, c::steps_with(l, stock)});
    return t;
}

}

int main()
{
    const auto stock = stock_steps();
    const auto layout = old_cars();
    const auto with = c::steps_with(layout, stock);

    expect(c::wire_width(0) == 1 && c::wire_width(2) == 2 && c::wire_width(3) == 3 && c::wire_width(20) == 5 &&
               c::wire_width(105) == 7,
           "a step takes the bits of its steps cell + 1");
    expect(c::wire_car_bits(stock) + 16 == 275 && c::wire_car_bits(with) + 16 == 280,
           "a car is 275 bits with the game's steps and 280 with the layout's");

    auto host = session(with, 24);
    expect(host.total == 17 + 24 * 280, "the made-up session message has 24 cars of 280 bits");
    auto t = tables(stock, stock, layout);
    expect(t.size() == 2, "equal steps are one table");
    expect(!c::wire_kinds_ok(host.at(1 + 16), 17, 24, c::wire_car_bits(stock)),
           "read with the game's own steps, the message gives a driver kind it does not have");
    auto pick = c::choose_bulk(host.at(1), t);
    expect(pick.read == c::WireRead::other && t[pick.table].name == "old_cars",
           "without the layout here, a message written with it is read with it");
    pick = c::choose_bulk(session(with, 24).at(1), tables(with, stock, layout));
    expect(pick.read == c::WireRead::own && pick.table == 0, "with the same layout on, it is this game's own steps");
    auto t2 = tables(with, stock, layout);
    auto old_guest = session(stock, 24);
    pick = c::choose_bulk(old_guest.at(1), t2);
    expect(pick.read == c::WireRead::other && t2[pick.table].name == "stock",
           "with the layout on here, a message written without it is read without it");
    expect(c::choose_bulk(session(stock, 1).at(1), t2).read == c::WireRead::other, "a message of one car is told apart too");
    expect(c::choose_bulk(session(stock, 0).at(1), t).read == c::WireRead::own, "a message of no car is the game's");

    for (auto [own, sent, name] : {std::tuple{&stock, &with, "old_cars"}, std::tuple{&with, &stock, "stock"}}) {
        auto ts = tables(*own, stock, layout);
        auto m = one_car(*sent);
        auto p = c::choose_car(m.at(49), ts);
        expect(p.read == c::WireRead::other && ts[p.table].name == name, "one car's message is read with its sender's steps");
        auto mine = one_car(*own);
        expect(c::choose_car(mine.at(49), ts).read == c::WireRead::own, "and with this game's when they are the same");
    }

    auto strange = stock;
    strange[0] = 600;
    strange[1] = 600;
    auto unknown = session(strange, 24);
    expect(c::choose_bulk(unknown.at(1), t).read == c::WireRead::drop,
           "a message in unknown steps with a false driver is dropped");
    expect(c::choose_bulk(session(with, 24, 3).at(1), t).read == c::WireRead::drop, "a driver of kind 3 is never read");
    auto cut = one_car(with);
    cut.total = 200;
    expect(c::choose_car(cut.at(49), t).read == c::WireRead::drop, "one car's message that ends early is dropped");
    auto short_header = session(stock, 1);
    short_header.total = 10;
    expect(c::choose_bulk(short_header.at(1), t).read == c::WireRead::own, "a message without its header is left to the game");
    auto version = session(with, 24);
    version.data[0] = uint8_t(version.data[0] | 2);
    expect(c::choose_bulk(version.at(1), t).read == c::WireRead::own, "a message of another version is left to the game");
    auto lying = host.at(1);
    lying.data = lying.data.first(40);
    expect(c::choose_bulk(lying, t).read == c::WireRead::drop, "a length beyond the data is never read");
    expect(c::choose_bulk(host.at(1), {}).read == c::WireRead::drop, "no table reads nothing");

    const std::vector<c::WireTable> both{{"old_cars", with}, {"other", strange}}, turned{{"other", strange}, {"old_cars", with}};
    const uint32_t print = c::wire_tables_print(stock, both);
    expect(print && print == c::wire_tables_print(stock, turned),
           "the layouts a game knows make one number, whatever their order");
    expect(print != c::wire_tables_print(stock, {{"old_cars", with}}), "a layout the other game lacks makes another number");
    expect(print != c::wire_tables_print(stock, {{"old_cars", strange}, {"other", strange}}), "so do other steps of a layout");
    expect(print != c::wire_tables_print(stock, {{"new_cars", with}, {"other", strange}}),
           "and another layout with the same steps");
    expect(c::wire_tables_print(stock, {}) && c::wire_tables_print(stock, {}) != c::wire_tables_print(with, {}),
           "a game without a layout has a number of its own steps");

    c::SetupSteps cells = stock;
    auto rd = [&](int s, float &mn, float &mx, int &st) {
        mn = 0;
        mx = 1;
        st = cells[size_t(s)];
        return true;
    };
    auto wr = [&](int s, float, float, int st) { cells[size_t(s)] = st; };
    c::ScopeSwitch sw;
    sw.enter(layout, rd, wr);
    expect(cells == with, "the layout is on");
    expect(sw.message_steps(cells, false, false) == stock,
           "before the setup screen opened the message goes out without the layout");
    expect(sw.message_steps(cells, true, false) == with, "and with it afterwards");
    expect(sw.message_steps(cells, false, true) == with, "and before it when every game in the room reads those steps");
    expect(sw.message_steps(cells, true, true) == with, "and with it when both are so");
    sw.leave(wr);
    expect(cells == stock && sw.message_steps(cells, false, false) == stock && sw.message_steps(cells, true, false) == stock &&
               sw.message_steps(cells, false, true) == stock,
           "with no layout on the message has the game's steps");
    expect(c::layout_may_be_on(true, false, true), "a layout is on once the setup screen opened, whatever the switches");
    expect(c::layout_may_be_on(false, true, false), "it is on before that when the messages are apart from it");
    expect(!c::layout_may_be_on(false, false, false), "but not when they are not");
    expect(!c::layout_may_be_on(false, true, true), "nor when it is switched off");

    std::printf(fails ? "%d FAILED\n" : "all ok\n", fails);
    return fails ? 1 : 0;
}
