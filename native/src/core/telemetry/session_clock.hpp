#pragma once

namespace runtime::telemetry {

// The feed's session_time, added up from frame times. The feed holds it as a float, and after a few hours the step
// between two floats is a good part of a frame. So the sum is kept here, and the feed gets it rounded once.
class SessionClock {
public:
    void reset() { seconds_ = 0; }
    float add(double dt)
    {
        seconds_ += dt;
        return float(seconds_);
    }

private:
    double seconds_ = 0;
};

} // namespace runtime::telemetry
