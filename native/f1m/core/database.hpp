#pragma once
#include <string>
#include <string_view>
#include <vector>

namespace f1m {

struct TablesDiffer {
    // Whether both images read and hold the same tables with the same rows. Never true on a guess: an image that does not
    // read is not the same as any other.
    bool same = false;
    // Else why not: the tables that differ, or which image does not read.
    std::string why;
    // Whether both images read to their end. `tables` then names every table that differs, a table only one of them has
    // too; else it is empty.
    bool read = false;
    std::vector<std::string> tables;
};

// Compares two SQLite images by what their tables hold: the schema and every row's stored bytes. The page layout, the
// indexes and the header's counters may differ. Rows stored in another way than SQLite stores them now can make equal
// tables differ, never the other way round.
TablesDiffer compare_tables(std::string_view a, std::string_view b);

} // namespace f1m
