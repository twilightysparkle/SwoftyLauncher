#pragma once

// One line in native.log for how the game's process ends, when the game ends it itself: ExitProcess and a return from
// main (RtlExitUserProcess), TerminateProcess on itself, which is what Unreal's forced RequestExit calls
// (NtTerminateProcess), and abort(). A process ended by another one, or by a fast fail, runs none of these, so a log
// with "exit record: on" and no "exit: " line is how the launcher tells that apart. A line with a code other than 0 also
// says what the exiting thread raised and printed just before, or failing that another thread (exit_exception.hpp),
// noted by a vectored handler that only reads. The hooks and the handler only observe, take no lock and allocate
// nothing: they can run under the loader lock or with a broken heap.
namespace f1m::exit_record {

// Hooks the exits and appends to `log` through a handle opened now. Returns the line that says what is on. With
// SWOFTY_F1M_EXIT_RECORD=0 (or off) in the game's environment nothing is hooked.
const char *install(const wchar_t *log);

} // namespace f1m::exit_record
