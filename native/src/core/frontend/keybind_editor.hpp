#pragma once

#include "core/frontend/keybind_capture.hpp"

#include <algorithm>

namespace frontend::keybind {

// The manifest index survives scrolling, section changes and a shorter pause list.
struct Editor {
    static constexpr size_t none = size_t(-1);
    size_t index = none, pending = none;
    uint64_t token = 0, expires = 0, guard = 0;
    bool warning = false;
    std::string message;

    Editor() = default;
    Editor(const Editor &) = delete;
    Editor &operator=(const Editor &) = delete;
    ~Editor() { clear(); }

    void clear()
    {
        if (token)
            capture().cancel(token);
        index = pending = none;
        token = expires = guard = 0;
        warning = false;
        message.clear();
    }

    template <class Options> static std::string conflict(const Options &options, size_t i, size_t state)
    {
        if (state >= options[i].values.size() || options[i].values[state] == "none")
            return {};
        for (size_t j = 0; j < options.size(); ++j) {
            const auto &o = options[j];
            if (i != j && o.type == "keybind" && size_t(o.current) < o.values.size() &&
                o.values[size_t(o.current)] == options[i].values[state])
                return o.label.empty() ? o.id : o.label;
        }
        return {};
    }

    template <class Options> void select(const Options &options, size_t i, int direction, uint64_t now)
    {
        if (index != i)
            clear();
        index = i;
        expires = now + 10000;
        if (!direction) {
            token = capture().begin(now);
            message = "Press a button...";
            return;
        }
        const auto &o = options[i];
        auto count = o.values.size();
        if (!count)
            return clear();
        if (pending == none)
            pending = size_t(o.current);
        pending = (pending + (direction > 0 ? 1 : count - 1)) % count;
        warning = false;
        message = "< " + o.texts[pending] + " >";
    }

    template <class Options, class Commit> void accept(const Options &options, uint64_t now, Commit commit)
    {
        const auto &o = options[index];
        if (pending >= o.commands.size())
            return clear();
        auto other = conflict(options, index, pending);
        if (!other.empty() && !warning) {
            warning = true;
            size_t end = 0;
            for (size_t chars = 0; end < other.size(); ++end) {
                if ((static_cast<unsigned char>(other[end]) & 0xc0) != 0x80 && ++chars > 16)
                    break;
            }
            if (end < other.size())
                other = other.substr(0, end) + "...";
            message = "Also " + other + " - confirm?";
            expires = now + 10000;
            return;
        }
        auto command = o.commands[pending];
        clear();
        commit(command);
    }

    template <class Options, class Commit> bool poll(const Options &options, uint64_t now, Commit commit)
    {
        if (index == none)
            return false;
        if (now >= expires) {
            clear();
            return true;
        }
        if (!token)
            return false;
        auto input = capture().poll(token, now);
        if (input.empty())
            return false;
        token = 0;
        if (input == "cancel") {
            clear();
        } else {
            auto &values = options[index].values;
            auto pos = std::find(values.begin(), values.end(), input);
            if (pos == values.end()) {
                message = "Unsupported input";
                expires = now + 1500;
            } else {
                pending = size_t(pos - values.begin());
                accept(options, now, commit);
            }
        }
        guard = now + 250;
        return true;
    }
};

}
