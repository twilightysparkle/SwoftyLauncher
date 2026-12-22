#include "load.hpp"

#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#else
#include <ctime>
#endif

namespace f1m {

#if defined(_WIN32)
namespace {

int64_t us(const FILETIME &kernel, const FILETIME &user)
{
    auto ticks = [](const FILETIME &t) { return static_cast<int64_t>(t.dwHighDateTime) << 32 | t.dwLowDateTime; };
    return (ticks(kernel) + ticks(user)) / 10;
}

} // namespace

int64_t thread_cpu_us()
{
    FILETIME created, ended, kernel, user;
    return GetThreadTimes(GetCurrentThread(), &created, &ended, &kernel, &user) ? us(kernel, user) : -1;
}

int64_t process_cpu_us()
{
    FILETIME created, ended, kernel, user;
    return GetProcessTimes(GetCurrentProcess(), &created, &ended, &kernel, &user) ? us(kernel, user) : -1;
}
#else
namespace {

int64_t us(clockid_t clock)
{
    timespec t{};
    return clock_gettime(clock, &t) == 0 ? static_cast<int64_t>(t.tv_sec) * 1000000 + t.tv_nsec / 1000 : -1;
}

} // namespace

int64_t thread_cpu_us() { return us(CLOCK_THREAD_CPUTIME_ID); }
int64_t process_cpu_us() { return us(CLOCK_PROCESS_CPUTIME_ID); }
#endif

} // namespace f1m
