#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string>
#include <string_view>
#include <utility>

// The socket trace's lines on their way to the file (net_trace.cpp): the game's network threads put them here and one
// writer thread takes them, so a drive that hangs holds up that thread only. Room is reserved once; a line that does
// not fit is dropped and counted, and the count follows the lines that were kept. The caller locks.

namespace net_trace {

class Buffer {
public:
    static constexpr size_t NOTE = 256;

    void open(size_t room, uint64_t cap)
    {
        room_ = room;
        cap_ = cap;
        lines_.reserve(room + NOTE);
    }

    // False once the trace has ended at its cap, whose line is the last one.
    bool put(std::string_view line)
    {
        if (capped_)
            return false;
        if (lines_.size() + line.size() > room_) {
            dropped_++;
            return true;
        }
        if (written_ + line.size() > cap_) {
            note_dropped();
            char last[96];
            std::snprintf(last, sizeof last, "# log cap of %llu bytes reached; trace stopped\n", (unsigned long long)cap_);
            lines_ += last;
            capped_ = true;
            return false;
        }
        lines_ += line;
        written_ += line.size();
        return true;
    }

    // Swaps the waiting lines into out, whose own room serves the next ones.
    void take(std::string &out)
    {
        note_dropped();
        out.clear();
        out.reserve(room_ + NOTE);
        std::swap(out, lines_);
    }

private:
    void note_dropped()
    {
        if (!dropped_)
            return;
        char note[96];
        std::snprintf(note, sizeof note, "# %llu line(s) dropped: the drive took too long to write the trace\n",
                      (unsigned long long)std::exchange(dropped_, 0));
        lines_ += note;
    }

    std::string lines_;
    size_t room_ = 0;
    uint64_t cap_ = 0, written_ = 0, dropped_ = 0;
    bool capped_ = false;
};

}
