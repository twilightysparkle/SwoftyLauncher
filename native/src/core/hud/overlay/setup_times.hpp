#pragma once

#include "core/diagnostics/steps.hpp"

#include <cstddef>
#include <cstdio>

// How long each step of the overlay renderer's setup took. The setup runs once, inside the game's first drawn Present or
// the frame generation path before it, so a slow step holds up the thread that called it. The line is written when the setup
// took kTold or longer; SWOFTY_OVERLAY_KILL=times leaves it out.
namespace hud::overlay {

class SetupTimes {
public:
    enum Step { library, vs, ps, cvs, cps, roots, pipeline, buffers, steps };

    static constexpr double kTold = 100.0;

    enum Compiler { not_used, loaded_now, already_loaded } compiler = not_used;

    // Everything since the last call, or since the start, goes to `s`.
    void done(Step s) { add(s, watch.lap_ms()); }

    void add(Step s, double took) { ms[s] += took, last = s; }

    double total() const
    {
        double sum = 0;
        for (double v : ms)
            sum += v;
        return sum;
    }

    // Writes the line without a newline and returns true, or returns false when the setup was quick. `ok` is the setup's result;
    // after a failure the line names the last step that was timed, which is the one that failed.
    bool text(char *out, size_t cap, bool ok) const
    {
        if (total() < kTold)
            return false;
        std::snprintf(out, cap,
                      "[overlay] renderer setup took %.0f ms%s%s: shader compiler dll %.1f (%s), shaders VS %.1f, PS %.1f, "
                      "CVS %.1f, CPS %.1f, root signatures %.1f, pipeline %.1f, lists and buffers %.1f",
                      total(), ok ? "" : ", failed at ", ok ? "" : name(last), ms[library], how(), ms[vs], ms[ps], ms[cvs],
                      ms[cps], ms[roots], ms[pipeline], ms[buffers]);
        return true;
    }

private:
    const char *how() const
    {
        return compiler == not_used ? "not used" : compiler == loaded_now ? "loaded now" : "already loaded";
    }

    static const char *name(Step s)
    {
        constexpr const char *names[steps] = {"shader compiler dll", "VS", "PS", "CVS", "CPS", "root signatures", "pipeline",
                                              "lists and buffers"};
        return names[s];
    }

    double ms[steps] = {};
    Step last = library;
    perf::Stopwatch watch;
};

}
