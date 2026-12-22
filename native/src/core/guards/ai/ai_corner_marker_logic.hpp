#pragma once
#include <cstdint>
#include <cstring>

namespace runtime::ai_corner_marker {

inline constexpr uint32_t RESULT_CORNER_START = 0x20;
inline constexpr uint32_t LINE_GATE = 0x18;
inline constexpr uint32_t GATE_SIDE_MARKER = 0xc8;
inline constexpr uint32_t RESULT_SIDE_MARKER = 0x28;
inline constexpr uint32_t RESULT_SIDE_MARKER_AHEAD = 0x34;
inline constexpr uint32_t NOTHING_AHEAD = 0x7e967699;

enum class Gap { none, corner_start_line, start_marker };

inline uint64_t read(uint64_t at)
{
    uint64_t v;
    std::memcpy(&v, reinterpret_cast<const void *>(at), sizeof v);
    return v;
}

inline Gap gap(uint64_t result)
{
    uint64_t line = read(result + RESULT_CORNER_START);
    uint64_t gate = line ? read(line + LINE_GATE) : 0;
    if (!gate)
        return Gap::corner_start_line;
    return read(gate + GATE_SIDE_MARKER) ? Gap::none : Gap::start_marker;
}

inline void no_side_marker(uint64_t result)
{
    std::memset(reinterpret_cast<void *>(result + RESULT_SIDE_MARKER), 0, sizeof(uint64_t));
    std::memcpy(reinterpret_cast<void *>(result + RESULT_SIDE_MARKER_AHEAD), &NOTHING_AHEAD, sizeof NOTHING_AHEAD);
}

inline const char *describe(Gap g)
{
    return g == Gap::corner_start_line ? "no corner start line behind it" : "a corner start line behind it that has no marker";
}

}
