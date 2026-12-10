#pragma once

// Sources for the field census's `@key` watches (lanes/COMMON.md "Shared mechanisms" item 8): core code that sees a heap
// object no global points to publishes it under a key, and SWOFTY_FIELD_CENSUS=name:@key:lo:hi watches it.
namespace runtime::field_census {

// Makes object the base of every `@key` watch from the census's next period on; nullptr withdraws it. Any thread, no
// lock, no allocation, no log, so it may run inside a hook. The key is kept by pointer: pass a string literal of up to
// 15 characters of [A-Za-z0-9._-]. The latest publish of a key wins; 16 keys at most, a publish past that is dropped
// and counted in the census summary.
void publish(const char *key, const void *object);

// True when SWOFTY_FIELD_CENSUS is set. A hook that exists only to publish installs only then.
bool requested();

}
