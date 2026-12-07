#pragma once

#include <cstdint>
#include <string>
#include <vector>

// The Team Principal offers popup (switch.cpp), apart from the game so the host test can run it. The game's confirm
// popup has two buttons, so the offers come one at a time with the whole list in the text: the first button signs the
// offer on screen, the second goes on to the next. A forced event has no way out (the list comes round again, and the
// popup's default button is the second one, so a press of A only moves on); a voluntary one ends on its last offer's
// second button, "Stay".
namespace career::my_team::offers_logic {

constexpr size_t kMaxOffers = 8;
constexpr int kMaxFailures = 3;

struct Offer {
    uint32_t team = 0;
    uint32_t kind = 0;
    std::string name;
    std::string line;
};

struct Event {
    uint32_t token = 0;
    std::string title;
    std::string text;
    bool forced = false;
    uint32_t flags = 0;
    std::vector<Offer> offers;
    size_t index = 0;
    int failures = 0;
    std::string failure;
};

inline std::string heading(const Event &e)
{
    std::string t = e.title.empty() ? std::string("Team Principal offers") : e.title;
    if (e.offers.size() > 1)
        t += " (" + std::to_string(e.index + 1) + " of " + std::to_string(e.offers.size()) + ")";
    return t;
}

inline std::string body(const Event &e)
{
    std::string out;
    if (!e.failure.empty())
        out += e.failure + "\n\n";
    if (!e.text.empty())
        out += e.text + "\n\n";
    for (size_t i = 0; i < e.offers.size(); ++i) {
        const Offer &o = e.offers[i];
        out += i == e.index ? "> " : "   ";
        out += std::to_string(i + 1) + ". " + o.name;
        if (!o.line.empty())
            out += " - " + o.line;
        out += "\n";
    }
    return out;
}

inline std::string yes_label(const Event &) { return "Accept offer"; }

inline std::string no_label(const Event &e) { return !e.forced && e.index + 1 == e.offers.size() ? "Stay" : "Next offer"; }

enum class Step { accept, show, dismissed };

inline Step answer(Event &e, bool yes)
{
    if (yes)
        return Step::accept;
    if (e.index + 1 < e.offers.size()) {
        ++e.index;
        return Step::show;
    }
    if (e.forced) {
        e.index = 0;
        return Step::show;
    }
    return Step::dismissed;
}

enum class Failed { retry, give_up };

inline Failed move_failed(Event &e, const std::string &why)
{
    e.failure = "The move did not go through: " + why;
    if (++e.failures >= kMaxFailures)
        return Failed::give_up;
    return Failed::retry;
}

inline bool valid(const Event &e)
{
    if (e.offers.empty() || e.offers.size() > kMaxOffers)
        return false;
    for (const Offer &o : e.offers)
        if (o.team >= 0x3fff || o.kind > 1)
            return false;
    return true;
}

}
